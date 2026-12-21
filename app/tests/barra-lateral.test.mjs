// Mesa da barra lateral (03/10, _bmad-output/party-lateral/decisao.md):
// L3 uma contagem/uma regra (railCounts sobre a flowBucket da Central) · L4 "esperando você" primeiro ·
// L1 projetos vazios numa linha · L2 rodapé em português sem "− N/4 +" · L6 erro do medidor sem corte ·
// L7b Projetos · Issues · Chat à vista (Skills/Agentes/Daily no "Mais") · L13 ↑/↓ na lista · L14 tooltip.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const cut = (src, from, to) => { const a = src.indexOf(from); const b = src.indexOf(to, a + from.length); assert.ok(a >= 0 && b > a, 'trecho não encontrado: ' + from); return src.slice(a, b); };
const gr = read('js/25-grafo.js'), qf = read('js/22-quadro-fluxo.js'), html = read('index.html');
const sw = read('js/33-switcher-projetos.js'), css = read('css/40-sidebar-quadro.css'), pm = read('js/28-medidor-plano.js');

const L = new Function(cut(gr, '// @rail-mesa-inicio', '// @rail-mesa-fim') +
  '\nreturn { railRank, railCounts, railSum, railFootText, railProjTip, railSplitProjects, railEmptyText, railRowTip, railNavIdx, RAIL_VOCE, railGrupo, railGrupoN, railGrupoHtml, railFeitas, railQuando, RAIL_GRUPOS };')();
// a flowBucket DE VERDADE (a regra única da Central), com pergunta aberta só na t-ask
const PEND = new Set(['t-ask']);
// F4: a regra "aguardando você" mora em 00-util (taskAguardaVoce/taskEncerrada — D14); a flowBucket usa as duas
const HELP = cut(read('js/00-util.js'), '// @helpers-comuns-inicio', '// @helpers-comuns-fim');
const flowBucket = new Function('pendingOf', 'taskTs', 'taskDoneTs', HELP + cut(qf, 'function flowBucket(t){', '\n// status EFETIVO') + '\nreturn flowBucket;')(
  (id) => (PEND.has(id) ? [{ id: 'q' }] : []), () => Date.now(), () => Date.now());

const TASKS = [
  { id: 't-run', status: 'running' },
  { id: 't-think', status: 'thinking' },
  { id: 't-ask', status: 'running' },          // pergunta aberta: espera você (e não conta como rodando)
  { id: 't-plan', status: 'plan-review' },
  { id: 't-rev', status: 'review' },
  { id: 't-pr', status: 'review', prUrl: 'https://github.com/x/y/pull/1' },
  { id: 't-q', status: 'queued' },
  { id: 't-draft', status: 'draft' },
  { id: 't-err', status: 'error' },
];

test('L3: uma contagem, uma regra — railCounts classifica pela flowBucket da Central', () => {
  const c = L.railCounts(TASKS, flowBucket);
  // F4 (D14): aguardando você = pergunta + plano + erro (a MESMA da Central); pronta pra revisar À PARTE; PR aberto e fila não
  assert.deepEqual(c, { vivas: 9, rodando: 2, voce: 3, revisar: 1 }, 'aguardando você = pergunta + plano + erro; pra revisar separado');
  assert.deepEqual(L.railCounts([{ id: 'x', status: 'merged' }, { id: 'y', status: 'done' }, { id: 'z', status: 'cancelled' }], flowBucket), { vivas: 0, rodando: 0, voce: 0, revisar: 0 }, 'encerradas (e canceladas) não contam');
  assert.deepEqual(L.railCounts(null, flowBucket), { vivas: 0, rodando: 0, voce: 0, revisar: 0 });
  assert.deepEqual(L.railSum([c, { vivas: 1, rodando: 1, voce: 0 }]), { vivas: 10, rodando: 3, voce: 3, revisar: 1 });
  // a fiação: projeto atual, outros projetos e rodapé saem da MESMA função (nada de mine.length/liveN soltos)
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.match(r, /const cMine=railCounts\(mine, flowBucket\);/);
  assert.match(r, /railCounts\(p\.tasks, flowBucket\)/);
  assert.match(r, /const cAll=railSum\(\[cMine, \.\.\.vivos\.map\(p=>cOf\.get\(p\)\)\]\);/);
  assert.ok(!/liveN/.test(r), 'a contagem paralela antiga (liveN) saiu');
});

