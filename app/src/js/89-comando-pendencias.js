// ---------- COMANDO · PENDÊNCIAS DA PESSOA (09/12) ----------
// O Comando é o assistente pessoal: o que a pessoa diz que TEM PRA FAZER vira uma pendência dela — uma anotação que fica
// à vista, do lado da conversa. Cada pendência pode ter várias tarefas ligadas; o painel mostra como cada uma está, e
// quando todas terminam o Comando avisa que dá pra concluir. Quem conclui é a pessoa (ou o agente, a pedido dela).
// A lista é dela e fica nesta máquina (~/.constellation/pendencias.json).

// @pendencias-puro-inicio
const CMD_PEND = new Set(['anotar_pendencia', 'ligar_pendencia', 'concluir_pendencia', 'reabrir_pendencia']);
function pdNorm(s) { return String(s || '').normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/\s+/g, ' ').trim(); }

/** Uma pendência nova. Puro. */
function pdNova(texto, agora, id, detalhe) {
  const p = { id: id || ('p' + (agora || 0).toString(36) + Math.random().toString(36).slice(2, 6)), texto: String(texto || '').replace(/\s+/g, ' ').trim().slice(0, 400), criada: agora || 0, feita: false, feitaEm: 0, tarefas: [], avisada: false };
  const d = String(detalhe || '').trim(); if (d) p.detalhe = d.slice(0, 12000);
  return p;
}
/** O que a pessoa disse numa tacada só (lembrete + o material colado) → { texto curto, detalhe }. Puro.
 *  Texto curto fica como veio; texto longo vira a 1ª frase (até 140) e o resto inteiro vai pro detalhe. */
function pdReparte(texto, detalhe) {
  const t = String(texto || '').trim(), d = String(detalhe || '').trim();
  if (t.length <= 180) return { texto: t.replace(/\s+/g, ' '), detalhe: d };
  const uma = t.replace(/\s+/g, ' '), fim = uma.slice(0, 140).search(/[.!?;\n](\s|$)/), curto = (fim > 30 ? uma.slice(0, fim) : uma.slice(0, 137).replace(/\s+\S*$/, '') + '…');
  return { texto: curto, detalhe: d ? d + '\n\n' + t : t };
}

/** A lista como veio do disco → só o que a tela entende. Puro. */
function pdSaneia(lista) {
  const vistos = new Set();
  return (Array.isArray(lista) ? lista : []).filter(p => p && typeof p === 'object' && p.id && String(p.texto || '').trim() && !vistos.has(p.id) && vistos.add(p.id)).slice(0, 500).map(p => ({
    id: String(p.id), texto: String(p.texto).replace(/\s+/g, ' ').trim().slice(0, 400), criada: +p.criada || 0, feita: !!p.feita, feitaEm: +p.feitaEm || 0, avisada: !!p.avisada, ...(String(p.detalhe || '').trim() ? { detalhe: String(p.detalhe).trim().slice(0, 12000) } : {}),
    tarefas: (Array.isArray(p.tarefas) ? p.tarefas : []).filter(t => t && t.id).slice(0, 40).map(t => ({ id: String(t.id), code: String(t.code || ''), title: String(t.title || '').slice(0, 160), repo: String(t.repo || '') })),
  }));
}

/** Como estão as tarefas ligadas. estadoDe(tarefa) → { fim, entregue, st } ou null (não sei: outro projeto, apagada). Puro.
 *  pronta = tem tarefa ligada e TODAS terminaram. Tarefa de estado desconhecido nunca conta como terminada. */
function pdEstado(p, estadoDe) {
  const L = (p && p.tarefas) || [], E = L.map(t => estadoDe ? estadoDe(t) : null);
  const fim = E.filter(e => e && e.fim).length, semEntrega = E.filter(e => e && e.fim && !e.entregue).length, nsei = E.filter(e => !e).length;
  return { total: L.length, fim, abertas: L.length - fim - nsei, nsei, semEntrega, pronta: L.length > 0 && fim === L.length };
}

