// PENDÊNCIAS da pessoa no Comando: as regras puras (achar, estado das tarefas ligadas, texto pro agente).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const src = readFileSync(new URL('../src/js/89-comando-pendencias.js', import.meta.url), 'utf8');
const P = new Function(src.slice(src.indexOf('// @pendencias-puro-inicio'), src.indexOf('// @pendencias-puro-fim')) + '\nreturn { CMD_PEND, pdNova, pdSaneia, pdEstado, pdAcha, pdTexto, pdResumo, pdReparte };')();
const L = [
  { id: 'a', texto: 'Fechar o filtro de datas com o time de produto', feita: false, tarefas: [{ id: 't1', code: 'LW-212' }, { id: 't2', code: 'LW-215' }] },
  { id: 'b', texto: 'Responder o questionário de segurança do cliente', feita: false, tarefas: [] },
  { id: 'c', texto: 'Levar a entrega do seletor pra homol', feita: false, tarefas: [{ id: 't3', code: 'LW-198' }] },
  { id: 'd', texto: 'Revisar o contrato da transportadora', feita: true, tarefas: [] },
  { id: 'e', texto: 'Revisar o contrato do fornecedor de frete', feita: false, tarefas: [] },
];
const estado = { t1: { fim: false, entregue: false, st: 'rodando' }, t2: { fim: true, entregue: true, st: 'integrada' }, t3: { fim: true, entregue: true, st: 'integrada' } };
const de = (t) => estado[t.id] || null;

test('estado: pronta só quando TODAS as tarefas ligadas terminaram; estado desconhecido nunca conta', () => {
  assert.deepEqual(P.pdEstado(L[0], de), { total: 2, fim: 1, abertas: 1, nsei: 0, semEntrega: 0, pronta: false });
  assert.equal(P.pdEstado(L[2], de).pronta, true);
  assert.equal(P.pdEstado(L[1], de).pronta, false, 'sem tarefa ligada nunca fica "pronta" sozinha');
  assert.deepEqual(P.pdEstado({ tarefas: [{ id: 't3' }, { id: 'outro-projeto' }] }, de), { total: 2, fim: 1, abertas: 0, nsei: 1, semEntrega: 0, pronta: false });
  assert.equal(P.pdEstado({ tarefas: [{ id: 'x' }] }, () => ({ fim: true, entregue: false, st: 'cancelada' })).semEntrega, 1);
});

test('achar a pendência: pelo número na lista de abertas, por pedaço do texto, sem chutar entre parecidas', () => {
  assert.equal(P.pdAcha(L, '2').um.id, 'b');
  assert.equal(P.pdAcha(L, 'pendência 3').um.id, 'c');
  assert.equal(P.pdAcha(L, 'a pendencia 1').um.id, 'a');
  assert.equal(P.pdAcha(L, 'questionário de segurança').um.id, 'b');
  assert.equal(P.pdAcha(L, 'filtro datas').um.id, 'a', 'palavras soltas, sem acento');
  assert.equal(P.pdAcha(L, 'contrato').um.id, 'e', 'a concluída não entra quando o pedido é sobre as abertas');
  assert.equal(P.pdAcha(L, 'contrato', true).varios.length, 2, 'com as concluídas, há duas parecidas: pergunta qual');
  assert.ok(P.pdAcha(L, 'foguete').nenhum); assert.ok(P.pdAcha(L, '').nenhum); assert.ok(P.pdAcha(L, '9').nenhum);
});

test('o texto pro agente numera as abertas, mostra as tarefas ligadas e diz quando dá pra concluir', () => {
  const t = P.pdTexto(L, de);
  assert.match(t, /Pendências abertas da pessoa \(4\)/);
  assert.match(t, /1\) Fechar o filtro.*tarefas ligadas: LW-212 \(rodando\), LW-215 \(integrada\)/);
  assert.match(t, /2\) Responder o questionário.*sem tarefa ligada/);
  assert.match(t, /3\) Levar a entrega.*PRONTA PRA CONCLUIR/);
  assert.match(t, /Concluídas: 1/);
  assert.equal(P.pdTexto([], de), 'A pessoa não tem nenhuma pendência anotada.');
  assert.match(P.pdResumo(L, de), /^4 abertas \(1 pronta pra concluir\): 1\) Fechar o filtro/);
  assert.equal(P.pdResumo([L[3]], de), '');
});

test('a lista do disco é saneada, e pendência nova nasce aberta e sem tarefa', () => {
  const s = P.pdSaneia([{ id: 'a', texto: '  duas   linhas\nde texto ', tarefas: [{ id: 't1', code: 'X' }, { semId: 1 }], lixo: 9 }, { id: 'a', texto: 'repetida' }, { texto: 'sem id' }, { id: 'v', texto: '   ' }, 'nada']);
  assert.equal(s.length, 1); assert.equal(s[0].texto, 'duas linhas de texto'); assert.equal(s[0].tarefas.length, 1); assert.equal(s[0].lixo, undefined);
  const n = P.pdNova(' Ligar pro  cliente ', 1000, 'id1');
  assert.deepEqual(n, { id: 'id1', texto: 'Ligar pro cliente', criada: 1000, feita: false, feitaEm: 0, tarefas: [], avisada: false });
  assert.deepEqual([...P.CMD_PEND].sort(), ['anotar_pendencia', 'concluir_pendencia', 'ligar_pendencia', 'reabrir_pendencia']);
});

test('lembrete com material colado: a pendência fica curta e o material vai INTEIRO pro detalhe', () => {
  const colado = 'chat preciso me lembrar de fazer isso então, depois me passa a criação da tabela que querem fazer [11h04] alinhei com o Rafael pra gente botar separado em um schema de auditoria. CREATE TABLE logs.app_log ( id bigint GENERATED ALWAYS AS IDENTITY, created_at timestamptz NOT NULL DEFAULT now() ) PARTITION BY RANGE (created_at);';
  const r = P.pdReparte(colado, '');
  assert.ok(r.texto.length <= 141 && r.texto.length > 30, r.texto); assert.match(r.detalhe, /CREATE TABLE logs\.app_log/); assert.match(r.detalhe, /PARTITION BY RANGE/);
  assert.deepEqual(P.pdReparte('Ligar pro contador', ''), { texto: 'Ligar pro contador', detalhe: '' });
  assert.deepEqual(P.pdReparte('Criar o schema de auditoria', 'CREATE TABLE x ();'), { texto: 'Criar o schema de auditoria', detalhe: 'CREATE TABLE x ();' });
  const n = P.pdNova('Criar o schema', 1, 'i', 'CREATE TABLE x ();'); assert.equal(n.detalhe, 'CREATE TABLE x ();');
  assert.equal(P.pdNova('sem detalhe', 1, 'i').detalhe, undefined);
  assert.equal(P.pdSaneia([{ id: 'a', texto: 't', detalhe: '  SQL aqui  ' }])[0].detalhe, 'SQL aqui');
  assert.match(P.pdTexto([{ id: 'a', texto: 'Criar o schema', feita: false, tarefas: [], detalhe: 'x'.repeat(50) }], () => null), /tem detalhes guardados: 50 caracteres — pra ler, ver pendencias com alvo = 1/);
});
