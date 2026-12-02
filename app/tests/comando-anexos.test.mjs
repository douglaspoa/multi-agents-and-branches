// ANEXOS no chat do Comando: as regras puras (o bloco que vai pro agente, o rótulo do cartão, o que fica salvo).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const src = readFileSync(new URL('../src/js/89-comando-anexos.js', import.meta.url), 'utf8');
const A = new Function(src.slice(src.indexOf('// @anexos-puro-inicio'), src.indexOf('// @anexos-puro-fim')) + '\nreturn { cmdAnexosRotulo, cmdAnexosBloco, cmdAnexoLeve, cmdAnexosLeves, cmdAnexosValem, CMD_ANEXOS_VALE_MS };')();
const png = { name: 'print-do-bug.png', kind: 'image', size: 204800, rel: '.cardume/attachments/print-do-bug.png', path: '/tmp/repo/.cardume/attachments/print-do-bug.png', ag: 'anexos/print-do-bug.png', dataUrl: 'data:image/png;base64,AAAA' };
const txt = { name: 'log.txt', kind: 'text', size: 31, text: 'erro: frete nulo na linha 42', rel: '.cardume/attachments/log.txt', path: '/tmp/repo/.cardume/attachments/log.txt', ag: 'anexos/log.txt' };

test('o bloco pro agente: texto vem inteiro; imagem e PDF vêm com o caminho da cópia e a ordem de ABRIR', () => {
  const b = A.cmdAnexosBloco([png, txt, { name: 'spec.pdf', kind: 'pdf', size: 900000, ag: 'anexos/spec.pdf' }]);
  assert.match(b, /^\n\n\[ANEXOS DA PESSOA NESTA MENSAGEM\]/); assert.match(b, /\[\/ANEXOS\]$/);
  assert.match(b, /1\. print-do-bug\.png \(image, 200 KB\) — imagem em anexos\/print-do-bug\.png : ABRA com a ferramenta Read/);
  assert.match(b, /2\. log\.txt \(text, 31 B\) — conteúdo:\n<<<\nerro: frete nulo na linha 42\n>>>/);
  assert.match(b, /3\. spec\.pdf \(pdf, .*\) — PDF em anexos\/spec\.pdf/);
  assert.doesNotMatch(b, /data:image|\/tmp\/repo/, 'nem a miniatura nem o caminho de fora da pasta do agente vão no pedido');
  assert.equal(A.cmdAnexosBloco([]), ''); assert.equal(A.cmdAnexosBloco(null), '');
});

test('cópia que falhou é dita com todas as letras — o agente não supõe o conteúdo', () => {
  assert.match(A.cmdAnexosBloco([Object.assign({}, png, { ag: '' })]), /não consegui deixar este arquivo ao seu alcance/);
});

test('rótulo do cartão de confirmação', () => {
  assert.equal(A.cmdAnexosRotulo([png]), '1 anexo: print-do-bug.png');
  assert.equal(A.cmdAnexosRotulo([png, txt]), '2 anexos: print-do-bug.png, log.txt');
  assert.equal(A.cmdAnexosRotulo([png, txt, txt, txt]), '4 anexos: print-do-bug.png, log.txt e mais 2');
  assert.equal(A.cmdAnexosRotulo([]), '');
});

test('conversa salva fica leve: sem miniatura nem texto inteiro, mas com o caminho (o cartão pendente ainda cria a tarefa com o anexo)', () => {
  const ms = [{ r: 'you', text: 'olha isso', atts: [png, txt] }, { r: 'bot', k: 'plano', plan: { passos: [{ acao: 'criar_demanda', anexos: [png] }] } }, { r: 'bot', k: 'md', text: 'ok' }];
  const L = A.cmdAnexosLeves(ms), tx = JSON.stringify(L);
  assert.doesNotMatch(tx, /data:image|frete nulo/); assert.match(tx, /print-do-bug\.png/);
  assert.equal(L[1].plan.passos[0].anexos[0].path, png.path); assert.equal(L[0].text, 'olha isso'); assert.equal(L[2], ms[2]);
  assert.ok(ms[0].atts[0].dataUrl && ms[1].plan.passos[0].anexos[0].dataUrl, 'o original (em memória) não é mexido');
});

test('anexo vale na conversa por 15 minutos e depois não entra em tarefa nova sozinho', () => {
  const g = { itens: [png], at: 1000 };
  assert.equal(A.cmdAnexosValem(g, 1000 + 60000).length, 1);
  assert.equal(A.cmdAnexosValem(g, 1000 + A.CMD_ANEXOS_VALE_MS + 1).length, 0);
  assert.equal(A.cmdAnexosValem(null, 5).length, 0);
});
