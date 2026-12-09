// VIGIA DE PRs: as regras puras da tela (selo, fila, comentário, pedido de tarefa, leitura do repositório colado).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const src = readFileSync(new URL('../src/js/91-vigia.js', import.meta.url), 'utf8');
const V = new Function(src.slice(src.indexOf('// @vigia-puro-inicio'), src.indexOf('// @vigia-puro-fim')) + '\nreturn { vgConta, vgSelo, vgFila, vgComentario, vgPedidoTarefa, vgSlug, VG_TETO_DIA };')();
const A = [
  { gravidade: 'critica', tipo: 'seguranca', titulo: 'SQL montado com texto do usuário', arquivo: 'src/pedidos.ts', linha: 42, explicacao: 'O filtro entra direto na consulta.', confirmado: true, prova: 'node .vigia-prova/sql.js → devolveu pedidos de outro cliente', correcao: 'Use parâmetros ($1).' },
  { gravidade: 'media', tipo: 'qualidade', titulo: 'Erro engolido no catch', arquivo: 'src/frete.ts', linha: 10, explicacao: 'O catch vazio esconde a falha.', confirmado: false, prova: '', correcao: 'Propague o erro.' },
  { gravidade: 'baixa', tipo: 'uso-indevido', titulo: 'Promise sem await', arquivo: 'src/log.ts', linha: 3, explicacao: 'x', confirmado: false, prova: '', correcao: '' },
];
const PR = { slug: 'minha-org/loja-web', number: 31, title: 'Filtro por cliente', resumo: 'O PR adiciona o filtro.', revisadoSha: 'abcdef1234567', achados: A, estado: 'pronto' };

test('contagem e selo de um PR', () => {
  assert.deepEqual(V.vgConta(A), { critica: 1, alta: 0, media: 1, baixa: 1, total: 3, provados: 1 });
  assert.deepEqual(V.vgSelo(PR), { tx: '3 achados · pior: crítica', tom: 'bad' });
  assert.deepEqual(V.vgSelo({ estado: 'pronto', achados: [] }), { tx: 'nada encontrado', tom: 'ok' });
  assert.deepEqual(V.vgSelo({ estado: 'pronto', achados: [A[1]] }), { tx: '1 achado · pior: média', tom: 'warn' });
  assert.equal(V.vgSelo({ estado: 'fila', desatualizado: true }).tx, 'commit novo — na fila');
  assert.equal(V.vgSelo({ estado: 'rascunho' }).tom, 'mute');
  assert.equal(V.vgSelo({ estado: 'erro' }).tom, 'bad');
});

test('fila: só o que espera revisão, do mais antigo pro mais novo, até o teto do dia', () => {
  const prs = [{ number: 1, estado: 'pronto' }, { number: 2, estado: 'fila', updatedAt: '2026-12-09T12:00:00Z' }, { number: 3, estado: 'fila', updatedAt: '2026-12-09T09:00:00Z' }, { number: 4, estado: 'rascunho' }, { number: 5, estado: 'erro' }];
  assert.deepEqual(V.vgFila(prs, 0, 20).map(p => p.number), [3, 2]);
  assert.deepEqual(V.vgFila(prs, 19, 20).map(p => p.number), [3], 'só cabe mais uma hoje');
  assert.deepEqual(V.vgFila(prs, 20, 20), [], 'teto do dia: erro e rascunho nunca entram, e nada mais roda');
  assert.equal(V.VG_TETO_DIA, 20);
});

test('comentário pro PR: só os achados marcados, prova só quando rodou, e o aviso de conferir', () => {
  const c = V.vgComentario(PR, [0, 1]);
  assert.match(c, /^### Revisão do Vigia de PRs/); assert.match(c, /\*\*1\. \[crítica · segurança\] SQL montado/); assert.match(c, /`src\/pedidos\.ts:42`/);
  assert.match(c, /Prova que rodou[\s\S]*devolveu pedidos de outro cliente/); assert.match(c, /\*\*2\. \[média · qualidade\] Erro engolido/);
  assert.match(c, /Suspeita lida no código — não foi executada/); assert.doesNotMatch(c, /Promise sem await/, 'o desmarcado não vai');
  assert.match(c, /commit `abcdef123`/); assert.match(c, /pode haver falso positivo/);
  assert.equal(V.vgComentario(PR, []), '', 'sem nada marcado não há comentário');
});

test('pedido de tarefa pro Comando diz o projeto, o PR e cada correção', () => {
  const t = V.vgPedidoTarefa(PR, [0]);
  assert.match(t, /no projeto loja-web/); assert.match(t, /PR #31 \(Filtro por cliente\)/); assert.match(t, /1\) \[crítica\] SQL montado.*src\/pedidos\.ts:42.*Use parâmetros/);
});

test('repositório colado: dono/repo ou o endereço do GitHub — e mais nada', () => {
  assert.equal(V.vgSlug('minha-org/loja-web'), 'minha-org/loja-web');
  assert.equal(V.vgSlug(' https://github.com/minha-org/loja-web/pull/31 '), 'minha-org/loja-web');
  assert.equal(V.vgSlug('git@github.com:minha-org/loja-web.git'), 'minha-org/loja-web');
  for (const ruim of ['', 'loja-web', 'a/b/c', '../etc', 'a/b;rm -rf', 'https://gitlab.com/a/b', 'a b/c']) assert.equal(V.vgSlug(ruim), '', ruim);
});
