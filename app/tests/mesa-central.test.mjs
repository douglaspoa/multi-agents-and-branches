// A MESA da Central (73-mesa-central, 11/12): objetivos, tarefas e especialistas ligados à mão — funções puras e os
// ganchos na Central. Dados fictícios. `node --test app/tests/mesa-central.test.mjs`
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const src = read('js/73-mesa-central.js');
const puro = src.slice(src.indexOf('// @mz-puro-inicio'), src.indexOf('// @mz-puro-fim'));
const M = new Function(puro + '\nreturn { MZ_PECAS, MZ_RECEITAS, MZ_TAM, mzVazia, mzLer, mzCasa, mzModel, mzPodeLigar, mzLayout, mzCaminho, mzResumo, mzResumoTx, mzNovoObjetivo, mzNovoPasso, mzAplicaReceita, mzTira, mzCorta, mzHtml };')();
const T = (id, title, col, o) => ({ id, title, plain: title, code: 'LW-' + id, col, live: '', ...o });

test('mesa: o que está guardado é lido com tolerância (lixo vira mesa vazia)', () => {
  assert.deepEqual(M.mzLer('isso não é json'), M.mzVazia());
  assert.deepEqual(M.mzLer(null), M.mzVazia());
  const m = M.mzLer(JSON.stringify({ n: 2, goals: [{ id: 'g:1', title: ' Pedidos fáceis ' }, { id: 'x', title: 'fora' }, { id: 'g:9', title: '' }],
    steps: [{ id: 's:2', peca: 'seguranca' }, { id: 's:3', peca: 'inventada' }], edges: [{ a: 'g:1', b: 's:2' }, { a: 'g:1', b: 'g:1' }, { a: 1, b: 2 }], pos: { 'g:1': { x: 10.4, y: -5 }, ruim: { x: 'a' } } }));
  assert.deepEqual(m.goals, [{ id: 'g:1', title: 'Pedidos fáceis' }]);
  assert.deepEqual(m.steps.map(s => s.id), ['s:2'], 'especialista desconhecido cai');
  assert.deepEqual(m.edges, [{ a: 'g:1', b: 's:2' }], 'ligação consigo mesmo e lixo caem');
  assert.deepEqual(m.pos, { 'g:1': { x: 10, y: 0 } });
  assert.equal(m.n, 2, 'o contador nunca volta atrás de um id que já existe');
});

test('mesa: objetivo, especialista e receita — a linha se monta na ordem', () => {
  const m = M.mzVazia();
  assert.equal(M.mzNovoObjetivo(m, '   '), '', 'objetivo sem nome não entra');
  const g = M.mzNovoObjetivo(m, 'Checkout sem atrito');
  const s = M.mzNovoPasso(m, 'seguranca', g, 'Checkout sem atrito');
  assert.deepEqual(m.edges, [{ a: g, b: s }]); assert.equal(m.steps[0].espera, 'Segurança — Checkout sem atrito');
  assert.equal(M.mzNovoPasso(m, 'nao-existe', g, 'x'), '');
  const ids = M.mzAplicaReceita(m, 'completa', g, 'Checkout sem atrito');
  assert.deepEqual(m.steps.slice(1).map(x => x.peca), ['design', 'construir', 'seguranca', 'testes', 'revisao']);
  assert.ok(m.edges.some(e => e.a === g && e.b === ids[0]) && m.edges.some(e => e.a === ids[0] && e.b === ids[1]) && m.edges.some(e => e.a === ids[3] && e.b === ids[4]), 'um passo depois do outro');
  assert.deepEqual(M.mzAplicaReceita(m, 'completa', '', ''), [], 'receita precisa de um objetivo');
  assert.equal(new Set(m.goals.concat(m.steps).map(x => x.id)).size, 7, 'ids únicos');
  // tirar um passo leva as ligações dele; tarefa de verdade não sai da mesa
  assert.equal(M.mzTira(m, ids[1]), true); assert.ok(!m.edges.some(e => e.a === ids[1] || e.b === ids[1]));
  assert.equal(M.mzTira(m, 't:abc'), false); assert.equal(M.mzTira(m, 'g:e:ep1'), false, 'épico de verdade não se tira aqui');
  assert.equal(M.mzCorta(m, s, g), true, 'desliga nos dois sentidos'); assert.equal(M.mzCorta(m, s, g), false);
});

test('mesa: as tarefas e os épicos de verdade entram sozinhos; ligação de épico não se corta', () => {
  const m = M.mzVazia(); const g = M.mzNovoObjetivo(m, 'Carrinho que converte');
  m.edges.push({ a: g, b: 't:1' }, { a: g, b: 't:sumiu' }, { a: 't:1', b: g });
  const model = M.mzModel(m, [T('1', 'Selo de frete grátis', 'andamento', { live: 'npm test' }), T('2', 'Prazo por CEP', 'fila', { epicId: 'ep1', epicName: 'Entrega' })]);
  assert.deepEqual(model.nodes.map(n => n.id), [g, 'g:e:ep1', 't:1', 't:2']);
  assert.deepEqual(model.edges, [{ a: 'g:e:ep1', b: 't:2', fixo: true }, { a: g, b: 't:1', fixo: false }], 'ligação pra tarefa que sumiu cai; a repetida ao contrário também');
  const r = M.mzResumo(model, g); assert.deepEqual(r, { total: 1, prontas: 0, rodando: 1, voce: 0, passos: 0 });
  assert.equal(M.mzResumoTx(r), '0 de 1 pronta · 1 rodando');
  assert.match(M.mzResumoTx({ total: 0 }), /arraste um especialista/);
  assert.equal(M.mzResumoTx({ total: 4, prontas: 2, rodando: 0, voce: 2, passos: 1 }), '2 de 4 prontas · 2 esperam você · 1 passo por criar');
});