/** Acha UMA pendência pelo que a pessoa (ou a IA) disse: o número dela na lista de abertas, o id, ou um pedaço do texto.
 *  → { um } | { varios:[…] } | { nenhum:true }. Puro. `incluiFeitas` pra reabrir. */
function pdAcha(lista, q, incluiFeitas) {
  const L = (lista || []).filter(p => incluiFeitas ? true : !p.feita), s = pdNorm(q).replace(/^(a |o )?(pendencia|pendência|item|numero|número|n[ºo]\.?)\s*/, '');
  if (!s) return { nenhum: true };
  const porId = L.find(p => p.id === String(q).trim()); if (porId) return { um: porId };
  if (/^\d{1,3}$/.test(s)) { const abertas = (lista || []).filter(p => !p.feita), p = abertas[+s - 1]; return p && (incluiFeitas || !p.feita) ? { um: p } : { nenhum: true }; }
  const exato = L.filter(p => pdNorm(p.texto) === s); if (exato.length === 1) return { um: exato[0] };
  const pal = s.split(' ').filter(w => w.length >= 3);
  const M = L.filter(p => { const t = pdNorm(p.texto); return t.includes(s) || (pal.length >= 1 && pal.every(w => t.includes(w))); });
  if (M.length === 1) return { um: M[0] };
  return M.length ? { varios: M.slice(0, 6) } : { nenhum: true };
}

/** A lista em texto, pro agente (e pra voz). Puro. */
function pdTexto(lista, estadoDe) {
  const A = (lista || []).filter(p => !p.feita), F = (lista || []).filter(p => p.feita);
  if (!A.length && !F.length) return 'A pessoa não tem nenhuma pendência anotada.';
  const linha = (p, i) => { const e = pdEstado(p, estadoDe), t = (p.tarefas || []).map(x => { const s = estadoDe ? estadoDe(x) : null; return (x.code || x.title || x.id) + ' (' + (s ? s.st : 'estado desconhecido — é de outro projeto') + ')'; }).join(', ');
    return (i + 1) + ') ' + p.texto + (p.detalhe ? ' [tem detalhes guardados: ' + p.detalhe.length + ' caracteres — pra ler, ver pendencias com alvo = ' + (i + 1) + ']' : '') + (t ? ' — tarefas ligadas: ' + t : ' — sem tarefa ligada') + (e.pronta ? ' — PRONTA PRA CONCLUIR: todas as tarefas ligadas terminaram' + (e.semEntrega ? ' (' + e.semEntrega + ' encerrada(s) sem entregar)' : '') : ''); };
  return 'Pendências abertas da pessoa (' + A.length + '):\n' + (A.map(linha).join('\n') || '(nenhuma)') + (F.length ? '\nConcluídas: ' + F.length + (F.length <= 5 ? ' — ' + F.map(p => '“' + p.texto.slice(0, 60) + '”').join('; ') : '') : '');
}

/** Resumo de uma linha pro contexto de cada conversa. Puro. */
function pdResumo(lista, estadoDe) {
  const A = (lista || []).filter(p => !p.feita); if (!A.length) return '';
  const prontas = A.filter(p => pdEstado(p, estadoDe).pronta).length;
  return A.length + (A.length === 1 ? ' aberta' : ' abertas') + (prontas ? ' (' + prontas + ' pronta' + (prontas === 1 ? '' : 's') + ' pra concluir)' : '') + ': ' + A.slice(0, 8).map((p, i) => (i + 1) + ') ' + p.texto.slice(0, 70)).join(' · ');
}
// @pendencias-puro-fim

