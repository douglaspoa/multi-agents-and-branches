// Starfork — 91-vigia
// VIGIA DE PRs (09/12): a pessoa escolhe repositórios; o app confere os PRs abertos deles e um agente revisa cada PR novo
// (ou que recebeu commit) atrás de brecha de segurança, código mal escrito e função usada do jeito errado. Onde a pessoa
// permite, ele RODA uma prova de cada suspeita. O motor é o vigia.rs; aqui ficam a aba, a fila e o relógio.
// Nada é comentado no GitHub sem o clique da pessoa (e a conferência do texto antes).

// @vigia-puro-inicio
const VG_GRAV = { critica: 'crítica', alta: 'alta', media: 'média', baixa: 'baixa' };
const VG_TIPO = { seguranca: 'segurança', qualidade: 'qualidade', 'uso-indevido': 'uso indevido' };
const VG_TETO_DIA = 20;

/** Quantos achados de cada gravidade. Puro. */
function vgConta(achados) {
  const c = { critica: 0, alta: 0, media: 0, baixa: 0, total: 0, provados: 0 };
  for (const a of (achados || [])) {
    if (c[a.gravidade] !== undefined) c[a.gravidade]++;
    c.total++;
    if (a.confirmado) c.provados++;
  }
  return c;
}

/** O selo de um PR na lista: { tx, tom }. Puro. */
function vgSelo(p) {
  const e = p && p.estado;
  if (e === 'revisando') return { tx: 'revisando…', tom: 'run' };
  if (e === 'fila') return { tx: p.desatualizado ? 'commit novo — na fila' : 'na fila', tom: 'wait' };
  if (e === 'rascunho') return { tx: 'rascunho — espera ficar pronto', tom: 'mute' };
  if (e === 'erro') return { tx: 'não consegui revisar', tom: 'bad' };
  const c = vgConta(p && p.achados);
  if (!c.total) return { tx: 'nada encontrado', tom: 'ok' };
  const pior = c.critica ? 'critica' : c.alta ? 'alta' : c.media ? 'media' : 'baixa';
  return { tx: c.total + (c.total === 1 ? ' achado' : ' achados') + ' · pior: ' + VG_GRAV[pior], tom: (pior === 'critica' || pior === 'alta') ? 'bad' : 'warn' };
}

/** Os PRs que o Vigia deve revisar agora, do mais antigo pro mais novo, respeitando o teto do dia. Puro. */
function vgFila(prs, feitosHoje, teto) {
  const resta = Math.max(0, (teto || VG_TETO_DIA) - (feitosHoje || 0));
  return (prs || []).filter(p => p && p.estado === 'fila').sort((a, b) => String(a.updatedAt || '').localeCompare(String(b.updatedAt || ''))).slice(0, resta);
}

/** O comentário que vai pro PR (markdown), com os achados que a pessoa deixou marcados. Puro. */
function vgComentario(p, escolhidos) {
  const L = (p.achados || []).filter((a, i) => !escolhidos || escolhidos.includes(i));
  if (!L.length) return '';
  const linhas = ['### Revisão do Vigia de PRs (Starfork)', ''];
  if (p.resumo) linhas.push(String(p.resumo).trim(), '');
  L.forEach((a, i) => {
    linhas.push('**' + (i + 1) + '. [' + (VG_GRAV[a.gravidade] || a.gravidade) + ' · ' + (VG_TIPO[a.tipo] || a.tipo) + '] ' + a.titulo + '**');
    if (a.arquivo) linhas.push('`' + a.arquivo + (a.linha ? ':' + a.linha : '') + '`');
    if (a.explicacao) linhas.push('', a.explicacao);
    if (a.confirmado && a.prova) linhas.push('', '<details><summary>Prova que rodou</summary>', '', '```', String(a.prova).slice(0, 1800), '```', '</details>');
    else linhas.push('', '_Suspeita lida no código — não foi executada._');
    if (a.correcao) linhas.push('', '**Como corrigir:** ' + a.correcao);
    linhas.push('');
  });
  linhas.push('---', '_Revisão automática do commit `' + String(p.revisadoSha || p.headSha || '').slice(0, 9) + '`. Confira antes de agir: pode haver falso positivo._');
  return linhas.join('\n');
}