test('mesa: ligar — o objetivo é sempre a origem, sem repetir e sem fechar círculo', () => {
  const m = M.mzVazia(); const g = M.mzNovoObjetivo(m, 'Objetivo A'), g2 = M.mzNovoObjetivo(m, 'Objetivo B');
  const s1 = M.mzNovoPasso(m, 'design', g, 'Objetivo A'), s2 = M.mzNovoPasso(m, 'testes', s1, 'Objetivo A');
  const model = M.mzModel(m, [T('1', 'Tarefa solta', 'fila')]);
  assert.deepEqual(M.mzPodeLigar(model, 't:1', g2), { a: g2, b: 't:1' }, 'puxou da tarefa até o objetivo: vira objetivo → tarefa');
  assert.match(M.mzPodeLigar(model, g, g2).why, /não entra dentro de outro/);
  assert.match(M.mzPodeLigar(model, s1, g).why, /já estão ligadas/);
  assert.match(M.mzPodeLigar(model, s2, s1).why, /já estão ligadas/);
  { const m2 = M.mzVazia(); const o = M.mzNovoObjetivo(m2, 'O'); const p1 = M.mzNovoPasso(m2, 'design', o, 'O'), p2 = M.mzNovoPasso(m2, 'construir', p1, 'O'), p3 = M.mzNovoPasso(m2, 'testes', p2, 'O');
    assert.match(M.mzPodeLigar(M.mzModel(m2, []), p3, p1).why, /círculo/, 'o fim da linha não volta pro meio dela'); }
  assert.match(M.mzPodeLigar(model, s1, s1).why, /outra peça/);
  assert.deepEqual(M.mzPodeLigar(model, s2, 't:1'), { a: s2, b: 't:1' });
});

test('mesa: a tarefa que nasce com o título pedido toma o lugar do passo', () => {
  const m = M.mzVazia(); const g = M.mzNovoObjetivo(m, 'Pedidos fáceis'); const s = M.mzNovoPasso(m, 'seguranca', g, 'Pedidos fáceis'); const s2 = M.mzNovoPasso(m, 'testes', s, 'Pedidos fáceis');
  m.pos[s] = { x: 300, y: 40 };
  assert.equal(M.mzCasa(m, [T('9', 'Outra coisa', 'fila')]), false);
  assert.equal(M.mzCasa(m, [T('9', '  segurança — pedidos fáceis ', 'andamento')]), true, 'compara sem ligar pra caixa nem espaço');
  assert.deepEqual(m.steps.map(x => x.id), [s2]);
  assert.deepEqual(m.edges, [{ a: g, b: 't:9' }, { a: 't:9', b: s2 }], 'a linha continua inteira, agora passando pela tarefa');
  assert.deepEqual(m.pos['t:9'], { x: 300, y: 40 }, 'fica onde o passo estava');
});

test('mesa: cada objetivo abre uma linha pra direita; soltas embaixo; posição guardada manda', () => {
  const m = M.mzVazia(); const g = M.mzNovoObjetivo(m, 'A'); const s1 = M.mzNovoPasso(m, 'design', g, 'A'); const s2 = M.mzNovoPasso(m, 'testes', s1, 'A'); const s3 = M.mzNovoPasso(m, 'docs', g, 'A');
  const model = M.mzModel(m, [T('1', 'Solta', 'fila')]);
  const L = M.mzLayout(model, {});
  assert.ok(L.pos[s1].x > L.pos[g].x + M.MZ_TAM.goal[0] && L.pos[s2].x > L.pos[s1].x + M.MZ_TAM.step[0], 'cada passo numa coluna à direita do anterior');
  assert.ok(L.pos[s3].y >= L.pos[s1].y + M.MZ_TAM.step[1], 'irmãos não se sobrepõem');
  assert.ok(L.pos['t:1'].y > L.pos[s3].y + M.MZ_TAM.step[1], 'soltas ficam abaixo das linhas'); assert.ok(L.soltasY > 0); assert.equal(L.soltas, 1);
  const todos = Object.values(L.pos); assert.equal(new Set(todos.map(p => p.x + ',' + p.y)).size, todos.length, 'ninguém em cima de ninguém');
  assert.ok(L.w >= L.pos[s2].x + M.MZ_TAM.step[0] && L.h >= L.pos['t:1'].y + M.MZ_TAM.task[1], 'o plano cabe todo mundo');
  const L2 = M.mzLayout(model, { 't:1': { x: 500, y: 12 }, 'sumiu': { x: 1, y: 1 } });
  assert.deepEqual(L2.pos['t:1'], { x: 500, y: 12 }); assert.equal(L2.soltasY, 0, 'arrastou a solta: o rótulo some'); assert.ok(!L2.pos.sumiu);
  assert.match(M.mzCaminho(10, 20, 210, 80), /^M10 20 C110 20 110 80 210 80$/);
});

