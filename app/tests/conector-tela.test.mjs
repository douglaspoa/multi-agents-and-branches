// Conector MCP: a ponta da tela (89-comando-conector.js) e o cartão de confirmação pra pedido que vem de fora.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const JS = readFileSync(new URL('../src/js/89-comando-conector.js', import.meta.url), 'utf8');
const AG = readFileSync(new URL('../src/js/89-comando-agente.js', import.meta.url), 'utf8');
const puro = JS.slice(JS.indexOf('// @conector-puro'), JS.indexOf('// @conector-puro-fim'));
const F = new Function(puro + '\nreturn { conAcessoTx, conNovos, conStatusTx };')();

test('pedido de acesso: mostra quem pede, o código pra conferir e manda recusar se não foi você', () => {
  const t = F.conAcessoTx({ cliente: 'Claude', retorno: 'claude.ai', visto: 'K3QP', pediu: ['starfork.ler', 'starfork.agir'] });
  assert.match(t, /O Claude quer se conectar/); assert.match(t, /retorno: claude\.ai/); assert.match(t, /código K3QP/); assert.match(t, /recuse/); assert.match(t, /só a leitura/);
  assert.match(F.conAcessoTx({ visto: 'AB12', pediu: ['starfork.ler'] }), /pediu só leitura/);
  assert.match(F.conAcessoTx(null), /código \?\?\?\?/);
});

test('um pedido de acesso nunca é perguntado duas vezes', () => {
  const vistos = new Set(['a']);
  assert.deepEqual(F.conNovos([{ id: 'a' }, { id: 'b' }, null, {}], vistos).map((x) => x.id), ['b']);
  assert.deepEqual(F.conNovos(undefined, vistos), []);
});

test('situação nos Ajustes: desligado, no ar sem acesso, e com acessos e casos ruins', () => {
  assert.equal(F.conStatusTx({ ligado: false }), 'Desligado. Nenhum endereço aberto.');
  assert.match(F.conStatusTx({ ligado: true, endereco: 'http://127.0.0.1:47600/mcp', acessos: [], chamadas: 0 }), /só neste Mac: http:\/\/127\.0\.0\.1:47600\/mcp · nenhum acesso liberado ainda · 0 chamadas/);
  assert.match(F.conStatusTx({ ligado: true, endereco: 'x', acessos: [{ agir: false }, { agir: true }], chamadas: 12, ruins: 1 }), /2 acessos liberados \(1 com agir\) · 12 chamadas registradas · 1 caso ruim na fila/);
  assert.match(F.conStatusTx({ ligado: true, endereco: 'x', acessos: [{ agir: false }], chamadas: 3 }), /1 acesso liberado \(só leitura\)/);
});

test('a tela: desligado por padrão, confirma tudo por padrão, e nunca usa window.confirm', () => {
  assert.match(JS, /function conLigado\(\)\{ return lsGet\('conectorMcp'\)==='1'; \}/);
  assert.match(JS, /function conConfirmaTudo\(\)\{ return lsGet\('conectorConfirma'\)!=='0'; \}/);
  assert.ok(!/window\.confirm|[^a-zA-Z]confirm\(/.test(JS), 'pergunta sempre com askYes');
  assert.match(JS, /cmdAgFerramenta\(Object\.assign\(\{\}, req, \{ remoto:true \}\)\)/, 'pedido de fora vai sempre marcado como remoto, mesmo que o arquivo diga outra coisa');
  assert.match(JS, /conector_acesso_responder',\{ id:a\.id, ok:!!ok, agir:!!agir \}/);
});

test('pedido de fora: toda ação pede o sim na tela, com aviso, e não mexe no cartão do agente do app', () => {
  assert.match(AG, /CMD_AG_CONFIRMA\.has\(p\.acao\) \|\| \(remoto && \(typeof conConfirmaTudo!=='function' \|\| conConfirmaTudo\(\)\)\)/);
  assert.match(AG, /if\(!remoto\) CMDAG\.espera=m;/); assert.match(AG, /teto=remoto\?170000:12\*60000/);
  assert.match(AG, /pushNotif\('O Claude pediu uma ação no Starfork'/);
  assert.match(readFileSync(new URL('../src/js/89-comando.js', import.meta.url), 'utf8'), /m\.remoto\?'O Claude pediu isto de fora — confirma\?'/, 'o cartão diz de onde veio o pedido');
  assert.match(AG, /\(CMDAG\.on\|\|remoto\) && !m\.done\)\{ m\.tarde=true/, 'sem resposta: o cartão fica na tela e nada roda');
});