/** O pedido pro Comando criar a tarefa de correção. Puro. */
function vgPedidoTarefa(p, escolhidos) {
  const L = (p.achados || []).filter((a, i) => !escolhidos || escolhidos.includes(i));
  const itens = L.map((a, i) => (i + 1) + ') [' + (VG_GRAV[a.gravidade] || a.gravidade) + '] ' + a.titulo + (a.arquivo ? ' — ' + a.arquivo + (a.linha ? ':' + a.linha : '') : '') + (a.correcao ? '. Correção sugerida: ' + String(a.correcao).replace(/\s+/g, ' ').slice(0, 300) : '')).join('\n');
  return 'Cria uma tarefa no projeto ' + String(p.slug || '').split('/').pop() + ' pra corrigir o que o Vigia achou no PR #' + p.number + ' (' + (p.title || '') + '), na branch desse PR:\n' + itens;
}

/** "dono/repo" a partir do que a pessoa colou (endereço do GitHub incluso). Puro. '' = não é um repositório. */
function vgSlug(tx) {
  const s = String(tx || '').trim().replace(/^https?:\/\/github\.com\//i, '').replace(/^git@github\.com:/i, '').replace(/\.git$/i, '').replace(/\/(pulls?|issues|tree|blob)(\/.*)?$/i, '').replace(/\/+$/, '');
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}\/[A-Za-z0-9_][A-Za-z0-9._-]{0,99}$/.test(s) ? s : '';
}
// @vigia-puro-fim

const VG = { cfg: null, prs: [], erros: [], quando: 0, ocupado: false, revisando: '', agora: '', aberto: {}, marcados: {}, rascunho: {}, sug: [], carregado: false, msg: '' };
const VG_IC = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><path d="M8 1.8 2.6 3.9v3.6c0 3.2 2.2 5.6 5.4 6.7 3.2-1.1 5.4-3.5 5.4-6.7V3.9z"/><path d="m5.8 8 1.6 1.6 2.9-3.1" stroke-linecap="round" stroke-linejoin="round"/></svg>';

function vgAtiva() { const t = (typeof tabById === 'function') ? tabById(activeTab) : null; return !!(t && t.kind === 'vigia'); }
function vgChave(p) { return p.slug + '#' + p.number; }
function vgHoje() { return new Date().toISOString().slice(0, 10); }
function vgFeitosHoje() { try { const v = JSON.parse(lsGet('vigiaDia') || '{}'); return v.dia === vgHoje() ? (+v.n || 0) : 0; } catch (_) { return 0; } }
function vgContaUma() { lsSet('vigiaDia', JSON.stringify({ dia: vgHoje(), n: vgFeitosHoje() + 1 })); }
function vgErro(e) { return String((e && e.message) || e || '').slice(0, 260); }

async function vgCarrega() {
  try { VG.cfg = await invokeQuiet('vigia_config'); } catch (e) { VG.cfg = { repos: [], cadaMin: 10, ligado: true }; }
  try { VG.prs = await invokeQuiet('vigia_listar') || []; } catch (_) { VG.prs = []; }
  VG.carregado = true;
  try {
    const paths = ((typeof projects !== 'undefined' && projects) || []).map(x => x.path).filter(Boolean);
    VG.sug = paths.length ? (await invokeQuiet('vigia_slugs', { paths }) || []) : [];
  } catch (_) { VG.sug = []; }
  vgPaint();
}
async function vgSalva() {
  try { VG.cfg = await invoke('vigia_config_salvar', { config: VG.cfg }); } catch (e) { showErr(e, 'Não consegui guardar a configuração do Vigia'); }
  vgPaint();
}

