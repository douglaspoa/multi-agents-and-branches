// 77-meu-projetos: Meu trabalho por projeto, progresso com previsão honesta e a corrida dos sub-agentes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const JS = read('js/77-meu-projetos.js'), SEM = read('js/76-casca-semana.js'), TL = read('js/60-terminal-layout.js'), HTML = read('index.html'), CSS = read('css/99-meu-projetos.css'), UTIL = read('js/00-util.js');
const P = new Function(JS.slice(JS.indexOf('// @mp-puro-inicio'), JS.indexOf('// @mp-puro-fim'))
  + '\nreturn { MP_MARCOS, MP_VOCE_ST, MP_REV_ST, mpSecao, mpSt, mpRitmo, mpProgresso, mpProgressoTx, mpRestaTx, mpProgressoDeOnde, mpMarco, mpMediana, mpDur, mpMinTx, mpFaltaTx, mpAgEstado, mpLevas, mpLeva, mpLevaTx, mpAgPct, mpDiasAtras, mpSeq, mpGrupos, mpPlacar, mpBate, mpColunas, mpPeso };')();
const MIN = 60000, DIA = 86400000;
const AGORA = new Date(2026, 11, 15, 15, 0, 0).getTime(); // terça, 15h (hora local)
const T = (o) => Object.assign({ repo: '/p/loja', proj: 'loja', id: 'x', title: 'Tarefa', status: 'queued', flag: null, asks: 0, busy: false, term: false, mins: 0, estMin: 0, estLo: 0, estHi: 0, projMed: 0, projLo: 0, projHi: 0, projN: 0, fase: 0, lastTs: 0, createdAt: 1, finishedAt: 0, prUrl: null, agentes: [] }, o);

test('seção: o que pede a pessoa vem antes de tudo; encerrada sem entregar some; rascunho não é trabalho', () => {
  assert.equal(P.mpSecao(T({ status: 'running', asks: 1 })), 'voce', 'pergunta aberta vence o rodando');
  for (const st of ['needs-you', 'plan-review', 'error', 'conflict', 'blocked']) assert.equal(P.mpSecao(T({ status: st })), 'voce', st);
  assert.equal(P.mpSecao(T({ status: 'queued', flag: 'blocked' })), 'voce');
  assert.equal(P.mpSecao(T({ status: 'review' })), 'revisar');
  assert.equal(P.mpSecao(T({ status: 'running', prUrl: 'https://exemplo.invalid/pull/3' })), 'revisar', 'PR aberto espera a pessoa integrar');
  assert.equal(P.mpSecao(T({ status: 'running' })), 'rodando');
  assert.equal(P.mpSecao(T({ status: 'queued', busy: true })), 'rodando', 'processo vivo é rodando, mesmo com o status atrasado');
  assert.equal(P.mpSecao(T({ status: 'queued' })), 'fila');
  assert.equal(P.mpSecao(T({ status: 'merged' })), 'feita');
  assert.equal(P.mpSecao(T({ status: 'cancelled' })), '');
  assert.equal(P.mpSecao(T({ status: 'running', flag: 'closed' })), '', 'encerrada sem entregar não é entrega');
  assert.equal(P.mpSecao(T({ status: 'draft' })), '');
});