test('L4: "esperando você" primeiro — pergunta › plano › erro › pra revisar › PR › rodando › fila › rascunho', () => {
  const sts = ['draft', 'running', 'pr-open', 'queued', 'review', 'error', 'plan-review', 'asking'];
  assert.deepEqual(sts.slice().sort((a, b) => L.railRank(a) - L.railRank(b)), ['asking', 'plan-review', 'error', 'review', 'pr-open', 'running', 'queued', 'draft']);
  assert.ok(L.railRank('review') < L.railRank('running'), 'antes "pra revisar" ficava abaixo de "rodando"');
  assert.equal(L.railRank('status-novo'), L.railRank('queued'), 'desconhecido cai no meio, não no topo');
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.match(r, /sort\(\(a,b\)=>railRank\(a\.st\)-railRank\(b\.st\) \|\| taskTs\(b\.t\)-taskTs\(a\.t\)\)/);
  assert.match(r, /sort\(\(x,y\)=>railRank\(x\.status\)-railRank\(y\.status\)\)/, 'outros projetos: mesma ordem');
  assert.match(r, /const wait=RAIL_VOCE\.has\(flowBucket\(t\)\);/);
  assert.match(css, /\.prow2\.wait \.tt\{font-weight:600;color:var\(--text\)\}/, 'peso de texto, sem cor nova');
  // não reordena com o mouse ou o foco na lista: adia até sair (sem timer, sem polling)
  assert.match(r, /el\.__order!==order && \(\(el\.matches&&el\.matches\(':hover'\)\) \|\| el\.contains\(document\.activeElement\)\)/);
  assert.match(r, /if\(busy\)\{ el\.__defer=true; return; \}/);
  assert.match(r, /addEventListener\('mouseleave', flush\)/);
  assert.ok(!/setInterval|setTimeout/.test(r), 'nada de timer na lateral');
});

test('veto da Bia: o status é palavra também nas linhas dos OUTROS projetos', () => {
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  const row = cut(r, 'const rowHtml=', '\n\n');
  assert.match(row, /<span class="tg" style="color:\$\{tc\}">\$\{esc\(tg\)\}<\/span>/);
  assert.match(r, /pt\.slice\(0,3\)\.map\(t=>rowHtml\(t, t\.status, p\.name, p\.path\)\)/);
  assert.match(r, /\+\$\{pt\.length-3\} neste projeto/, 'o que não coube vira linha (nada vivo escondido)');
});

test('L1: projeto sem demanda viva vira UMA linha, acima do escopo por conta (PR #103)', () => {
  const ps = [{ name: 'a', tasks: [{ id: 1 }] }, { name: 'b', tasks: [] }, { name: 'c' }, { name: 'd', tasks: [{ id: 2 }] }];
  const { vivos, vazios } = L.railSplitProjects(ps);
  assert.deepEqual(vivos.map((p) => p.name), ['a', 'd']);
  assert.deepEqual(vazios.map((p) => p.name), ['b', 'c']);
  assert.equal(L.railEmptyText(1), '+1 projeto sem demanda');
  assert.equal(L.railEmptyText(3), '+3 projetos sem demanda');
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.ok(!/abrir projeto/.test(r), 'sem as linhas "abrir projeto"');
  const iEmpty = r.indexOf('railEmptyText(vazios.length)'), iScope = r.indexOf('html+=projScopeHtml()');
  assert.ok(iEmpty > 0 && iScope > iEmpty, 'a linha dos vazios vem antes (e separada) da linha do escopo por conta');
  assert.match(r, /if\(r\.dataset\.allproj\)\{ if\(window\.openTab\) window\.openTab\('projetos'\); return; \}/);
});