/** Confere os PRs dos repositórios ligados e revisa o que entrou na fila. `manual` = a pessoa clicou. */
async function vgConferir(manual) {
  if (VG.ocupado) { if (manual) toast('o Vigia já está trabalhando', 'info'); return; }
  if (!VG.cfg) await vgCarrega();
  if (!VG.cfg || !(VG.cfg.repos || []).some(r => r.ativo !== false)) { if (manual) toast('Escolha pelo menos um repositório pra vigiar.', 'info'); return; }
  if (!manual && VG.cfg.ligado === false) return;
  VG.ocupado = true; VG.msg = 'conferindo os PRs abertos…'; vgPaint();
  try {
    const r = await invokeQuiet('vigia_varrer');
    VG.prs = (r && r.prs) || []; VG.erros = (r && r.erros) || []; VG.quando = Date.now();
    const fila = vgFila(VG.prs, vgFeitosHoje(), VG_TETO_DIA);
    const espera = VG.prs.filter(p => p.estado === 'fila').length - fila.length;
    for (const p of fila) {
      if (VG.parar) break;
      await vgRevisaUm(p, false);
    }
    VG.msg = espera > 0 ? ('Cheguei ao teto de ' + VG_TETO_DIA + ' revisões por dia — ' + espera + (espera === 1 ? ' PR espera' : ' PRs esperam') + ' até amanhã (ou revise um agora pelo botão).') : '';
  } catch (e) {
    VG.msg = 'Não consegui conferir os PRs: ' + vgErro(e);
  }
  VG.ocupado = false; VG.parar = false; VG.revisando = ''; VG.agora = ''; vgPaint();
}

async function vgRevisaUm(p, manual) {
  const k = vgChave(p);
  VG.revisando = k; VG.agora = 'baixando o PR numa pasta isolada…'; p.estado = 'revisando'; vgPaint();
  try {
    const novo = await invoke('vigia_revisar', { slug: p.slug, number: p.number, model: null });
    vgContaUma();
    const i = VG.prs.findIndex(x => vgChave(x) === k); if (i >= 0) VG.prs[i] = novo; else VG.prs.push(novo);
    const c = vgConta(novo.achados);
    if (novo.estado === 'pronto' && c.total) {
      const grave = c.critica + c.alta;
      const tx = p.slug.split('/').pop() + ' #' + p.number + ': ' + c.total + (c.total === 1 ? ' achado' : ' achados') + (grave ? ' (' + grave + (grave === 1 ? ' grave' : ' graves') + ')' : '');
      if (grave && typeof pushNotif === 'function') pushNotif('Vigia de PRs', tx);
      toast('Vigia — ' + tx, grave ? 'warn' : 'info');
      VG.aberto[k] = VG.aberto[k] !== false && !!grave;
    } else if (manual && novo.estado === 'pronto') toast('Vigia — nada encontrado no #' + p.number, 'ok');
  } catch (e) {
    const m = vgErro(e);
    if (/VIGIA_STOPPED/.test(m)) { p.estado = 'fila'; }
    else { p.estado = 'erro'; p.erro = m; if (manual) showErr(e, 'O Vigia não conseguiu revisar o PR #' + p.number); }
  }
  VG.revisando = ''; VG.agora = ''; vgPaint();
}
async function vgRevisarAgora(k) {
  const p = VG.prs.find(x => vgChave(x) === k); if (!p) return;
  if (VG.ocupado) return toast('o Vigia já está trabalhando — espere ou pare', 'info');
  VG.ocupado = true; await vgRevisaUm(p, true); VG.ocupado = false; vgPaint();
}
function vgParar() { VG.parar = true; invoke('vigia_parar').catch(() => {}); }

