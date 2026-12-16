// 45-entrega-time: "abrir tarefa / abrir a conversa" de um cartão acha a tarefa nesta máquina, mesmo em outro projeto.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const JS = readFileSync(new URL('../src/js/45-entrega-time.js', import.meta.url), 'utf8');
const i = JS.indexOf('// @ctp-puro-inicio'), j = JS.indexOf('// @ctp-puro-fim');
const { ctpOndeMora } = new Function(JS.slice(i, j) + '\nreturn { ctpOndeMora };')();
const A = '/proj/loja', B = '/proj/estoque';

test('cartão de tarefa minha em OUTRO projeto: acha a tarefa lá (não cai na página de leitura)', () => {
  const ct = { id: 'c1', local_id: 'ajustar-frete', branch: 'feat/ajustar-frete' };
  const todas = [{ id: 'ajustar-frete', repo: B, branch: 'feat/ajustar-frete' }, { id: 'outra', repo: A, branch: 'feat/outra' }];
  assert.deepEqual(ctpOndeMora(ct, [{ id: 'outra', branch: 'feat/outra' }], todas, {}, A), { id: 'ajustar-frete', repo: B });
});

test('no projeto aberto: pelo mapa local→cartão ou pelo local_id', () => {
  assert.deepEqual(ctpOndeMora({ id: 'c1' }, [{ id: 't9' }], [], { t9: 'c1' }, A), { id: 't9', repo: '' });
  assert.deepEqual(ctpOndeMora({ id: 'c2', local_id: 't7' }, [{ id: 't7' }], [], {}, A), { id: 't7', repo: '' });
});

test('só o cartão existe aqui: tarefa de colega, cartão no backlog, apelido repetido com outra branch', () => {
  assert.equal(ctpOndeMora({ id: 'c1', local_id: 'x' }, [], [{ id: 'y', repo: B }], {}, A), null);
  assert.equal(ctpOndeMora({ id: 'c1', local_id: 'card-ab12' }, [{ id: 'card-ab12' }], [], {}, A), null);
  assert.equal(ctpOndeMora({ id: 'c1', local_id: 'fix', branch: 'feat/fix-a' }, [], [{ id: 'fix', repo: B, branch: 'feat/fix-b' }], {}, A), null);
  assert.equal(ctpOndeMora(null, [], [], {}, A), null);
});

test('mesmo apelido em dois projetos: vale o da branch do cartão; sem branch pra decidir, não chuta', () => {
  const todas = [{ id: 'fix', repo: B, branch: 'feat/fix-b' }, { id: 'fix', repo: '/proj/site', branch: 'feat/fix-s' }];
  assert.deepEqual(ctpOndeMora({ id: 'c1', local_id: 'fix', branch: 'feat/fix-s' }, [], todas, {}, A), { id: 'fix', repo: '/proj/site' });
  assert.equal(ctpOndeMora({ id: 'c1', local_id: 'fix' }, [], todas, {}, A), null);
});

test('a página de leitura continua existindo e a abertura passa pela troca de projeto da Central', () => {
  assert.ok(JS.includes("switchToProjectTask(o.repo, o.id)") && JS.includes("kind:'cttask'"));
});