test('etiqueta: usa as chaves da fonte única de status (STATUS_META) — nada de mapa próprio', () => {
  assert.equal(P.mpSt(T({ status: 'running', asks: 2 })), 'asking');
  assert.equal(P.mpSt(T({ status: 'review', prUrl: 'u' })), 'pr-open');
  assert.equal(P.mpSt(T({ status: 'running', flag: 'closed' })), 'closed');
  assert.equal(P.mpSt(T({ status: 'merged', prUrl: 'u' })), 'merged');
  for (const k of ['asking', 'pr-open', 'closed', ...P.MP_VOCE_ST, ...P.MP_REV_ST]) assert.match(UTIL, new RegExp("['\\s]" + k + "'?\\s*:\\s*\\{ pt:"), k + ' existe no STATUS_META');
  assert.match(JS, /function mpStChip\(t\)\{ const st=mpSt\(t\); return typeof stBadge==='function'\?stBadge\(st\)/);
});

test('progresso: com previsão da tarefa dá porcentagem; só com o costume do projeto dá FAIXA, sem porcentagem', () => {
  const p = P.mpProgresso(T({ mins: 22, estMin: 40, estLo: 28, estHi: 60 }));
  assert.deepEqual([p.base, p.feito, p.esperado, p.falta, p.passou, Math.round(p.pct * 100)], ['previsao', 22, 40, 18, 0, 55]);
  assert.equal(P.mpProgressoTx(p), '22 de ~40 min · falta ~18 min');
  assert.match(P.mpProgressoDeOnde(p), /previsão feita ao criar a tarefa — é estimativa/);
  const h = P.mpProgresso(T({ mins: 14, projMed: 30, projLo: 20, projHi: 60, projN: 5 }));
  assert.deepEqual([h.base, h.pct, h.falta, h.lo, h.hi, h.n, h.passou], ['historico', null, null, 20, 60, 5, 0], 'costume do projeto não vira "falta X" nem porcentagem cheia');
  assert.equal(Math.round(h.aprox * 100), 47, 'mas dá um número aproximado pra barra: gasto contra a mediana');
  assert.ok(P.mpProgresso(T({ mins: 300, projMed: 30, projLo: 20, projHi: 60, projN: 5 })).aprox <= 0.95, 'nunca chega a 100% sozinho');
  assert.match(JS, /~\$\{Math\.round\(p\.aprox\*100\)\}%/, 'o número aproximado sai sempre com til');
  assert.equal(P.mpProgressoTx(h), '14 min de trabalho · aqui costuma levar de 20 min a 1h00');
  assert.match(P.mpProgressoDeOnde(h), /faixa das 5 últimas entregas deste projeto — não é promessa/);
  assert.ok(h.pos > 0 && h.pos < h.pLo && h.pLo < h.pHi && h.pHi <= 1, 'a barra anda até a faixa marcada');
  assert.equal(P.mpProgressoTx(P.mpProgresso(T({ mins: 90, projMed: 30, projLo: 20, projHi: 60, projN: 5 }))), '1h30 de trabalho · já passou do costume daqui (de 20 min a 1h00)');
  assert.equal(P.mpProgressoTx(P.mpProgresso(T({ mins: 5, projMed: 20, projN: 3 }))), '5 min de trabalho · aqui costuma levar ~20 min', 'sem quartis (dado antigo): a mediana, como aproximação');
  const s = P.mpProgresso(T({ mins: 9, projMed: 20, projN: 2 }));
  assert.deepEqual([s.base, s.pct, s.falta], ['', null, null], '2 entregas não são histórico');
  assert.equal(P.mpProgressoTx(s), '9 min de trabalho · sem previsão ainda');
  assert.equal(P.mpProgressoTx(P.mpProgresso(T({}))), 'sem previsão ainda');
});

test('progresso: passou da previsão nunca vira 100% nem número negativo — diz quanto passou', () => {
  const dentro = P.mpProgresso(T({ mins: 50, estMin: 40, estHi: 60 }));
  assert.ok(dentro.pct <= 0.97 && dentro.falta === 0 && dentro.passou === 10);
  assert.equal(P.mpProgressoTx(dentro), '50 de ~40 min · passou 10 min, ainda dentro da faixa prevista');
  assert.equal(P.mpProgressoTx(P.mpProgresso(T({ mins: 75, estMin: 40, estHi: 60 }))), '75 de ~40 min · passou 35 min da previsão');
  assert.equal(P.mpFaltaTx(0.4), 'falta menos de 1 min');
  assert.equal(P.mpProgressoTx(P.mpProgresso(T({ mins: 15, projMed: 21, projLo: 14, projHi: 38, projN: 3 }))), '15 min de trabalho · aqui costuma levar de 14 a 38 min');
  assert.equal(P.mpMinTx(125), '2h05');
});

test('marcos: seguem o que a tarefa já fez de verdade (atividade → edição → comando depois de editar → entrega)', () => {
  assert.deepEqual(P.MP_MARCOS, ['Entendendo', 'Construindo', 'Conferindo', 'Entregue']);
  assert.equal(P.mpMarco(T({ status: 'queued', fase: 0 })), -1);
  assert.equal(P.mpMarco(T({ status: 'running', fase: 1 })), 0);
  assert.equal(P.mpMarco(T({ status: 'running', fase: 2 })), 1);
  assert.equal(P.mpMarco(T({ status: 'running', fase: 3 })), 2);
  assert.equal(P.mpMarco(T({ status: 'review', fase: 1 })), 3, 'entregou pra revisão: o marco é Entregue, esperando integrar');
  assert.equal(P.mpMarco(T({ status: 'merged' })), 4);
  assert.equal(P.mpRitmo(T({ busy: true })), 'trabalhando');
  assert.equal(P.mpRitmo(T({ term: true })), 'livre');
  assert.equal(P.mpRitmo(T({})), 'parada');
});

const AG = (id, haMin, durouMin, o) => Object.assign({ id, desc: 'agente ' + id, tipo: 'general-purpose', start: AGORA - haMin * MIN, last: durouMin ? AGORA - (haMin - durouMin) * MIN : AGORA - 5000, end: durouMin ? AGORA - (haMin - durouMin) * MIN : 0, steps: 5, doing: 'rodando npm test', said: durouMin ? 'pronto' : '', done: !!durouMin }, o);

test('corrida: a leva de agora, a posição de chegada e a previsão pela mediana dos que já terminaram', () => {
  const ags = [AG('a', 14, 3), AG('b', 13.5, 6), AG('c', 13, 8), AG('d', 7, 0), AG('e', 4, 0)];
  const l = P.mpLeva(ags, AGORA, true);
  assert.deepEqual([l.total, l.feitos, l.rodando, l.quietos, l.antes], [5, 3, 2, 0, 0]);
  assert.deepEqual(l.ags.map((a) => a.id + ':' + a.est + (a.pos ? ':' + a.pos : '')), ['a:feito:1', 'b:feito:2', 'c:feito:3', 'd:rodando', 'e:rodando'], 'chegada pela hora do fim; depois quem roda');
  assert.equal(l.med, 6 * MIN, 'mediana de 3, 6 e 8 min');
  assert.equal(l.falta, 2 * MIN, 'o último a chegar é o que começou há 4 min: 6 − 4');
  assert.equal(P.mpLevaTx(l), '3 de 5 terminaram · falta ~2 min');
  assert.equal(Math.round(P.mpAgPct(l.ags[4], l.med) * 100), 67);
  assert.equal(P.mpAgPct(l.ags[0], l.med), 1);
  // todos passaram do tempo dos outros: não promete minuto nenhum
  const atras = P.mpLeva([AG('a', 30, 3), AG('b', 30, 5), AG('d', 20, 0)], AGORA, true);
  assert.deepEqual([atras.falta, atras.passou], [0, true]);
  assert.match(P.mpLevaTx(atras), /já passaram do tempo dos outros/);
});

test('corrida: sem dois terminados não há previsão; sem sinal vira "quieto"; leva fechada conta o tempo total', () => {
  const um = P.mpLeva([AG('a', 5, 2), AG('b', 4, 0)], AGORA, true);
  assert.deepEqual([um.med, um.falta], [0, null]);
  assert.equal(P.mpLevaTx(um), '1 de 2 terminou · previsão quando 2 terminarem');
  assert.equal(P.mpAgPct(um.ags[1], um.med), null);
  // sessão livre e agente sem sinal há 20 min: não está "rodando"
  const parado = AG('z', 40, 0, { last: AGORA - 20 * MIN });
  assert.equal(P.mpAgEstado(parado, AGORA, false), 'quieto');
  assert.equal(P.mpAgEstado(parado, AGORA, true), 'quieto', 'nem com a sessão ocupada: 20 min sem um passo');
  assert.equal(P.mpAgEstado(AG('y', 9, 0, { last: AGORA - 8 * MIN }), AGORA, true), 'rodando', 'comando demorado com a sessão ocupada ainda é rodando');
  assert.equal(P.mpAgEstado(AG('y', 9, 0, { last: AGORA - 8 * MIN }), AGORA, false), 'quieto');
  const q = P.mpLeva([AG('a', 40, 3), parado], AGORA, false);
  assert.equal(P.mpLevaTx(q), '1 de 2 terminaram · 1 sem sinal');
  const fim = P.mpLeva([AG('a', 20, 3), AG('b', 19, 8)], AGORA, false);
  assert.equal(P.mpLevaTx(fim), 'os 2 agentes terminaram em 9 min');
  assert.equal(P.mpLeva([], AGORA, true), null);
});

test('corrida: levas antigas não entram na de agora (mas a mediana usa a sessão inteira)', () => {
  const ags = [AG('v1', 120, 4), AG('v2', 119, 6), AG('n1', 3, 0), AG('n2', 2, 0)];
  assert.deepEqual(P.mpLevas(ags, AGORA, true).map((x) => x.map((a) => a.id).join('+')), ['v1+v2', 'n1+n2']);
  const l = P.mpLeva(ags, AGORA, true);
  assert.deepEqual([l.total, l.feitos, l.rodando, l.antes, l.med], [2, 0, 2, 2, 5 * MIN]);
  assert.equal(P.mpLevaTx(l), '0 de 2 terminaram · falta ~3 min');
  assert.equal(P.mpDur(42000), '42 s');
  assert.equal(P.mpDur(185000), '3 min 05 s');
  assert.equal(P.mpDur(75 * MIN), '1h15');
});

test('projetos: um grupo por projeto, quem pede você primeiro, e as entregas dos últimos 7 dias por dia', () => {
  const tasks = [
    T({ repo: '/p/web', proj: 'web', id: 'w1', status: 'running', busy: true, lastTs: AGORA - MIN }),
    T({ repo: '/p/api', proj: 'api', id: 'a1', status: 'needs-you', lastTs: AGORA - 30 * MIN }),
    T({ repo: '/p/api', proj: 'api', id: 'a2', status: 'running', term: true, lastTs: AGORA - 5 * MIN }),
    T({ repo: '/p/api', proj: 'api', id: 'a3', status: 'running', busy: true, lastTs: AGORA - 50 * MIN }),
    T({ repo: '/p/api', proj: 'api', id: 'a4', status: 'merged', finishedAt: AGORA - 2 * 3600000 }),
    T({ repo: '/p/api', proj: 'api', id: 'a5', status: 'merged', finishedAt: AGORA - DIA }),
    T({ repo: '/p/api', proj: 'api', id: 'a6', status: 'merged', finishedAt: AGORA - 12 * DIA }),
    T({ repo: '/p/adm', proj: 'adm', id: 'd1', status: 'queued' }),
    T({ repo: '/p/velho', proj: 'velho', id: 'v1', status: 'merged', finishedAt: AGORA - 20 * DIA }),
  ];
  const G = P.mpGrupos(tasks, '/p/adm', AGORA);
  assert.deepEqual(G.map((g) => g.proj), ['api', 'web', 'adm', 'velho']);
  const api = G[0];
  assert.deepEqual(api.rodando.map((t) => t.id), ['a3', 'a2'], 'trabalhando antes do terminal livre');
  assert.deepEqual([api.voce.length, api.feitas.length, api.abertas], [1, 2, 3], 'entrega de 12 dias atrás não conta nos 7 dias');
  assert.deepEqual(api.dias, [0, 0, 0, 0, 0, 1, 1]);
  assert.equal(G[2].ativo, true);
  assert.deepEqual([G[3].parado, G[3].feitas.length], [true, 0]);
});

test('colunas: o card alto fica sozinho e os baixos se empilham ao lado; abrir a corrida não muda ninguém de coluna', () => {
  const g = (proj, o) => Object.assign({ proj, voce: [], rodando: [], revisar: [], fila: [], feitas: [] }, o);
  const alto = g('api', { voce: [T({})], rodando: [T({ busy: true, agentes: [AG('a', 5, 2), AG('b', 4, 0)] })], revisar: [T({})], fila: [T({}), T({})], feitas: [T({})] });
  const C = P.mpColunas([alto, g('adm', { voce: [T({})], fila: [T({})] }), g('web', { rodando: [T({ busy: true })] }), g('blog', { fila: [T({})] })]);
  assert.deepEqual(C.map((c) => c.map((x) => x.g.proj + ':' + x.i)), [['api:0'], ['adm:1', 'web:2', 'blog:3']]);
  assert.deepEqual(P.mpColunas([alto]).map((c) => c.length), [1, 0]);
  assert.ok(!/MP\.race/.test(String(P.mpPeso)), 'o peso não olha o que está aberto na tela');
});

test('placar: conta todos os projetos; a sequência não quebra antes do dia acabar', () => {
  const tasks = [
    T({ id: 'r1', status: 'running', busy: true, agentes: [AG('a', 5, 2), AG('b', 4, 0), AG('c', 3, 0)] }),
    T({ id: 'r2', status: 'running', term: true }),
    T({ id: 'v', status: 'error' }), T({ id: 'rv', status: 'review' }),
    T({ id: 'f1', status: 'merged', finishedAt: AGORA - 3600000 }), T({ id: 'f2', status: 'merged', finishedAt: AGORA - DIA }), T({ id: 'f3', status: 'done', finishedAt: AGORA - 2 * DIA }), T({ id: 'f4', status: 'merged', finishedAt: AGORA - 4 * DIA }),
  ];
  const p = P.mpPlacar(tasks, AGORA);
  assert.deepEqual([p.rodando, p.sub, p.voce, p.revisar, p.hoje, p.d7], [1, 2, 1, 1, 1, 4], 'terminal livre não conta como rodando');
  assert.deepEqual(p.seq, { n: 3, hoje: true });
  assert.deepEqual(P.mpSeq([AGORA - DIA, AGORA - 2 * DIA], AGORA), { n: 2, hoje: false }, 'hoje ainda sem entrega: vale até ontem');
  assert.deepEqual(P.mpSeq([AGORA - 2 * DIA], AGORA), { n: 0, hoje: false });
  assert.equal(P.mpDiasAtras(new Date(2026, 11, 14, 23, 59).getTime(), AGORA), 1, 'dia de calendário, não 24 horas');
  assert.ok(P.mpBate(T({ title: 'Migração do cadastro', proj: 'loja' }), 'migracao') && P.mpBate(T({ proj: 'loja-api' }), 'API') && !P.mpBate(T({}), 'frete'));
});

test('ligação: a tela nova é a padrão, a lista continua, e os atalhos de aprovar não agem numa tarefa fora da tela', () => {
  assert.ok(HTML.indexOf('js/76-casca-semana.js') < HTML.indexOf('js/77-meu-projetos.js'), 'carrega depois da casca');
  assert.match(HTML, /css\/99-meu-projetos\.css/);
  assert.match(SEM, /function meuHtml\(\)\{\n  if\(typeof mpAtivo==='function' && mpAtivo\(\)\) return mpHtml\(\);/);
  assert.match(SEM, /function meuSelId\(\)\{ if\(typeof mpAtivo==='function' && mpAtivo\(\)\) return '';/);
  assert.match(SEM, /if\(typeof mpWire==='function'\) mpWire\(pg\);/);
  assert.match(JS, /function mpVista\(\)\{ return lsGet\('meu:vista'\)==='lista'\?'lista':'projetos'; \}/);
  assert.match(TL, /tlProgSlot\(t\):''\}\$\{typeof agFaixaSlot==='function'\?agFaixaSlot\(t\):''\}\$\{termSlotHtml\(t\)\}/, 'a faixa de agentes fica em cima do terminal');
  assert.match(TL, /agFaixaPaint\(t\); agFaixaBusca\(\);/);
});

test('desempenho: render nunca dispara leitura em laço, e o relógio não repinta a tela', () => {
  assert.match(JS, /if\(!MP\.at && !MP\.busy\) mpLoad\(true\);/, 'só a 1ª leitura sai do render');
  assert.match(JS, /function mpLaco\(\)\{\n  if\(typeof document==='undefined' \|\| document\.hidden\) return;/);
  assert.match(JS, /semAtiva\(\)==='meu' && mpAtivo\(\)\) mpLoad\(false\);/, 'só busca com a tela na frente');
  assert.match(JS, /if\(!el \|\| !el\.isConnected \|\| !el\.parentElement \|\| !el\.parentElement\.offsetParent\) return;/, 'a faixa só busca com o terminal visível — pelo pai, porque vazia ela mesma some');
  const html = JS.slice(JS.indexOf('function mpRaceHtml'), JS.indexOf('function mpAbrir'));
  assert.ok(!/mpDur\(agora-/.test(html), 'tempo decorrido não entra no HTML (o mpTick escreve no lugar)');
  assert.match(JS, /function mpTick\(\)\{\n  if\(typeof document==='undefined' \|\| document\.hidden\) return;/);
});

test('visual: só tokens, foco único e movimento desligável', () => {
  assert.ok(!/#[0-9a-fA-F]{3,8}\b/.test(CSS), 'sem cor fixa');
  for (const m of CSS.matchAll(/:focus-visible\{([^}]*)\}/g)) assert.match(m[1], /^outline:2px solid transparent;box-shadow:var\(--ring(-inset)?\)$/);
  assert.match(CSS, /@media \(prefers-reduced-motion:reduce\)\{[^}]*\.mplive/);
  assert.ok(!JS.includes('✦'), 'sem o glifo de estrela');
});

test('conversa: o que falta aparece mesmo com um agente só, como faixa quando a base é o costume', () => {
  const h=(mins)=>P.mpRestaTx(P.mpProgresso(T({ mins, projMed:46, projLo:22, projHi:72, projN:40 })));
  assert.equal(h(10), 'deve faltar de 12 min a 1h02');
  assert.equal(h(30), 'deve faltar até ~42 min');
  assert.equal(h(72), 'no limite do costume daqui');
  assert.match(h(90), /já passou do costume/);
  assert.equal(P.mpRestaTx(P.mpProgresso(T({ mins:10, estMin:40 }))), 'falta ~30 min');
  assert.equal(P.mpRestaTx(P.mpProgresso(T({}))), 'sem previsão ainda');
});
test('barra do terminal: "esperando você" some quando a IA voltou a trabalhar, e o pedido de permissão continua', () => {
  const f=TL.slice(TL.indexOf('function tlSysNote(t){'), TL.indexOf('\n}\n', TL.indexOf('function tlSysNote(t){'))+3);
  const nota=(evs, busy)=>new Function('termEvents','t', f+'return tlSysNote(t);')(()=>evs, { id:'a', busy });
  const N=(x)=>({ agent:'Sistema', type:'note', text:'⏸ esperando você no terminal: '+x }), idle=N('Claude is waiting for your input'), perm=N('Claude needs your permission');
  assert.equal(nota([idle], true), ''); assert.match(nota([idle], false), /esperando você/);
  assert.equal(nota([idle, { agent:'dev', type:'bash', text:'ls' }], false), '');
  assert.match(nota([perm], true), /permission/);
});