async function vgAdicionar(tx) {
  const slug = vgSlug(tx);
  if (!slug) return toast('Escreva como dono/repositório (ex.: minha-org/loja-web) ou cole o endereço do GitHub.', 'warn');
  if ((VG.cfg.repos || []).some(r => r.slug.toLowerCase() === slug.toLowerCase())) return toast('Esse repositório já está na lista.', 'info');
  VG.msg = 'conferindo ' + slug + '…'; vgPaint();
  try {
    const r = await invoke('vigia_repo_conferir', { slug });
    VG.cfg.repos = (VG.cfg.repos || []).concat([{ slug: r.slug, ativo: true, rodar: false, conta: r.conta || '' }]);
    VG.msg = ''; await vgSalva();
    toast(r.slug + ' entrou no Vigia. Por padrão ele só LÊ o código; ligue "rodar provas" se quiser que ele teste.', 'ok');
    vgConferir(true);
  } catch (e) { VG.msg = ''; vgPaint(); showErr(e, 'Não consegui adicionar ' + slug); }
}

// ---------------------------------------------------------------- tela
function vgRepoHtml(r, i) {
  const n = VG.prs.filter(p => p.slug === r.slug).length;
  return `<div class="vgrepo${r.ativo === false ? ' off' : ''}">
    <div class="vgrepo-n"><b class="mono">${esc(r.slug)}</b><small>${r.conta ? 'conta ' + esc(r.conta) + ' · ' : ''}${n ? nPl(n, 'PR aberto', 'PRs abertos') : 'nenhum PR aberto'}</small></div>
    <label class="vgtg" title="Conferir os PRs deste repositório"><input type="checkbox" data-vgativo="${i}"${r.ativo === false ? '' : ' checked'}> vigiar</label>
    <label class="vgtg" title="Deixa o Vigia EXECUTAR código do PR numa pasta isolada pra provar cada suspeita. Ligue só em repositórios em que você confia em quem abre PR."><input type="checkbox" data-vgrodar="${i}"${r.rodar ? ' checked' : ''}> rodar provas</label>
    <button type="button" class="btn sm quiet" data-vgtira="${i}" title="Tirar da lista">tirar</button>
  </div>`;
}
function vgAchadoHtml(a, i, k) {
  const marc = VG.marcados[k], on = !marc || marc.includes(i);
  return `<li class="vgach g-${esc(a.gravidade)}">
    <div class="vgach-h"><input type="checkbox" data-vgmarca="${escA(k)}" data-i="${i}"${on ? ' checked' : ''} aria-label="incluir este achado no comentário e na tarefa">
      <span class="vgg">${esc(VG_GRAV[a.gravidade] || a.gravidade)}</span><span class="vgt">${esc(VG_TIPO[a.tipo] || a.tipo)}</span>
      <b>${esc(a.titulo)}</b>
      <span class="vgprova ${a.confirmado ? 'ok' : ''}" title="${a.confirmado ? 'O Vigia rodou uma prova e reproduziu o problema' : 'Suspeita lida no código — não foi executada'}">${a.confirmado ? 'provado' : 'suspeita'}</span></div>
    ${a.arquivo ? `<div class="vgarq mono">${esc(a.arquivo)}${a.linha ? ':' + a.linha : ''}</div>` : ''}
    ${a.explicacao ? `<div class="vgtx">${mdToHtml(a.explicacao)}</div>` : ''}
    ${a.prova ? `<details class="vgdet"><summary>${a.confirmado ? 'A prova que rodou' : 'O que ele observou'}</summary><pre>${esc(a.prova)}</pre></details>` : ''}
    ${a.correcao ? `<div class="vgfix"><span class="cmdhint">Como corrigir</span>${mdToHtml(a.correcao)}</div>` : ''}
  </li>`;
}
function vgPrHtml(p) {
  const k = vgChave(p), s = vgSelo(p), c = vgConta(p.achados), aberto = !!VG.aberto[k], rev = VG.revisando === k;
  const cfg = (VG.cfg.repos || []).find(r => r.slug === p.slug) || {};
  const corpo = !aberto ? '' : `<div class="vgpr-b">
      ${p.desatualizado && c.total ? '<p class="vgnota">O PR recebeu commit novo depois desta revisão — os achados abaixo são do commit anterior.</p>' : ''}
      ${p.resumo ? `<div class="vgres">${mdToHtml(p.resumo)}</div>` : ''}
      ${p.estado === 'erro' ? `<p class="vgnota bad">${esc(p.erro || 'A revisão falhou.')}</p>` : ''}
      ${c.total ? `<ul class="vgachs">${p.achados.map((a, i) => vgAchadoHtml(a, i, k)).join('')}</ul>` : (p.estado === 'pronto' ? '<p class="cmdhint">Ele não achou brecha, código ruim nem função mal usada no que este PR mudou.</p>' : '')}
      ${p.revisadoEm ? `<p class="cmdhint">Revisado ${typeof cmdHa === 'function' ? cmdHa(p.revisadoEm) : ''} · commit ${esc(String(p.revisadoSha || '').slice(0, 9))} · ${p.rodou ? 'rodando provas' : 'só leitura'}${p.ms ? ' · ' + Math.round(p.ms / 1000) + ' s' : ''}${p.comentadoEm ? ' · comentado no PR' : ''}</p>` : ''}
      ${VG.rascunho[k] !== undefined ? `<div class="vgcom"><span class="cmdhint">Este é o texto que vai pro PR, em seu nome. Confira e edite antes de enviar.</span><textarea class="in" data-vgtexto="${escA(k)}" rows="10">${esc(VG.rascunho[k])}</textarea>
        <div class="vgacts"><button type="button" class="btn sm primary" data-vgenvia="${escA(k)}">Comentar no PR</button><button type="button" class="btn sm quiet" data-vgcancela="${escA(k)}">cancelar</button></div></div>`
      : `<div class="vgacts">
        <button type="button" class="btn sm${p.estado === 'fila' || p.estado === 'erro' ? ' primary' : ''}" data-vgrevisa="${escA(k)}"${VG.ocupado ? ' disabled' : ''}>${p.revisadoEm ? 'Revisar de novo' : 'Revisar agora'}</button>
        ${c.total ? `<button type="button" class="btn sm" data-vgcomenta="${escA(k)}">Comentar no PR…</button><button type="button" class="btn sm" data-vgtarefa="${escA(k)}">Criar tarefa pra corrigir</button><button type="button" class="btn sm quiet" data-vgcopia="${escA(k)}">copiar</button>` : ''}
        <button type="button" class="btn sm quiet" data-vglink="${escA(p.url || '')}">abrir no GitHub ↗</button>
      </div>`}
    </div>`;
  return `<article class="vgpr${aberto ? ' open' : ''}" data-vgk="${escA(k)}">
    <button type="button" class="vgpr-h" data-vgabre="${escA(k)}" aria-expanded="${aberto}">
      <span class="vgnum mono">#${p.number}</span>
      <span class="vgpr-t"><b>${esc(p.title || '')}</b><small>${esc(p.slug)} · ${esc(p.autor || '?')} → ${esc(p.base || '')}${cfg.rodar ? '' : ' · só leitura'}</small></span>
      <span class="vgselo t-${s.tom}">${rev ? '<span class="pltyping"><i></i><i></i><i></i></span> ' + esc(VG.agora || 'revisando…') : esc(s.tx)}</span>
    </button>${corpo}</article>`;
}
function vgHtml() {
  if (!VG.carregado) return `<div class="vgpg"><p class="cmdhint">carregando…</p></div>`;
  const R = VG.cfg.repos || [], falta = VG.sug.filter(s => !R.some(r => r.slug.toLowerCase() === s.toLowerCase())).slice(0, 8);
  const prs = VG.prs.slice().sort((a, b) => { const o = { revisando: 0, pronto: 1, erro: 2, fila: 3, rascunho: 4 }; const ga = vgConta(a.achados), gb = vgConta(b.achados); return (o[a.estado] ?? 5) - (o[b.estado] ?? 5) || (gb.critica + gb.alta) - (ga.critica + ga.alta) || String(b.updatedAt || '').localeCompare(String(a.updatedAt || '')); });
  const feitos = vgFeitosHoje();
  return `<div class="vgpg">
    <header class="vgh">
      <div><h1>Vigia de PRs</h1><p>Um agente confere os PRs abertos dos repositórios que você escolher e procura brecha de segurança, código mal escrito e função usada do jeito errado. Nada é comentado no GitHub sem o seu clique.</p></div>
      <div class="vgh-a">
        <label class="vgtg" title="Desligado, ele só confere quando você clica"><input type="checkbox" id="vgLigado"${VG.cfg.ligado === false ? '' : ' checked'}> conferir sozinho a cada <select class="in" id="vgCada">${[5, 10, 15, 30, 60].map(m => `<option value="${m}"${+VG.cfg.cadaMin === m ? ' selected' : ''}>${m} min</option>`).join('')}</select></label>
        ${VG.ocupado ? `<button type="button" class="btn sm" id="vgPara">${(typeof IC !== 'undefined' && IC.stop) || ''} parar</button>` : `<button type="button" class="btn sm primary" id="vgAgora">Conferir agora</button>`}
      </div>
    </header>
    ${VG.msg ? `<p class="vgnota">${esc(VG.msg)}</p>` : ''}
    ${(VG.erros || []).map(e => `<p class="vgnota bad">${esc(e)}</p>`).join('')}
    <section class="vgsec"><h2>Repositórios <small>${R.length ? R.length + ' na lista' : ''}</small></h2>
      ${R.length ? R.map(vgRepoHtml).join('') : '<p class="cmdhint">Nenhum repositório ainda. Adicione o primeiro abaixo.</p>'}
      <form class="vgadd" id="vgAdd"><input class="in" id="vgNovo" placeholder="dono/repositório ou o endereço do GitHub" autocomplete="off" spellcheck="false" aria-label="repositório pra vigiar"><button class="btn sm" type="submit">adicionar</button></form>
      ${falta.length ? `<div class="vgsug"><span class="cmdhint">Dos seus projetos:</span>${falta.map(s => `<button type="button" class="cmdchip" data-vgsug="${escA(s)}">+ ${esc(s)}</button>`).join('')}</div>` : ''}
      <p class="cmdhint">"Rodar provas" deixa o agente executar código do PR numa pasta isolada pra confirmar cada suspeita. Sem isso ele só lê, e tudo sai como suspeita.</p>
    </section>
    <section class="vgsec"><h2>Pull requests <small>${prs.length ? prs.length + ' abertos · ' + feitos + ' de ' + VG_TETO_DIA + ' revisões hoje' : ''}</small></h2>
      ${prs.length ? prs.map(vgPrHtml).join('') : `<p class="cmdhint">${R.length ? (VG.quando ? 'Nenhum PR aberto nos repositórios da lista.' : 'Clique em "Conferir agora" pra buscar os PRs abertos.') : 'Os PRs aparecem aqui depois que você adicionar um repositório.'}</p>`}
      ${VG.quando ? `<p class="cmdhint">Última conferência ${typeof cmdHa === 'function' ? cmdHa(VG.quando) : ''}.</p>` : ''}
    </section>
  </div>`;
}
function vgPaint() {
  const pg = $id('vigiaPage'); if (!pg || !vgAtiva()) return;
  const h = vgHtml(); if (VG.html === h) return;
  const foco = document.activeElement, fid = foco && foco.id, fk = foco && foco.dataset && foco.dataset.vgtexto, val = foco && foco.value, pos = foco && foco.selectionStart, sc = pg.scrollTop;
  VG.html = h; pg.innerHTML = h; pg.scrollTop = sc;
  const volta = fk ? pg.querySelector('[data-vgtexto="' + CSS.escape(fk) + '"]') : (fid ? $id(fid) : null);
  if (volta && (fid === 'vgNovo' || fk)) { if (val !== undefined && fid === 'vgNovo') volta.value = val; try { volta.focus({ preventScroll: true }); if (pos != null) volta.setSelectionRange(pos, pos); } catch (_) { } }
}
function vgEscolhidos(k) { const p = VG.prs.find(x => vgChave(x) === k), m = VG.marcados[k]; return m || (p ? (p.achados || []).map((_, i) => i) : []); }