const PD = { itens: null, ligando: '', carregando: false, verFeitas: false };
function pdLista() { return PD.itens || []; }
async function pdCarrega() {
  if (PD.itens || PD.carregando) return pdLista();
  PD.carregando = true;
  try { PD.itens = pdSaneia(await invokeQuiet('pendencias_ler')); } catch (_) { PD.itens = []; }
  PD.carregando = false; if (typeof cmdPaint === 'function' && cmdAtiva()) cmdPaint();
  return pdLista();
}
function pdGrava() { return invokeQuiet('pendencias_gravar', { itens: pdLista() }).catch(e => { try { showErr(e, 'Não consegui guardar as pendências'); } catch (_) { } }); }
/** O estado de uma tarefa ligada, com o que o app sabe AGORA. null = não sei (outro projeto que não está aberto, apagada). */
function pdEstadoDe(t) {
  const x = (typeof cmdTaskAny === 'function' && cmdTaskAny(t.id)) || (typeof cmdAllTasks === 'function' && cmdAllTasks().find(k => k.id === t.id)) || null;
  if (!x) return null;
  const st = taskSt(x);
  return { fim: taskEncerrada(x), entregue: ['merged', 'done'].includes(x.status), st: stLabel(st), cor: stColor(st) };
}
function pdTarefaRef(q) {
  const refs = (typeof cmdRefs === 'function' ? cmdRefs() : []);
  const todas = refs.concat((typeof cmdAllTasks === 'function' ? cmdAllTasks() : []).filter(t => taskEncerrada(t) && !refs.some(r => r.id === t.id)).map(t => ({ id: t.id, ref: cmdCode(t) || t.id, code: cmdCode(t), title: mdTitle(t.title || ''), repo: t.repo || cmdRepo() })));
  const r = cmdRefTask(q, todas);
  return r ? { id: r.id, code: r.code || '', title: r.title || '', repo: r.repo || cmdRepo() } : null;
}
function pdAdiciona(texto, tarefas, detalhe) {
  const r = pdReparte(texto, detalhe), p = pdNova(r.texto, Date.now(), '', r.detalhe); if (!p.texto) return null;
  (tarefas || []).forEach(t => { if (t && !p.tarefas.some(x => x.id === t.id)) p.tarefas.push(t); });
  PD.itens = [p].concat(pdLista()); pdGrava(); return p;
}
function pdConclui(p, feita) { p.feita = feita !== false; p.feitaEm = p.feita ? Date.now() : 0; if (!p.feita) p.avisada = false; pdGrava(); }

