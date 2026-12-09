// Starfork — 88-vigia
// VIGIA DE PRs (09/12): a pessoa escolhe repositórios; o app confere os PRs abertos deles e um agente revisa cada PR novo
// (ou que recebeu commit) atrás de brecha de segurança, código mal escrito e função usada do jeito errado — até 4 ao
// mesmo tempo. PR mergeado ou fechado sai da lista; os achados viram relatório (um artefato) quando a pessoa pede. Onde a pessoa
// permite, ele RODA uma prova de cada suspeita. O motor é o vigia.rs; aqui ficam a aba, a fila e o relógio.
// Nada é comentado no GitHub sem o clique da pessoa (e a conferência do texto antes) — a não ser nos repositórios em
// que ela ligou o modo automático (comentar / comentar e aprovar), que o motor publica preso ao commit revisado.

// @vigia-puro-inicio
const VG_GRAV = { critica: 'crítica', alta: 'alta', media: 'média', baixa: 'baixa' };
const VG_TIPO = { seguranca: 'segurança', qualidade: 'qualidade', 'uso-indevido': 'uso indevido' };
const VG_TETO_DIA = 20;
const VG_AUTO = { '': 'só me avisar', comentar: 'comentar sozinho', aprovar: 'comentar e aprovar sozinho' };
const VG_VAGAS = 4; /* revisões ao mesmo tempo (o motor tem as mesmas 4 vagas) */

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
/** Os PRs que batem com o que a pessoa digitou na busca. Puro.
 *  Aceita número (#31 ou 31), dono/repo#31, o endereço do PR, e palavras do título, autor, repositório, branch ou achados. */