async function vgClick(e) {
  const b = e.target.closest('[data-vgabre],[data-vgrevisa],[data-vgcomenta],[data-vgenvia],[data-vgcancela],[data-vgtarefa],[data-vgcopia],[data-vglink],[data-vgtira],[data-vgsug],#vgAgora,#vgPara');
  if (!b) return;
  const d = b.dataset;
  if (b.id === 'vgAgora') return vgConferir(true);
  if (b.id === 'vgPara') return vgParar();
  if (d.vgabre) { VG.aberto[d.vgabre] = !VG.aberto[d.vgabre]; return vgPaint(); }
  if (d.vgsug) return vgAdicionar(d.vgsug);
  if (d.vglink !== undefined) { if (d.vglink && typeof openExternal === 'function') openExternal(d.vglink); else if (d.vglink) invoke('open_url', { url: d.vglink }).catch(() => {}); return; }
  if (d.vgtira !== undefined) {
    const r = VG.cfg.repos[+d.vgtira]; if (!r) return;
    if (!(await askYes('Tirar ' + r.slug + ' do Vigia? Os achados guardados deixam de aparecer.'))) return;
    VG.cfg.repos.splice(+d.vgtira, 1); VG.prs = VG.prs.filter(p => p.slug !== r.slug); return vgSalva();
  }
  if (d.vgrevisa) return vgRevisarAgora(d.vgrevisa);
  const k = d.vgcomenta || d.vgenvia || d.vgcancela || d.vgtarefa || d.vgcopia, p = VG.prs.find(x => vgChave(x) === k); if (!p) return;
  const esc2 = vgEscolhidos(k);
  if (d.vgcancela) { delete VG.rascunho[k]; return vgPaint(); }
  if ((d.vgcomenta || d.vgtarefa || d.vgcopia) && !esc2.length) return toast('Marque pelo menos um achado.', 'info');
  if (d.vgcomenta) { VG.rascunho[k] = vgComentario(p, esc2); return vgPaint(); }
  if (d.vgcopia) { try { await navigator.clipboard.writeText(vgComentario(p, esc2)); toast('achados copiados', 'ok'); } catch (_) { toast('não consegui copiar', 'warn'); } return; }
  if (d.vgtarefa) {
    const tx = vgPedidoTarefa(p, esc2);
    if (typeof openComando === 'function') openComando(); else openTab('comando');
    setTimeout(() => { const q = $id('cmdQ'); if (q) { q.value = tx; if (typeof cmdGrow === 'function') cmdGrow(); q.focus(); } }, 250);
    return;
  }
  if (d.vgenvia) {
    const ta = document.querySelector('[data-vgtexto="' + CSS.escape(k) + '"]'), corpo = ta ? ta.value.trim() : '';
    if (corpo.length < 10) return toast('O comentário está vazio.', 'warn');
    if (!(await askYes('Comentar no PR #' + p.number + ' de ' + p.slug + ', em seu nome? Quem acompanha o PR é avisado pelo GitHub.'))) return;
    b.disabled = true;
    try {
      const url = await invoke('vigia_comentar', { slug: p.slug, number: p.number, corpo });
      delete VG.rascunho[k]; p.comentadoEm = Date.now(); toast('Comentado no PR #' + p.number, 'ok', url ? { label: 'ver', fn: () => invoke('open_url', { url }).catch(() => {}) } : undefined);
    } catch (err) { showErr(err, 'Não consegui comentar no PR'); }
    return vgPaint();
  }
}
function vgChange(e) {
  const t = e.target, d = t.dataset || {};
  if (t.id === 'vgLigado') { VG.cfg.ligado = t.checked; return vgSalva(); }
  if (t.id === 'vgCada') { VG.cfg.cadaMin = +t.value || 10; return vgSalva(); }
  if (d.vgativo !== undefined) { VG.cfg.repos[+d.vgativo].ativo = t.checked; return vgSalva(); }
  if (d.vgrodar !== undefined) {
    const r = VG.cfg.repos[+d.vgrodar];
    if (!t.checked) { r.rodar = false; return vgSalva(); }
    t.checked = false;
    askYes('Deixar o Vigia EXECUTAR código dos PRs de ' + r.slug + ' nesta máquina?\n\nEle roda numa pasta isolada, sem rede pelas ferramentas dele e sem os seus tokens do GitHub. Mesmo assim, é código de quem abriu o PR rodando no seu Mac — ligue só onde você confia em quem abre PR.').then(ok => { if (ok) { r.rodar = true; vgSalva(); } });
    return;
  }
  if (d.vgmarca) {
    const k = d.vgmarca, p = VG.prs.find(x => vgChave(x) === k); if (!p) return;
    const m = new Set(vgEscolhidos(k)); if (t.checked) m.add(+d.i); else m.delete(+d.i);
    VG.marcados[k] = [...m].sort((a, b) => a - b);
  }
}
function vgMount() {
  const pg = $id('vigiaPage'); if (!pg || VG.montado) return; VG.montado = true;
  pg.addEventListener('click', vgClick);
  pg.addEventListener('change', vgChange);
  pg.addEventListener('input', e => { const k = e.target.dataset && e.target.dataset.vgtexto; if (k) VG.rascunho[k] = e.target.value; });
  pg.addEventListener('submit', e => { if (e.target.id === 'vgAdd') { e.preventDefault(); const i = $id('vgNovo'), v = i.value; i.value = ''; vgAdicionar(v); } });
}