test('mesa: o desenho — texto escapado, fio vivo pra quem roda, protótipo dito na tela', () => {
  const m = M.mzVazia(); const g = M.mzNovoObjetivo(m, 'Objetivo <b>x</b>'); const s = M.mzNovoPasso(m, 'revisao', g, 'o'); m.edges.push({ a: g, b: 't:1' }, { a: g, b: 't:2' });
  const model = M.mzModel(m, [T('1', 'Rodando', 'andamento', { live: 'Edit <src>' }), T('2', 'Entregue', 'concluidas', { epicId: 'e', epicName: 'Épico' })]);
  const h = M.mzHtml(model, M.mzLayout(model, {}), { sel: g, entra: true });
  assert.match(h, /class="mz entra" id="mz"/); assert.match(h, /Objetivo &lt;b&gt;x&lt;\/b&gt;/); assert.ok(!h.includes('Objetivo <b>x'));
  assert.match(h, /class="mz-fio vivo" data-e="g:1\|t:1"/); assert.match(h, /class="mz-fio feito" data-e="g:1\|t:2"/); assert.match(h, /class="mz-fio plano" data-e="g:1\|s:2"/);
  assert.match(h, /<span class="mz-live">Edit &lt;src&gt;<\/span>/);
  assert.equal((h.match(/class="mz-corta"/g) || []).length, 3, 'só as ligações feitas aqui têm o × de desligar'); assert.ok(!/data-corta="g:e:e\|t:2"/.test(h));
  assert.ok(!/data-tira="g:e:e"/.test(h) && /data-tira="g:1"/.test(h) && !/data-tira="t:1"/.test(h), 'só objetivo e passo daqui saem da mesa');
  assert.match(h, /mz-no goal sel/); assert.match(h, /protótipo · salvo neste computador/);
  assert.equal((h.match(/class="mz-peca"/g) || []).length, M.MZ_PECAS.length); assert.equal((h.match(/class="mz-rec"/g) || []).length, M.MZ_RECEITAS.length);
  assert.match(M.mzHtml(M.mzModel(M.mzVazia(), []), M.mzLayout(M.mzModel(M.mzVazia(), []), {}), {}), /Comece por um objetivo/);
});

test('mesa: ganchos — terceira forma de ver a Central, sem colidir com a Mesa de ideias (38-mesa)', () => {
  const kb = read('js/72-kanban.js'), qf = read('js/22-quadro-fluxo.js'), idx = read('index.html'), css = read('css/99-zz-leve.css'), m38 = read('js/38-mesa.js');
  assert.match(idx, /<script src="js\/72-kanban\.js"><\/script>\s*<script src="js\/73-mesa-central\.js"><\/script>/);
  assert.match(kb, /function kbCentralMesa\(team\)\{[^}]*!team && lsGet\(kbCentralKey\(\)\)==='mesa'/, 'só nas Minhas');
  assert.match(kb, /data-kbview="mesa"[^>]*aria-label="ver em mesa"/); assert.match(qf, /kbMesaBtnHtml\(false, !flowTableOk\(\)\)/, 'o botão é um só, vindo do 72');
  assert.match(kb, /if\(kbCentralMesa\(false\)\) return \{ n:Math\.max\(1, vms\.length\), html:mzCentralHtml\(vms\), vms \}/);
  assert.match(kb, /el\.querySelector\('#mz'\) && typeof mzWire==='function'\) mzWire\(el, vms, h\)/);
  // nomes globais: nenhum repetido com o 38-mesa (o primeiro rascunho colidiu e o arquivo inteiro deixou de carregar)
  const nomes = (s) => new Set([...s.matchAll(/^(?:const|let|var|function|async function) ([A-Za-z_$][\w$]*)/gm)].map(x => x[1]));
  const a = nomes(src), b = nomes(m38); assert.deepEqual([...a].filter(n => b.has(n)), []);
  // cor só por token: nenhuma cor fixa na seção da mesa
  const sec = css.slice(css.indexOf('MESA da Central')); assert.ok(sec.length > 2000); assert.ok(!/#[0-9a-fA-F]{3,8}\b|rgba?\(/.test(sec), 'a mesa usa os tokens do tema');
  assert.match(sec, /prefers-reduced-motion:reduce\)\{[^}]*\.mz-fio\.vivo/);
  assert.match(src, /area\.onscroll=\(\)=>\{ MZ\.sx=area\.scrollLeft/, 'a Central repinta sozinha: o passeio pela mesa fica guardado');
  assert.ok(!/window\.confirm|[^a-zA-Z]confirm\(/.test(src), 'nada de confirm (no Tauri ele responde sim sozinho)');
});