function vgBusca(prs, q) {
  const tx = String(q || '').trim().toLowerCase(); if (!tx) return (prs || []).slice();
  const url = tx.match(/github\.com\/([^/\s]+\/[^/\s]+)\/pull\/(\d+)/), curto = tx.match(/^([a-z0-9._-]+\/[a-z0-9._-]+)#(\d+)$/), u = url || curto;
  if (u) return (prs || []).filter(p => String(p.slug).toLowerCase() === u[1] && String(p.number) === u[2]);
  const ts = tx.split(/\s+/).filter(Boolean);
  return (prs || []).filter(p => {
    const onde = [p.title, p.autor, p.slug, p.base, p.resumo].concat((p.achados || []).map(a => a.titulo + ' ' + (a.arquivo || ''))).join(' ').toLowerCase();
    return ts.every(t => { const n = t.match(/^#?(\d+)$/); return n ? (String(p.number) === n[1] || (t[0] !== '#' && onde.includes(t))) : onde.includes(t); });
  });
}
/** O filtro de estado da lista. Puro. */
function vgFiltra(prs, f) {
  if (f === 'achados') return (prs || []).filter(p => (p.achados || []).length);
  if (f === 'graves') return (prs || []).filter(p => { const c = vgConta(p.achados); return c.critica + c.alta > 0; });
  if (f === 'espera') return (prs || []).filter(p => ['fila', 'revisando', 'erro'].includes(p.estado));
  return (prs || []).slice();
}
/** O que o modo automático fez neste PR, em palavras ('' = nada a mostrar). Puro. */
function vgAutoTx(p) {
  if (!p || !p.autoFez || (p.autoSha && p.revisadoSha && p.autoSha !== p.revisadoSha)) return '';
  if (p.autoFez === 'aprovou') return 'aprovado pelo Vigia';
  if (p.autoFez === 'comentou') return 'comentado pelo Vigia';
  return p.autoMotivo && /próprio PR/.test(p.autoMotivo) ? 'não aprovado: é um PR seu' : '';
}
/** A ordem da lista: pelo número do PR, do maior (mais novo) pro menor; empate entre repositórios, pelo nome. Puro. */
function vgOrdena(prs) { return (prs || []).slice().sort((a, b) => (+b.number || 0) - (+a.number || 0) || String(a.slug || '').localeCompare(String(b.slug || ''))); }
/** Quantas revisões da espera podem começar agora. Puro. */
function vgCabem(nRodando, nEspera, vagas) { return Math.max(0, Math.min(nEspera, (vagas || VG_VAGAS) - nRodando)); }
/** O relatório dos problemas encontrados, em Markdown, de um ou vários PRs. Puro.
 *  `marcados` = { chave: [índices] } — o que a pessoa deixou marcado em cada PR (sem entrada = todos). */
function vgRelatorio(prs, marcados, quando) {
  const L = (prs || []).filter(Boolean), M = marcados || {};
  const de = p => (p.achados || []).filter((a, i) => !M[p.slug + '#' + p.number] || M[p.slug + '#' + p.number].includes(i));
  const rev = L.filter(p => p.revisadoEm || (p.achados || []).length), nao = L.filter(p => !rev.includes(p));
  const tot = { critica: 0, alta: 0, media: 0, baixa: 0, total: 0, provados: 0 };
  rev.forEach(p => { const c = vgConta(de(p)); Object.keys(tot).forEach(k => tot[k] += c[k]); });
  const ordem = { critica: 0, alta: 1, media: 2, baixa: 3 };
  const o = ['# Vigia de PRs — problemas encontrados', '', (quando ? 'Gerado em ' + quando + ' · ' : '') + rev.length + (rev.length === 1 ? ' PR revisado' : ' PRs revisados') + ' · ' + tot.total + (tot.total === 1 ? ' achado' : ' achados') + (tot.total ? ' (' + ['critica', 'alta', 'media', 'baixa'].filter(g => tot[g]).map(g => tot[g] + ' ' + VG_GRAV[g]).join(', ') + '; ' + tot.provados + ' com prova executada)' : ''), ''];
  if (rev.length > 1) {
    o.push('| PR | Título | Autor | Achados | Pior |', '|---|---|---|---|---|');
    rev.forEach(p => { const c = vgConta(de(p)), pior = c.critica ? 'critica' : c.alta ? 'alta' : c.media ? 'media' : c.baixa ? 'baixa' : ''; o.push('| ' + p.slug + ' #' + p.number + ' | ' + String(p.title || '').replace(/\|/g, '/') + ' | ' + (p.autor || '?') + ' | ' + c.total + ' | ' + (pior ? VG_GRAV[pior] : 'nada encontrado') + ' |'); });
    o.push('');
  }
  rev.forEach(p => {
    const A = de(p).slice().sort((a, b) => (ordem[a.gravidade] ?? 9) - (ordem[b.gravidade] ?? 9));
    o.push('## ' + p.slug + ' #' + p.number + ' — ' + (p.title || ''), '');
    o.push((p.url ? p.url + ' · ' : '') + 'por ' + (p.autor || '?') + ' → ' + (p.base || '?') + ' · commit `' + String(p.revisadoSha || p.headSha || '').slice(0, 9) + '` · ' + (p.rodou ? 'com provas executadas' : 'só leitura do código') + (p.desatualizado ? ' · **o PR recebeu commit novo depois desta revisão**' : ''), '');
    if (p.resumo) o.push(String(p.resumo).trim(), '');
    if (!A.length) { o.push('Nada encontrado neste PR.', ''); return; }
    A.forEach((a, i) => {
      o.push('### ' + (i + 1) + '. [' + (VG_GRAV[a.gravidade] || a.gravidade) + ' · ' + (VG_TIPO[a.tipo] || a.tipo) + '] ' + a.titulo, '');
      if (a.arquivo) o.push('`' + a.arquivo + (a.linha ? ':' + a.linha : '') + '` · ' + (a.confirmado ? 'provado (a prova rodou)' : 'suspeita (não foi executada)'), '');
      if (a.explicacao) o.push(String(a.explicacao).trim(), '');
      if (a.prova) o.push(a.confirmado ? 'Prova que rodou:' : 'O que foi observado:', '', '```', String(a.prova).slice(0, 4000), '```', '');
      if (a.correcao) o.push('**Como corrigir:** ' + String(a.correcao).trim(), '');
    });
  });
  if (nao.length) o.push('## Ainda não revisados', '', ...nao.map(p => '- ' + p.slug + ' #' + p.number + ' — ' + (p.title || '')), '');
  o.push('---', '_Revisão automática do Vigia de PRs (Starfork). Confira antes de agir: pode haver falso positivo._');
  return o.join('\n');
}
/** Nome do arquivo do relatório. Puro. */
function vgRelNome(prs, quando) {
  const L = prs || [], um = L.length === 1 ? L[0] : null;
  return ('vigia-' + (um ? String(um.slug).split('/').pop() + '-pr' + um.number : L.length + '-prs') + '-' + String(quando || '').replace(/[^0-9]/g, '').slice(0, 12)).replace(/[^A-Za-z0-9._-]/g, '-');
}
// @vigia-puro-fim

const VG = { cfg: null, prs: [], erros: [], quando: 0, varrendo: false, rodando: {}, espera: [], sel: {}, busca: '', filtro: 'todos', rel: null, aberto: {}, marcados: {}, rascunho: {}, sug: [], carregado: false, msg: '' };
const VG_IC = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><path d="M8 1.8 2.6 3.9v3.6c0 3.2 2.2 5.6 5.4 6.7 3.2-1.1 5.4-3.5 5.4-6.7V3.9z"/><path d="m5.8 8 1.6 1.6 2.9-3.1" stroke-linecap="round" stroke-linejoin="round"/></svg>';

function vgAtiva() { const t = (typeof tabById === 'function') ? tabById(activeTab) : null; return !!(t && t.kind === 'vigia'); }
function vgChave(p) { return p.slug + '#' + p.number; }
function vgHoje() { return new Date().toISOString().slice(0, 10); }
function vgFeitosHoje() { try { const v = JSON.parse(lsGet('vigiaDia') || '{}'); return v.dia === vgHoje() ? (+v.n || 0) : 0; } catch (_) { return 0; } }
function vgContaUma() { lsSet('vigiaDia', JSON.stringify({ dia: vgHoje(), n: vgFeitosHoje() + 1 })); }
function vgErro(e) { return String((e && e.message) || e || '').slice(0, 260); }
function vgPr(k) { return VG.prs.find(x => vgChave(x) === k) || null; }
function vgNRodando() { return Object.keys(VG.rodando).length; }
function vgTrabalhando() { return VG.varrendo || vgNRodando() > 0 || VG.espera.length > 0; }
/** O estado que a tela mostra: quem está numa vaga está "revisando"; quem espera a vez, "fila". */
function vgVisto(p) { const k = vgChave(p); return VG.rodando[k] ? Object.assign({}, p, { estado: 'revisando' }) : (VG.espera.some(e => e.k === k) ? Object.assign({}, p, { estado: 'fila', naVez: true }) : p); }
/** Os PRs que a lista mostra agora (busca + filtro), do número maior pro menor. */
function vgVisiveis() { return vgOrdena(vgFiltra(vgBusca(VG.prs.map(vgVisto), VG.busca), VG.filtro)); }
function vgSelecionados() { return VG.prs.filter(p => VG.sel[vgChave(p)]); }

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

/** Confere os PRs dos repositórios ligados, tira os que foram mergeados/fechados e põe na espera o que precisa de revisão.
 *  `manual` = a pessoa clicou. Não espera as revisões acabarem: elas seguem nas vagas, e a próxima conferência pode rodar no meio. */
async function vgConferir(manual) {
  if (VG.varrendo) { if (manual) toast('o Vigia já está conferindo', 'info'); return; }
  if (!VG.cfg) await vgCarrega();
  if (!VG.cfg || !(VG.cfg.repos || []).some(r => r.ativo !== false)) { if (manual) toast('Escolha pelo menos um repositório pra vigiar.', 'info'); return; }
  if (!manual && VG.cfg.ligado === false) return;
  VG.varrendo = true; VG.msg = 'conferindo os PRs abertos…'; vgPaint();
  try {
    const r = await invokeQuiet('vigia_varrer');
    VG.prs = (r && r.prs) || []; VG.erros = (r && r.erros) || []; VG.quando = Date.now();
    vgSairam((r && r.sairam) || []);
    const autos = VG.espera.filter(e => !e.manual).length + Object.values(VG.rodando).filter(x => !x.manual).length;
    const cand = VG.prs.filter(p => p.estado === 'fila' && !VG.rodando[vgChave(p)] && !VG.espera.some(e => e.k === vgChave(p)));
    const fila = vgFila(cand, vgFeitosHoje() + autos, VG_TETO_DIA);
    const espera = cand.length - fila.length;
    VG.msg = espera > 0 ? ('Cheguei ao teto de ' + VG_TETO_DIA + ' revisões automáticas por dia — ' + espera + (espera === 1 ? ' PR espera' : ' PRs esperam') + ' até amanhã (ou marque e revise agora).') : '';
    vgEnfileira(fila.map(vgChave), false);
  } catch (e) {
    VG.msg = 'Não consegui conferir os PRs: ' + vgErro(e);
  }
  VG.varrendo = false; vgPaint();
}
/** PRs que deixaram de estar abertos: saem da seleção, da espera e da tela, e a pessoa fica sabendo. */
function vgSairam(L) {
  if (!L.length) return;
  for (const x of L) { const k = x.slug + '#' + x.number; delete VG.sel[k]; delete VG.aberto[k]; delete VG.marcados[k]; delete VG.rascunho[k]; VG.espera = VG.espera.filter(e => e.k !== k); if (VG.rodando[k]) invoke('vigia_parar', { chave: k }).catch(() => {}); }
  const m = L.filter(x => x.como === 'mergeado').length, f = L.length - m, um = L.length === 1 ? L[0] : null;
  toast('Vigia — ' + (um ? um.slug.split('/').pop() + ' #' + um.number + ' foi ' + um.como : [m ? nPl(m, 'PR mergeado', 'PRs mergeados') : '', f ? nPl(f, 'PR fechado', 'PRs fechados') : ''].filter(Boolean).join(' e ')) + ' — ' + (L.length === 1 ? 'saiu' : 'saíram') + ' da lista.', 'info');
}

// @vigia-fila-inicio
/** Modo automático: revisão terminada num repositório em que a pessoa ligou → comenta e/ou aprova o PR sozinho.
 *  A regra (o que aprova, o que só comenta) e as travas (commit certo, uma vez só) são do motor: vigia_publicar. */
async function vgAuto(novo) {
  const cfg = ((VG.cfg && VG.cfg.repos) || []).find(r => r.slug === novo.slug);
  if (!cfg || !cfg.auto || novo.estado !== 'pronto' || novo.desatualizado || !novo.revisadoSha) return;
  const k = vgChave(novo), i = VG.prs.findIndex(x => vgChave(x) === k);
  try {
    const r = await invoke('vigia_publicar', { slug: novo.slug, number: novo.number, corpo: vgComentario(novo, null), sha: novo.revisadoSha });
    if (i >= 0) VG.prs[i] = r;
    const nome = novo.slug.split('/').pop() + ' #' + novo.number;
    if (r.autoFez === 'aprovou') toast('Vigia — ' + nome + ' aprovado no GitHub (nada grave encontrado)', 'ok');
    else if (r.autoFez === 'comentou') toast('Vigia — ' + nome + ': comentei os achados no PR', 'info');
  } catch (e) { if (i >= 0) VG.prs[i].autoErro = vgErro(e); }
}
/** Põe PRs na espera e começa os que couberem nas vagas (até 4 ao mesmo tempo). */
function vgEnfileira(chaves, manual) {
  let n = 0;
  for (const k of (chaves || [])) { if (!vgPr(k) || VG.rodando[k] || VG.espera.some(e => e.k === k)) continue; VG.espera.push({ k, manual: !!manual }); n++; }
  vgBomba(); return n;
}
function vgBomba() {
  let cabem = vgCabem(vgNRodando(), VG.espera.length, VG_VAGAS);
  while (cabem-- > 0) { const e = VG.espera.shift(), p = e && vgPr(e.k); if (p) vgRoda(p, e.manual); }
  vgPaint();
}
async function vgRoda(p, manual) {
  const k = vgChave(p), usadas = Object.values(VG.rodando).map(x => x.vaga);
  let vaga = 0; while (usadas.includes(vaga)) vaga++;
  VG.rodando[k] = { vaga, manual: !!manual, agora: 'baixando o PR numa pasta isolada…' }; vgPaint();
  try {
    const novo = await invoke('vigia_revisar', { slug: p.slug, number: p.number, model: null, vaga });
    if (!manual) vgContaUma();
    const i = VG.prs.findIndex(x => vgChave(x) === k); if (i >= 0) VG.prs[i] = novo;
    const c = vgConta(novo.achados);
    if (novo.estado === 'pronto' && c.total) {
      const grave = c.critica + c.alta;
      const tx = p.slug.split('/').pop() + ' #' + p.number + ': ' + c.total + (c.total === 1 ? ' achado' : ' achados') + (grave ? ' (' + grave + (grave === 1 ? ' grave' : ' graves') + ')' : '');
      if (grave && typeof pushNotif === 'function') pushNotif('Vigia de PRs', tx);
      toast('Vigia — ' + tx, grave ? 'warn' : 'info');
      VG.aberto[k] = VG.aberto[k] !== false && !!grave;
    } else if (manual && novo.estado === 'pronto') toast('Vigia — nada encontrado no #' + p.number, 'ok');
    await vgAuto(novo);
  } catch (e) {
    const m = vgErro(e), q = vgPr(k);
    if (/VIGIA_FECHADO/.test(m)) { VG.prs = VG.prs.filter(x => vgChave(x) !== k); delete VG.sel[k]; }
    else if (/VIGIA_CHEIO/.test(m)) { VG.espera.unshift({ k, manual: !!manual }); }
    else if (q && /VIGIA_STOPPED/.test(m)) { q.estado = 'fila'; }
    else if (q) { q.estado = 'erro'; q.erro = m; if (manual) showErr(e, 'O Vigia não conseguiu revisar o PR #' + p.number); }
  }
  delete VG.rodando[k];
  // vaga cheia no motor (outra janela do app, por exemplo): espera um pouco antes de tentar de novo, pra não girar em falso
  if (VG.espera.length && VG.espera[0].k === k) setTimeout(vgBomba, 4000); else vgBomba();
}
function vgRevisarAgora(k) {
  if (VG.rodando[k]) return toast('esse PR já está sendo revisado', 'info');
  if (!vgEnfileira([k], true) && VG.espera.some(e => e.k === k)) return toast('esse PR já está na espera', 'info');
  if (VG.espera.some(e => e.k === k)) toast('As ' + VG_VAGAS + ' vagas estão ocupadas — este PR entra assim que uma liberar.', 'info');
}
function vgRevisarMarcados() {
  const L = vgSelecionados(); if (!L.length) return toast('Marque os PRs que quer revisar.', 'info');
  const n = vgEnfileira(L.map(vgChave), true);
  toast(n ? ('Vigia — ' + nPl(n, 'PR na revisão', 'PRs na revisão') + (n > VG_VAGAS ? ', ' + VG_VAGAS + ' por vez' : '')) : 'Esses PRs já estão sendo revisados.', 'info');
}
function vgParar() { VG.espera = []; invoke('vigia_parar', { chave: null }).catch(() => {}); vgPaint(); }
// @vigia-fila-fim

// ---------------------------------------------------------------- relatório (o artefato com os problemas encontrados)
function vgAgoraTx() { const d = new Date(), z = n => String(n).padStart(2, '0'); return d.getFullYear() + '-' + z(d.getMonth() + 1) + '-' + z(d.getDate()) + ' ' + z(d.getHours()) + ':' + z(d.getMinutes()); }
function vgRelAbrir(chaves) {
  let L = (chaves ? chaves.map(vgPr).filter(Boolean) : vgSelecionados());
  if (!L.length) L = vgVisiveis().map(p => vgPr(vgChave(p))).filter(p => p && (p.revisadoEm || (p.achados || []).length));
  if (!L.some(p => p.revisadoEm || (p.achados || []).length)) return toast('Nenhum desses PRs foi revisado ainda — revise primeiro.', 'info');
  const quando = vgAgoraTx();
  VG.rel = { md: vgRelatorio(L, VG.marcados, quando), nome: vgRelNome(L, quando), n: L.length, salvo: null };
  vgPaint(); const pg = $id('vigiaPage'); if (pg) pg.scrollTop = 0;
}
/** A página do relatório pra abrir fora do app: o mesmo texto, já formatado, sem depender de nada. */
function vgRelPagina(md) {
  return '<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Vigia de PRs — problemas encontrados</title><style>:root{color-scheme:light dark}body{font:15px/1.55 system-ui,sans-serif;max-width:860px;margin:0 auto;padding:32px 20px 80px}h1{font-size:24px}h2{font-size:18px;margin-top:36px;padding-top:18px;border-top:1px solid}h3{font-size:15px;margin-top:22px}pre{padding:10px 12px;border:1px solid;border-radius:6px;overflow-x:auto;white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px}code{font-family:ui-monospace,monospace;font-size:.92em}table{border-collapse:collapse;width:100%}td,th{border:1px solid;padding:5px 9px;text-align:left;font-size:13px}</style></head><body>' + mdToHtml(md) + '</body></html>';
}
async function vgRelSalvar() {
  const r = VG.rel; if (!r) return;
  try { r.salvo = await invoke('vigia_relatorio_salvar', { nome: r.nome, md: r.md, html: vgRelPagina(r.md) }); toast('Relatório guardado em ' + r.salvo.pasta, 'ok'); }
  catch (e) { showErr(e, 'Não consegui guardar o relatório'); }
  vgPaint();
}
function vgRelHtml() {
  const r = VG.rel;
  return `<div class="vgpg vgrel">
    <header class="vgh">
      <div><button type="button" class="btn sm quiet" id="vgRelVolta">← voltar pros PRs</button><h1>Problemas encontrados</h1><p>${nPl(r.n, 'PR', 'PRs')} neste relatório. Em cada PR entram só os achados que você deixou marcados.</p></div>
      <div class="vgh-a">
        <button type="button" class="btn sm" id="vgRelCopia">copiar</button>
        <button type="button" class="btn sm primary" id="vgRelSalva">${r.salvo ? 'guardar de novo' : 'Guardar como arquivo'}</button>
        ${r.salvo ? '<button type="button" class="btn sm" id="vgRelPasta">mostrar na pasta</button>' : ''}
      </div>
    </header>
    ${r.salvo ? `<p class="vgnota">Guardado em <span class="mono">${esc(r.salvo.md)}</span>${r.salvo.html ? ' e na versão em página (.html), na mesma pasta.' : '.'}</p>` : ''}
    <article class="mdview vgrel-d" id="vgRelDoc">${mdToHtml(r.md)}</article>
  </div>`;
}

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
    <label class="vgtg" title="O que o Vigia faz no GitHub, em seu nome, quando termina de revisar um PR deste repositório">ao terminar <select class="in" data-vgauto="${i}">${Object.keys(VG_AUTO).map(k => `<option value="${k}"${(r.auto || '') === k ? ' selected' : ''}>${VG_AUTO[k]}</option>`).join('')}</select></label>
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
  const k = vgChave(p), s = vgSelo(p), c = vgConta(p.achados), aberto = !!VG.aberto[k], rod = VG.rodando[k], rev = !!rod;
  const cfg = (VG.cfg.repos || []).find(r => r.slug === p.slug) || {};
  const corpo = !aberto ? '' : `<div class="vgpr-b">
      ${p.desatualizado && c.total ? '<p class="vgnota">O PR recebeu commit novo depois desta revisão — os achados abaixo são do commit anterior.</p>' : ''}
      ${p.resumo ? `<div class="vgres">${mdToHtml(p.resumo)}</div>` : ''}
      ${p.estado === 'erro' ? `<p class="vgnota bad">${esc(p.erro || 'A revisão falhou.')}</p>` : ''}
      ${c.total ? `<ul class="vgachs">${p.achados.map((a, i) => vgAchadoHtml(a, i, k)).join('')}</ul>` : (p.estado === 'pronto' ? '<p class="cmdhint">Ele não achou brecha, código ruim nem função mal usada no que este PR mudou.</p>' : '')}
      ${p.revisadoEm ? `<p class="cmdhint">Revisado ${typeof cmdHa === 'function' ? cmdHa(p.revisadoEm) : ''} · commit ${esc(String(p.revisadoSha || '').slice(0, 9))} · ${p.rodou ? 'rodando provas' : 'só leitura'}${p.ms ? ' · ' + Math.round(p.ms / 1000) + ' s' : ''}${p.comentadoEm ? ' · comentado no PR' : ''}${vgAutoTx(p) ? ' · ' + esc(vgAutoTx(p)) + ' (automático)' : ''}</p>` : ''}
      ${p.autoErro ? `<p class="vgnota bad">O automático não conseguiu publicar no PR: ${esc(p.autoErro)}</p>` : ''}
      ${VG.rascunho[k] !== undefined ? `<div class="vgcom"><span class="cmdhint">Este é o texto que vai pro PR, em seu nome. Confira e edite antes de enviar.</span><textarea class="in" data-vgtexto="${escA(k)}" rows="10">${esc(VG.rascunho[k])}</textarea>
        <div class="vgacts"><button type="button" class="btn sm primary" data-vgenvia="${escA(k)}">Comentar no PR</button><button type="button" class="btn sm quiet" data-vgcancela="${escA(k)}">cancelar</button></div></div>`
      : `<div class="vgacts">
        ${rev ? `<button type="button" class="btn sm" data-vgpara1="${escA(k)}">parar esta revisão</button>` : `<button type="button" class="btn sm${p.estado === 'fila' || p.estado === 'erro' ? ' primary' : ''}" data-vgrevisa="${escA(k)}"${p.naVez ? ' disabled' : ''}>${p.naVez ? 'esperando uma vaga…' : p.revisadoEm ? 'Revisar de novo' : 'Revisar agora'}</button>`}
        ${c.total ? `<button type="button" class="btn sm" data-vgcomenta="${escA(k)}">Comentar no PR…</button><button type="button" class="btn sm" data-vgtarefa="${escA(k)}">Criar tarefa pra corrigir</button><button type="button" class="btn sm" data-vgrel1="${escA(k)}">Gerar relatório</button><button type="button" class="btn sm quiet" data-vgcopia="${escA(k)}">copiar</button>` : ''}
        <button type="button" class="btn sm quiet" data-vglink="${escA(p.url || '')}">abrir no GitHub ↗</button>
      </div>`}
    </div>`;
  return `<article class="vgpr${aberto ? ' open' : ''}${VG.sel[k] ? ' vgmarc' : ''}" data-vgk="${escA(k)}">
    <div class="vgpr-l"><input type="checkbox" class="vgpr-c" data-vgsel="${escA(k)}"${VG.sel[k] ? ' checked' : ''} aria-label="marcar o PR #${p.number} de ${escA(p.slug)}">
    <button type="button" class="vgpr-h" data-vgabre="${escA(k)}" aria-expanded="${aberto}">
      <span class="vgnum mono">#${p.number}</span>
      <span class="vgpr-t"><b>${esc(p.title || '')}</b><small>${esc(p.slug)} · ${esc(p.autor || '?')} → ${esc(p.base || '')}${cfg.rodar ? '' : ' · só leitura'}${vgAutoTx(p) ? ' · ' + esc(vgAutoTx(p)) : ''}</small></span>
      <span class="vgselo t-${s.tom}">${rev ? '<span class="pltyping"><i></i><i></i><i></i></span> ' + esc(rod.agora || 'revisando…') : esc(p.naVez ? 'esperando uma vaga' : s.tx)}</span>
    </button></div>${corpo}</article>`;
}
function vgHtml() {
  if (!VG.carregado) return `<div class="vgpg"><p class="cmdhint">carregando…</p></div>`;
  if (VG.rel) return vgRelHtml();
  const R = VG.cfg.repos || [], falta = VG.sug.filter(s => !R.some(r => r.slug.toLowerCase() === s.toLowerCase())).slice(0, 8);
  const prs = vgVisiveis(), total = VG.prs.length, nSel = vgSelecionados().length, nRod = vgNRodando(), nEsp = VG.espera.length;
  const todosVis = prs.length > 0 && prs.every(p => VG.sel[vgChave(p)]), comRev = VG.prs.filter(p => p.revisadoEm || (p.achados || []).length).length;
  const feitos = vgFeitosHoje();
  return `<div class="vgpg">
    <header class="vgh">
      <div><h1>Vigia de PRs</h1><p>Um agente confere os PRs abertos dos repositórios que você escolher e procura brecha de segurança, código mal escrito e função usada do jeito errado. Nada é comentado no GitHub sem o seu clique — a não ser nos repositórios em que você ligar "comentar" ou "aprovar sozinho".</p></div>
      <div class="vgh-a">
        <label class="vgtg" title="Desligado, ele só confere quando você clica"><input type="checkbox" id="vgLigado"${VG.cfg.ligado === false ? '' : ' checked'}> conferir sozinho a cada <select class="in" id="vgCada">${[5, 10, 15, 30, 60].map(m => `<option value="${m}"${+VG.cfg.cadaMin === m ? ' selected' : ''}>${m} min</option>`).join('')}</select></label>
        ${nRod || nEsp ? `<button type="button" class="btn sm" id="vgPara">${(typeof IC !== 'undefined' && IC.stop) || ''} parar as revisões</button>` : ''}
        <button type="button" class="btn sm${nRod || nEsp ? '' : ' primary'}" id="vgAgora"${VG.varrendo ? ' disabled' : ''}>${VG.varrendo ? 'conferindo…' : 'Conferir agora'}</button>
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
    <section class="vgsec"><h2>Pull requests <small>${total ? total + ' abertos' + (prs.length !== total ? ' · mostrando ' + prs.length : '') + ' · ' + feitos + ' de ' + VG_TETO_DIA + ' revisões automáticas hoje' : ''}${nRod || nEsp ? ' · revisando ' + nRod + ' de ' + VG_VAGAS + (nEsp ? ', ' + nEsp + ' na espera' : '') : ''}</small></h2>
      ${total ? `<div class="vgbar">
        <label class="vgtg vgbar-t" title="Marcar todos os PRs que estão aparecendo"><input type="checkbox" id="vgTodos"${todosVis ? ' checked' : ''}${prs.length ? '' : ' disabled'}> todos</label>
        <input class="in vgbar-q" id="vgBusca" type="search" value="${escA(VG.busca)}" placeholder="pesquisar: número, título, autor, repositório, arquivo…" autocomplete="off" spellcheck="false" aria-label="pesquisar pull requests">
        <select class="in vgbar-f" id="vgFiltro" aria-label="mostrar">${[['todos', 'todos'], ['achados', 'com achados'], ['graves', 'com achado grave'], ['espera', 'esperando revisão']].map(o => `<option value="${o[0]}"${VG.filtro === o[0] ? ' selected' : ''}>${o[1]}</option>`).join('')}</select>
        <button type="button" class="btn sm${nSel ? ' primary' : ''}" id="vgRevMarc"${nSel ? '' : ' disabled'} title="Revisa os PRs marcados, até ${VG_VAGAS} ao mesmo tempo">Revisar marcados${nSel ? ' (' + nSel + ')' : ''}</button>
        <button type="button" class="btn sm" id="vgRelGera"${nSel || comRev ? '' : ' disabled'} title="Um documento com os problemas encontrados nos PRs marcados (ou em todos os já revisados, se nenhum estiver marcado)">Gerar relatório${nSel ? ' (' + nSel + ')' : ''}</button>
      </div>` : ''}
      ${prs.length ? prs.map(vgPrHtml).join('') : `<p class="cmdhint">${total ? 'Nenhum PR bate com a pesquisa. ' + (VG.busca ? 'Só aparecem os PRs ABERTOS dos repositórios da lista.' : '') : R.length ? (VG.quando ? 'Nenhum PR aberto nos repositórios da lista.' : 'Clique em "Conferir agora" pra buscar os PRs abertos.') : 'Os PRs aparecem aqui depois que você adicionar um repositório.'}</p>`}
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
  if (volta && (fid === 'vgNovo' || fid === 'vgBusca' || fk)) { if (val !== undefined && fid === 'vgNovo') volta.value = val; try { volta.focus({ preventScroll: true }); if (pos != null) volta.setSelectionRange(pos, pos); } catch (_) { } }
}
function vgEscolhidos(k) { const p = VG.prs.find(x => vgChave(x) === k), m = VG.marcados[k]; return m || (p ? (p.achados || []).map((_, i) => i) : []); }

async function vgClick(e) {
  const b = e.target.closest('[data-vgabre],[data-vgrevisa],[data-vgpara1],[data-vgrel1],[data-vgcomenta],[data-vgenvia],[data-vgcancela],[data-vgtarefa],[data-vgcopia],[data-vglink],[data-vgtira],[data-vgsug],#vgAgora,#vgPara,#vgRevMarc,#vgRelGera,#vgRelVolta,#vgRelCopia,#vgRelSalva,#vgRelPasta');
  if (!b) return;
  const d = b.dataset;
  if (b.id === 'vgRevMarc') return vgRevisarMarcados();
  if (b.id === 'vgRelGera') return vgRelAbrir(null);
  if (b.id === 'vgRelVolta') { VG.rel = null; return vgPaint(); }
  if (b.id === 'vgRelCopia') { try { await navigator.clipboard.writeText(VG.rel.md); toast('relatório copiado', 'ok'); } catch (_) { toast('não consegui copiar', 'warn'); } return; }
  if (b.id === 'vgRelSalva') return vgRelSalvar();
  if (b.id === 'vgRelPasta') { if (VG.rel && VG.rel.salvo) invoke('open_folder', { path: VG.rel.salvo.pasta }).catch(err => showErr(err, 'Não consegui abrir a pasta')); return; }
  if (d.vgpara1) { invoke('vigia_parar', { chave: d.vgpara1 }).catch(() => {}); return; }
  if (d.vgrel1) return vgRelAbrir([d.vgrel1]);
  if (b.id === 'vgAgora') return vgConferir(true);
  if (b.id === 'vgPara') return vgParar();
  if (d.vgabre) { VG.aberto[d.vgabre] = !VG.aberto[d.vgabre]; return vgPaint(); }
  if (d.vgsug) return vgAdicionar(d.vgsug);
  if (d.vglink !== undefined) { if (d.vglink && typeof openExternal === 'function') openExternal(d.vglink); else if (d.vglink) invoke('open_url', { url: d.vglink }).catch(() => {}); return; }
  if (d.vgtira !== undefined) {
    const r = VG.cfg.repos[+d.vgtira]; if (!r) return;
    if (!(await askYes('Tirar ' + r.slug + ' do Vigia? Os achados guardados deixam de aparecer.'))) return;
    VG.cfg.repos.splice(+d.vgtira, 1); VG.espera = VG.espera.filter(x => !x.k.startsWith(r.slug + '#')); Object.keys(VG.sel).forEach(k => { if (k.startsWith(r.slug + '#')) delete VG.sel[k]; }); VG.prs = VG.prs.filter(p => p.slug !== r.slug); return vgSalva();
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
  if (t.id === 'vgFiltro') { VG.filtro = t.value; return vgPaint(); }
  if (t.id === 'vgTodos') { vgVisiveis().forEach(p => { if (t.checked) VG.sel[vgChave(p)] = true; else delete VG.sel[vgChave(p)]; }); return vgPaint(); }
  if (d.vgsel) { if (t.checked) VG.sel[d.vgsel] = true; else delete VG.sel[d.vgsel]; return vgPaint(); }
  if (t.id === 'vgCada') { VG.cfg.cadaMin = +t.value || 10; return vgSalva(); }
  if (d.vgativo !== undefined) { VG.cfg.repos[+d.vgativo].ativo = t.checked; return vgSalva(); }
  if (d.vgauto !== undefined) {
    const r = VG.cfg.repos[+d.vgauto], quer = t.value, antes = r.auto || '';
    if (!quer) { r.auto = ''; return vgSalva(); }
    t.value = antes;
    const aprova = quer === 'aprovar';
    askYes('Deixar o Vigia ' + (aprova ? 'COMENTAR e APROVAR' : 'COMENTAR') + ' sozinho os PRs de ' + r.slug + ', em seu nome?\n\n' +
      (aprova ? '• Sem achado (ou só achado baixo): ele APROVA o PR — e essa aprovação conta nas regras de merge do repositório.\n• Com achado crítico, alto ou médio: ele comenta os achados e NÃO aprova.\n' : '• Com achado: ele comenta os achados no PR. Sem achado, não escreve nada.\n') +
      '• Vale só pro commit que ele revisou, uma vez por commit. PR seu o GitHub não deixa aprovar.\n\nÉ uma IA: pode deixar passar um problema, e um PR mal-intencionado pode tentar enganá-la. Quem acompanha o PR é avisado pelo GitHub a cada comentário.').then(ok => { if (ok) { r.auto = quer; vgSalva(); } else vgPaint(); });
    return;
  }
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
  pg.addEventListener('input', e => { const k = e.target.dataset && e.target.dataset.vgtexto; if (k) VG.rascunho[k] = e.target.value; if (e.target.id === 'vgBusca') { VG.busca = e.target.value; vgPaint(); } });
  pg.addEventListener('submit', e => { if (e.target.id === 'vgAdd') { e.preventDefault(); const i = $id('vgNovo'), v = i.value; i.value = ''; vgAdicionar(v); } });
}

// ---------------------------------------------------------------- aba, lateral e relógio
if (typeof VIEW_META !== 'undefined') { VIEW_META.vigia = { title: 'Vigia de PRs', icon: VG_IC }; VIEW_OVERLAY.vigia = 'vigiaOverlay'; }
if (typeof SEM_NAV !== 'undefined') SEM_NAV.vigia = 'vigiaBtn';
if (typeof viewOpen === 'function' && !viewOpen.__vigia) {
  const vo = viewOpen;
  viewOpen = function (kind) {
    if (kind === 'vigia') { vgMount(); VG.html = ''; if (typeof ovShow === 'function') ovShow('vigiaOverlay'); if (!VG.carregado) vgCarrega(); else { vgPaint(); if (VG.quando && Date.now() - VG.quando > 120000 && VG.cfg && VG.cfg.ligado !== false) vgConferir(false); } return; }
    return vo.apply(this, arguments);
  };
  viewOpen.__vigia = true;
}
function openVigia() { openTab('vigia'); }
bindClick('vigiaBtn', openVigia);
/* cada vaga manda o próprio andamento: a linha vai pro PR que está nela */
try { for (let v = 0; v < VG_VAGAS; v++) window.__TAURI__.event.listen('vigia-activity-' + v, ev => { const l = String((ev && ev.payload && ev.payload.line) || ''), x = Object.values(VG.rodando).find(r => r.vaga === v); if (l && l !== '__MCP_FALHOU__' && x) { x.agora = l.slice(0, 70); vgPaint(); } }); } catch (_) { }
// o relógio: confere sozinho no intervalo escolhido, mesmo com a aba fechada (o tickLoop nunca sobrepõe duas rodadas)
if (typeof tickLoop === 'function') tickLoop('vigiaTick', async () => { if (!VG.cfg) await vgCarrega(); if (VG.cfg && VG.cfg.ligado !== false) await vgConferir(false); }, () => Math.max(3, +((VG.cfg && VG.cfg.cadaMin) || 10)) * 60000, 45000, { local: true });