test('L2: rodapé em português, sem "− N/4 +" (o limite mora em Configurações)', () => {
  assert.equal(L.railFootText({ rodando: 0, voce: 0 }, 4), 'nada rodando agora');
  // F4 (D14, inventário 02): "aguardando você" (a palavra da Central) e "pronta pra revisar" À PARTE
  assert.equal(L.railFootText({ rodando: 1, voce: 2 }, 4), '1 rodando · 2 aguardando você');
  assert.equal(L.railFootText({ rodando: 0, voce: 1 }, 4), '1 aguardando você');
  assert.equal(L.railFootText({ rodando: 0, voce: 1, revisar: 2 }, 4), '1 aguardando você · 2 prontas pra revisar');
  assert.equal(L.railFootText({ rodando: 4, voce: 0 }, 4), '4 rodando · limite de 4 atingido');
  assert.equal(L.railProjTip({ vivas: 1, rodando: 0, voce: 1 }), '1 demanda viva · 1 aguardando você');
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.ok(!/data-slot|sess(ão|ões) atua|sbtn/.test(r), 'sem controle de número nem "sessões"');
  assert.match(r, /Ajustes › Custo e limites/);
  assert.ok(!/\.sbtn\{/.test(css), 'CSS do −/+ removido');
});

test('L6: erro do medidor em duas linhas que quebram — "tentar de novo" sempre visível', () => {
  assert.match(pm, /<div class="pm-err"[^`]*<span class="pm-errtx">uso do plano não carregou<\/span><button class="pm-retry" data-pm="retry"/);
  assert.match(css, /\.planmeter \.pm-err\{display:flex;flex-wrap:wrap;/);
  assert.ok(!/\.pm-err[^{]*\{[^}]*white-space:nowrap/.test(css), 'nada de nowrap no erro');
});

test('Semana (14/10): lateral em 3 grupos — Trabalho (+ Abertas) e Padrões do time no miolo que rola; Conta fixa embaixo; Fábrica e Time saíram', () => {
  const mid = cut(html, '<div class="sbscroll" id="sbMid">', '<div class="sbfoot">');
  const ids = (h) => [...h.matchAll(/<button class="btn sbitem[^"]*" id="(\w+)"/g)].map((m) => m[1]);
  // Redesenho Leve (11/12): à vista fica só o essencial; o resto do time mora num grupo recolhível, depois das Abertas
  assert.deepEqual(ids(cut(mid, 'id="sbGrpTrab"', 'id="sbAbertasH"')), ['comandoBtn', 'meuBtn', 'aprovarBtn', 'artefatosBtn']);
  assert.deepEqual(ids(cut(mid, 'id="sbTimeTgl"', '</nav>')), ['semanaBtn', 'entregasBtn', 'issuesBtn', 'protoBtn', 'vigiaBtn']);
  assert.match(mid, /<button class="sbgrp sbgrpbtn" id="sbTimeTgl" aria-expanded="false" aria-controls="sbTime">Time[\s\S]*?<nav class="sbnav2" id="sbTime" aria-label="Time" hidden>/, 'Time recolhível, fechado de início');
  assert.ok(mid.indexOf('id="rail"') < mid.indexOf('id="sbTimeTgl"') && mid.indexOf('id="sbTimeTgl"') < mid.indexOf('id="sbPadTgl"'), 'ordem: Abertas, Time, Padrões');
  const casca = read('js/76-casca-semana.js');
  assert.match(casca, /sbGrupo\('sbTimeTgl','sbTime','sb:time'\); sbGrupo\('sbPadTgl','sbPad','sb:padroes'\);/);
  assert.match(casca, /if\(nav\.hidden && nav\.querySelector\('\.sbitem\.on'\)\) set\(true\)/, 'a tela aberta de um grupo fechado abre o grupo');
  assert.match(mid, /<div class="sbsubgrp" id="sbAbertasH">Abertas<\/div>\s*<div id="rail"/, 'Abertas = a lista de demandas, entre os grupos');
  assert.deepEqual(ids(cut(mid, 'id="sbPadTgl"', '</nav>')), ['projetosBtn', 'agentesBtn', 'skillsNavBtn', 'memoriaBtn']);
  assert.match(mid, /<button class="sbgrp sbgrpbtn" id="sbPadTgl" aria-expanded="true" aria-controls="sbPad">Padrões do time/, 'Padrões do time recolhível');
  const foot = cut(html, '<div class="sbfoot">', '<div class="sbcompat"');
  assert.deepEqual(ids(foot), ['pessoasBtn', 'ajustesBtn', 'mapaBtn']);
  assert.match(foot, /<div class="planmeter" id="planMeter"[^>]*><\/div>\s*<div class="sbme">\s*<button class="sbmebtn" id="meBtn" aria-haspopup="menu" aria-expanded="false"/);
  // topo: seletor do projeto + Nova demanda ⌘N
  assert.match(cut(html, '<div class="sbnew">', '<div class="sbscroll"'), /id="sbProjSw"[\s\S]*id="newTaskBtn"[\s\S]*⌘N/);
  // só o miolo rola: o rodapé é flex:none fora do .sbscroll
  const sc = read('css/99-casca-semana.css');
  assert.match(sc, /#sidebar \.sbscroll\{flex:1 1 auto;min-height:0;overflow:auto/);
  assert.match(sc, /\.sbfoot\{flex:none;/);
  // Fábrica e Time saíram da lateral (os ids continuam, escondidos, porque outros arquivos ligam handlers neles)
  const compat = cut(html, '<div class="sbcompat" id="sbCompat" hidden aria-hidden="true">', '</aside>');
  for (const id of ['fabricaBtn', 'timeBtn', 'pcBtn', 'cloudBtn', 'moreBtn', 'skillsBtn', 'agentsBtn', 'dailyBtn', 'prefsBtn', 'memBtn', 'cfgBtn', 'envBtn', 'pubRelBtn']) assert.match(compat, new RegExp('id="' + id + '"'), id);
  assert.equal((html.match(/id="skillsBtn"/g) || []).length, 1);
  assert.match(read('js/26-sidebar-projetos.js'), /typeof fabOpen==='function' \? fabOpen\(\) : toast\('Fábrica chegando'\)/);
  assert.match(read('css/99-paginas.css'), /\.sbcompat,\.sbcompat\[hidden\]\{display:none!important\}/);
});

test('L13/L14: ↑/↓/Home/End andam na lista; tooltip com título · estado · branch · projeto (sem hora relativa)', () => {
  assert.equal(L.railNavIdx(-1, 5, 'ArrowDown'), 0);
  assert.equal(L.railNavIdx(2, 5, 'ArrowDown'), 3);
  assert.equal(L.railNavIdx(4, 5, 'ArrowDown'), 4, 'não dá a volta');
  assert.equal(L.railNavIdx(0, 5, 'ArrowUp'), 0);
  assert.equal(L.railNavIdx(3, 5, 'Home'), 0);
  assert.equal(L.railNavIdx(1, 5, 'End'), 4);
  assert.equal(L.railNavIdx(1, 5, 'Enter'), -1);
  assert.equal(L.railNavIdx(0, 0, 'ArrowDown'), -1);
  assert.equal(L.railRowTip({ title: 'Ajustar cores', branch: 'feat/cores' }, 'pronta pra revisar', 'studio'), 'Ajustar cores · pronta pra revisar · feat/cores · studio');
  assert.equal(L.railRowTip({ title: 'X' }, 'rodando', ''), 'X · rodando');
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.match(r, /title="\$\{escA\(railRowTip\(t, tl, proj\)\)\}"/);
  assert.match(r, /railNavIdx\(it\.indexOf\(document\.activeElement\), it\.length, e\.key\)/);
  assert.match(r, /if\(!el\.__wired\)\{ el\.__wired=true;/, 'ouvintes da lista ligados uma vez só');
  assert.ok(!/ago|há \$\{|pmAgo|Date\.now\(\)/.test(r), 'sem tempo relativo no HTML da lateral');
});

// ---------- revisão da interface (11/12): grupos com nome e as últimas concluídas ----------
test('grupos da lista: a mesma ordem de antes, agora com nome — dá pra ver o que está rodando', () => {
  const g = (st) => L.railGrupo(st);
  assert.deepEqual(['asking', 'plan-review', 'needs-you', 'error', 'conflict'].map(g), Array(5).fill('voce'));
  assert.deepEqual(['review', 'delivered', 'pr-open'].map(g), Array(3).fill('revisar'));
  assert.deepEqual(['running', 'thinking'].map(g), ['rodando', 'rodando']);
  assert.deepEqual(['queued', 'paused', 'waiting', 'draft', 'status-novo'].map(g), Array(5).fill('fila'));
  // os grupos seguem a ordem do RAIL_RANK: a lista ordenada nunca volta a um grupo que já passou
  const sts = ['draft', 'running', 'pr-open', 'queued', 'review', 'error', 'plan-review', 'asking', 'thinking'].sort((a, b) => L.railRank(a) - L.railRank(b));
  const seq = sts.map(g).filter((x, i, arr) => x !== arr[i - 1]);
  assert.deepEqual(seq, ['voce', 'revisar', 'rodando', 'fila']);
  assert.deepEqual(L.RAIL_GRUPOS.map((x) => x[0]), seq);
  assert.deepEqual(L.railGrupoN(['running', 'thinking', 'asking', 'draft', 'review']), { voce: 1, revisar: 1, rodando: 2, fila: 1 });
  assert.deepEqual(L.railGrupoN(null), { voce: 0, revisar: 0, rodando: 0, fila: 0 });
  assert.match(L.railGrupoHtml('rodando', 2), /<div class="rgrp" data-g="rodando"><span>Rodando agora<\/span><span class="n">2<\/span><\/div>/);
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.match(r, /const gN=railGrupoN\(mine\.map\(t=>taskSt\(t\)\)\)/, 'a contagem do rótulo é de TODAS as demandas, não só das 12 linhas');
});

test('concluídas na lateral: integrada e concluída, a mais recente primeiro; cancelada e bloqueada ficam fora', () => {
  const ts = (t) => t.fim;
  const feitas = L.railFeitas([
    { id: 'a', status: 'merged', fim: 100 }, { id: 'b', status: 'done', fim: 300 }, { id: 'c', status: 'cancelled', fim: 900 },
    { id: 'd', status: 'running', fim: 950 }, { id: 'e', status: 'merged', fim: 200, flag: 'blocked' }, null, { id: 'f', status: 'merged', fim: 250 },
  ], ts);
  assert.deepEqual(feitas.map((x) => x.t.id), ['b', 'f', 'a']);
  assert.deepEqual(L.railFeitas(null, ts), []);
  const r = cut(gr, 'function renderRail(){', '\n}\n');
  assert.match(r, /feitas\.slice\(0,4\)/, 'só as 4 últimas; o resto fica a um clique');
  assert.match(r, /data-feitas="1"/);
  assert.match(r, /lsGet\('railFeitas'\)!=='0'/, 'aberta por padrão; recolher fica lembrado');
});

test('quando terminou: uma palavra que só muda de um dia pro outro', () => {
  const agora = new Date(2026, 11, 11, 15, 0).getTime(), h = 3600000, d = 24 * h;
  assert.equal(L.railQuando(agora - 2 * h, agora), 'hoje');
  assert.equal(L.railQuando(new Date(2026, 11, 10, 23, 50).getTime(), agora), 'ontem', 'dia do calendário, não 24 h');
  assert.equal(L.railQuando(agora - 3 * d, agora), 'há 3 dias');
  assert.equal(L.railQuando(agora - 9 * d, agora), 'semana passada');
  assert.equal(L.railQuando(agora - 30 * d, agora), 'há 4 sem');
  assert.equal(L.railQuando(0, agora), '');
});

test('a lateral tem uma rolagem só: a lista de demandas não prende a roda do mouse', () => {
  const sc = read('../src/css/99-casca-semana.css');
  const regras = [...sc.matchAll(/#sidebar #rail\{([^}]*)\}/g)].map(m => m[1]);
  assert.ok(regras.length >= 1, 'a regra da lista existe');
  for (const r of regras) {
    assert.doesNotMatch(r, /overflow(-y)?:(auto|scroll)/, 'a lista não é uma área de rolagem própria');
    assert.doesNotMatch(r, /overscroll-behavior/, 'nada de prender a rolagem dentro da lista');
    assert.doesNotMatch(r, /max-height:(?!none)/, 'sem teto de altura: quem rola é o miolo');
  }
  // quem rola é o miolo inteiro, e a lista está dentro dele
  assert.match(sc, /#sidebar \.sbscroll\{flex:1 1 auto;min-height:0;overflow:auto/);
  const html = read('../src/index.html');
  const mid = html.slice(html.indexOf('<div class="sbscroll" id="sbMid">'), html.indexOf('<div class="sbfoot">'));
  assert.match(mid, /<div id="rail"/);
});