// ---------------------------------------------------------------- aba, lateral e relógio
if (typeof VIEW_META !== 'undefined') { VIEW_META.vigia = { title: 'Vigia de PRs', icon: VG_IC }; VIEW_OVERLAY.vigia = 'vigiaOverlay'; }
if (typeof SEM_NAV !== 'undefined') SEM_NAV.vigia = 'vigiaBtn';
if (typeof viewOpen === 'function' && !viewOpen.__vigia) {
  const vo = viewOpen;
  viewOpen = function (kind) {
    if (kind === 'vigia') { vgMount(); VG.html = ''; if (typeof ovShow === 'function') ovShow('vigiaOverlay'); if (!VG.carregado) vgCarrega(); else vgPaint(); return; }
    return vo.apply(this, arguments);
  };
  viewOpen.__vigia = true;
}
function openVigia() { openTab('vigia'); }
bindClick('vigiaBtn', openVigia);
try { window.__TAURI__.event.listen('vigia-activity', ev => { const l = String((ev && ev.payload && ev.payload.line) || ''); if (l && l !== '__MCP_FALHOU__' && VG.revisando) { VG.agora = l.slice(0, 70); vgPaint(); } }); } catch (_) { }
// o relógio: confere sozinho no intervalo escolhido, mesmo com a aba fechada (o tickLoop nunca sobrepõe duas rodadas)
if (typeof tickLoop === 'function') tickLoop('vigiaTick', async () => { if (!VG.cfg) await vgCarrega(); if (VG.cfg && VG.cfg.ligado !== false) await vgConferir(false); }, () => Math.max(3, +((VG.cfg && VG.cfg.cadaMin) || 10)) * 60000, 45000, { local: true });