/** O que o agente (ou o planejador) pediu sobre pendências. Devolve o texto do que aconteceu. */
async function pdAgir(p) {
  await pdCarrega();
  const L = pdLista(), nomes = (x) => (x.varios || []).map(v => '“' + v.texto.slice(0, 60) + '”').join('; ');
  if (p.acao === 'anotar_pendencia') {
    const tx = String(p.texto || p.titulo || '').trim(); if (tx.length < 3) return 'NADA foi feito: diga o que anotar (texto).';
    const ts = [], faltou = [];
    (p.tarefas || []).forEach(q => { const r = pdTarefaRef(q); if (r) ts.push(r); else faltou.push(q); });
    const igual = L.find(x => !x.feita && pdNorm(x.texto) === pdNorm(pdReparte(tx, '').texto));
    if (igual) { ts.forEach(t => { if (!igual.tarefas.some(x => x.id === t.id)) igual.tarefas.push(t); }); pdGrava(); cmdPaint(); return 'Essa pendência já estava anotada (“' + igual.texto + '”)' + (ts.length ? '; liguei ' + ts.map(t => t.code || t.title).join(', ') + ' a ela.' : '.'); }
    const n = pdAdiciona(tx, ts, p.detalhe); cmdPaint();
    return 'Anotei a pendência: “' + n.texto + '”' + (n.detalhe ? ' (com os detalhes guardados junto: ' + n.detalhe.length + ' caracteres)' : '') + (ts.length ? ' — ligada a ' + ts.map(t => t.code || t.title).join(', ') : '') + '.' + (faltou.length ? ' NÃO achei estas tarefas pra ligar: ' + faltou.join(', ') + '.' : '') + ' Ela aparece no painel Minhas pendências.';
  }
  const a = pdAcha(L, p.alvo || p.texto, p.acao === 'reabrir_pendencia');
  if (a.nenhum) return 'NADA foi feito: não achei a pendência “' + (p.alvo || p.texto || '') + '”. ' + pdTexto(L, pdEstadoDe);
  if (a.varios) return 'NADA foi feito: mais de uma pendência parecida: ' + nomes(a) + '. Pergunte qual.';
  const x = a.um;
  if (p.acao === 'ligar_pendencia') {
    const ts = [], faltou = [];
    (p.tarefas || []).forEach(q => { const r = pdTarefaRef(q); if (r) ts.push(r); else faltou.push(q); });
    if (!ts.length && !faltou.length && typeof CMD !== 'undefined' && CMD.sel) { const f = pdTarefaRef(CMD.sel) || (() => { const t = cmdTaskAny(CMD.sel); return t ? { id: t.id, code: cmdCode(t) || '', title: mdTitle(t.title || ''), repo: t.repo || cmdRepo() } : null; })(); if (f) ts.push(f); }
    if (!ts.length) return 'NADA foi feito: não achei ' + (faltou.length ? 'estas tarefas: ' + faltou.join(', ') : 'nenhuma tarefa pra ligar (campo tarefas)') + '.';
    const novas = ts.filter(t => !x.tarefas.some(k => k.id === t.id)); novas.forEach(t => x.tarefas.push(t)); x.avisada = false; pdGrava(); cmdPaint();
    return (novas.length ? 'Liguei ' + novas.map(t => t.code || t.title).join(', ') + ' à pendência “' + x.texto + '”.' : 'Essas tarefas já estavam ligadas à pendência “' + x.texto + '”.') + (faltou.length ? ' Não achei: ' + faltou.join(', ') + '.' : '');
  }
  if (p.acao === 'concluir_pendencia') {
    if (x.feita) return 'A pendência “' + x.texto + '” já estava concluída.';
    const e = pdEstado(x, pdEstadoDe); pdConclui(x, true); cmdPaint();
    return 'Concluí a pendência “' + x.texto + '”.' + (e.total && !e.pronta ? ' Atenção: ' + (e.abertas + e.nsei) + ' das ' + e.total + ' tarefas ligadas ainda NÃO terminaram — diga isso à pessoa.' : '');
  }
  if (p.acao === 'reabrir_pendencia') { if (!x.feita) return 'A pendência “' + x.texto + '” já está aberta.'; pdConclui(x, false); cmdPaint(); return 'Reabri a pendência “' + x.texto + '”.'; }
  return 'NADA foi feito: ação de pendência desconhecida.';
}

/** O agente acabou de receber a lista (ou o resumo) com as pendências prontas: ele mesmo conta pra pessoa — o aviso
 *  automático não repete a mesma coisa logo em seguida. */
function pdAgenteJaSabe() { let mudou = false; for (const p of pdLista()) { if (!p.feita && !p.avisada && pdEstado(p, pdEstadoDe).pronta) { p.avisada = true; mudou = true; } } if (mudou) pdGrava(); }
/** Todas as tarefas ligadas terminaram → o Comando avisa UMA vez (no chat, e por notificação se o app não está à vista). */
function pdVigia() {
  if (!PD.itens) return;
  let mudou = false;
  for (const p of pdLista()) {
    if (p.feita || p.avisada) continue;
    const e = pdEstado(p, pdEstadoDe); if (!e.pronta) continue;
    p.avisada = true; mudou = true;
    const tx = 'A pendência “' + p.texto + '” está pronta pra concluir: ' + (e.total === 1 ? 'a tarefa ligada terminou' : 'as ' + e.total + ' tarefas ligadas terminaram') + (e.semEntrega ? ' (' + e.semEntrega + ' foi encerrada sem entregar)' : '') + '. Marque como concluída no painel, ou me diga “conclui”.';
    try { cmdMsgs().push({ r: 'bot', k: 'md', text: tx }); if (typeof CMD !== 'undefined') { CMD.unread = (CMD.unread || 0) + 1; if (typeof cmdBadge === 'function') cmdBadge(); } } catch (_) { }
    try { if (typeof pushNotif === 'function' && (document.hidden || !cmdAtiva())) pushNotif('Pendência pronta pra concluir', p.texto); } catch (_) { }
  }
  if (mudou) { pdGrava(); if (cmdAtiva()) cmdPaint(true); }
}

// ---------------------------------------------------------------- painel
function pdItemHtml(p, n) {
  const e = pdEstado(p, pdEstadoDe);
  const chips = (p.tarefas || []).map(t => { const s = pdEstadoDe(t); return `<span class="pdt${s && s.fim ? ' fim' : ''}"><button type="button" class="pdt-b" data-cmdopen="${escA(t.id)}" title="${escA((t.title || '') + (s ? ' — ' + s.st : ' — de outro projeto: abra o projeto pra ver o estado'))}"><i class="cmddot" style="background:${s ? s.cor : 'var(--muted)'}"></i>${esc(t.code || (t.title || '').slice(0, 28) || 'tarefa')}<small>${esc(s ? s.st : '?')}</small></button><button type="button" class="pdt-x" data-pdsolta="${escA(p.id)}" data-t="${escA(t.id)}" title="desligar esta tarefa" aria-label="desligar esta tarefa">×</button></span>`; }).join('');
  const ligar = PD.ligando === p.id ? (() => { const R = (typeof cmdRefs === 'function' ? cmdRefs() : []).filter(r => !(p.tarefas || []).some(t => t.id === r.id));
      return R.length ? `<select class="in pdsel" data-pdescolhe="${escA(p.id)}" aria-label="tarefa pra ligar"><option value="">escolha a tarefa…</option>${R.slice(0, 80).map(r => `<option value="${escA(r.id)}">${esc((r.code || r.ref) + ' · ' + String(r.title).slice(0, 60))}</option>`).join('')}</select>` : '<span class="cmdhint">nenhuma tarefa aberta pra ligar</span>'; })()
    : `<button type="button" class="pdlink" data-pdliga="${escA(p.id)}">+ ligar tarefa</button>`;
  return `<li class="pdi${p.feita ? ' feita' : ''}${e.pronta && !p.feita ? ' pronta' : ''}">
    <label class="pdck"><input type="checkbox" data-pdfeita="${escA(p.id)}"${p.feita ? ' checked' : ''} aria-label="${p.feita ? 'reabrir' : 'concluir'} esta pendência"></label>
    <div class="pdi-b">
      <div class="pdi-t">${!p.feita && n ? `<span class="pdn">${n}</span>` : ''}<span>${esc(p.texto)}</span></div>
      ${e.pronta && !p.feita ? `<div class="pdok">${e.total === 1 ? 'A tarefa ligada terminou' : 'As ' + e.total + ' tarefas ligadas terminaram'}${e.semEntrega ? ' (' + e.semEntrega + ' sem entregar)' : ''}. <button type="button" class="pdlink" data-pdconclui="${escA(p.id)}">concluir</button></div>` : ''}
      ${p.detalhe ? `<details class="pddet"><summary>detalhes</summary><div class="pddet-t">${esc(p.detalhe)}</div></details>` : ''}
      ${p.feita ? '' : `<div class="pdts">${chips}${ligar}</div>`}
      ${!p.feita && e.total && !e.pronta ? `<div class="pdprog" title="${e.fim} de ${e.total} tarefas terminaram"><i style="width:${Math.round(e.fim / e.total * 100)}%"></i></div>` : ''}
    </div>
    <button type="button" class="pdx" data-pdapaga="${escA(p.id)}" title="apagar esta pendência" aria-label="apagar esta pendência">×</button>
  </li>`;
}
function pdPainelHtml() {
  if (!PD.itens) { pdCarrega(); return '<div class="pdpn"><p class="cmdhint">carregando as pendências…</p></div>'; }
  const A = pdLista().filter(p => !p.feita), F = pdLista().filter(p => p.feita);
  return `<div class="pdpn">
    <div class="pdh"><span class="cmdeye">Só suas</span><h2>Minhas pendências${A.length ? ` <small>${A.length}</small>` : ''}</h2></div>
    <form class="pdadd" data-pdform="1"><input class="in" id="pdNova" placeholder="anotar o que tenho pra fazer…" autocomplete="off" aria-label="nova pendência"><button class="btn sm" type="submit">anotar</button></form>
    ${A.length ? `<ul class="pdl">${A.map((p, i) => pdItemHtml(p, i + 1)).join('')}</ul>` : `<p class="pdvazio">Nada anotado. Escreva aqui, ou diga no chat: <em>“me lembra de revisar o contrato”</em> ou <em>“fica de pendência fechar o filtro, ligada à FND-1260”</em>. Quando as tarefas ligadas terminarem eu aviso.</p>`}
    ${F.length ? `<button type="button" class="pdfeitas" data-pdver="1" aria-expanded="${PD.verFeitas}">${PD.verFeitas ? '▾' : '▸'} Concluídas (${F.length})</button>${PD.verFeitas ? `<ul class="pdl">${F.slice(0, 30).map(p => pdItemHtml(p, 0)).join('')}</ul>` : ''}` : ''}
  </div>`;
}
/** Cliques e mudanças do painel. true = tratei. */
async function pdClick(e) {
  const b = e.target.closest('[data-pdliga],[data-pdsolta],[data-pdapaga],[data-pdconclui],[data-pdver]'); if (!b) return false;
  const d = b.dataset, L = pdLista();
  if (d.pdver) { PD.verFeitas = !PD.verFeitas; cmdPaint(); return true; }
  if (d.pdliga) { PD.ligando = d.pdliga; cmdPaint(); return true; }
  const id = d.pdsolta || d.pdapaga || d.pdconclui, p = L.find(x => x.id === id); if (!p) return true;
  if (d.pdsolta) { p.tarefas = p.tarefas.filter(t => t.id !== d.t); p.avisada = false; pdGrava(); cmdPaint(); return true; }
  if (d.pdconclui) { pdConclui(p, true); cmdPaint(); return true; }
  if (d.pdapaga) { if (!(await askYes('Apagar a pendência “' + p.texto.slice(0, 80) + '”?'))) return true; PD.itens = L.filter(x => x.id !== id); pdGrava(); cmdPaint(); return true; }
  return true;
}
function pdChange(e) {
  const t = e.target, d = t.dataset || {};
  if (d.pdfeita) { const p = pdLista().find(x => x.id === d.pdfeita); if (p) { pdConclui(p, t.checked); cmdPaint(); } return true; }
  if (d.pdescolhe) {
    const p = pdLista().find(x => x.id === d.pdescolhe), r = (typeof cmdRefs === 'function' ? cmdRefs() : []).find(x => x.id === t.value);
    if (p && r && !p.tarefas.some(x => x.id === r.id)) { p.tarefas.push({ id: r.id, code: r.code || '', title: r.title || '', repo: r.repo || cmdRepo() }); p.avisada = false; pdGrava(); }
    PD.ligando = ''; cmdPaint(); return true;
  }
  return false;
}
function pdSubmit() { const i = $id('pdNova'), v = i ? i.value.trim() : ''; if (!v) return; i.value = ''; pdAdiciona(v, [], ''); cmdPaint(); setTimeout(() => { const n = $id('pdNova'); if (n) n.focus(); }, 0); }
if (typeof tickLoop === 'function') tickLoop('pdTick', async () => { await pdCarrega(); pdVigia(); }, 30000, 9000, { local: true });
