// 89-comando-vivo: a via rápida do Comando (só lê e navega), o foco na tela, a voz no app todo e o Esc duas vezes.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const JS = read('js/89-comando-vivo.js'), CMD = read('js/89-comando.js'), HTML = read('index.html'), CSS = read('css/99-comando.css');
const V = new Function(JS.slice(JS.indexOf('// @vivo-puro-inicio'), JS.indexOf('// @vivo-puro-fim'))
  + '\nreturn { CMD_VIVO_K, CMD_VIVO_SYS, cmdVivoCabe, cmdVivoRespondendo, cmdVivoInstante, cmdVivoPrompt, cmdVivoParse, cmdVivoPara, cmdVivoEsc, cmdVivoRotulo };')();
const REFS = [{ id: 't1', ref: 'LW-10', code: 'LW-10', title: 'Ajustar o frete' }, { id: 't2', ref: 'LW-11', code: 'LW-11', title: 'Tela de login' }, { id: 't3', ref: 'T1', code: '', title: 'Sem issue' }];
const EPICS = [{ id: 'e1', name: 'Checkout novo' }, { id: 'e2', name: 'Checkout antigo' }];

test('via rápida: só o que lê ou navega está na lista — nada que cria, instrui, aprova ou encerra', () => {
  for (const k of ['instruir', 'encerrar', 'aprovar', 'continuar', 'criar_demanda', 'ambiente', 'perguntar', 'refazer']) assert.ok(!V.CMD_VIVO_K.includes(k), k);
  assert.match(V.CMD_VIVO_SYS, /\{"k":"agente"\}/);
});

test('via rápida: a resposta vira ação só quando bate EXATO com uma tarefa, tela ou épico que existe', () => {
  assert.deepEqual(V.cmdVivoParse('{"k":"abrir","alvo":"LW-11"}', REFS, EPICS), { k: 'abrir', id: 't2' });
  assert.deepEqual(V.cmdVivoParse('claro!\n{"k":"aba","alvo":"@lw-10","aba":"Código"}', REFS, EPICS), { k: 'aba', id: 't1', aba: 'codigo' });
  assert.deepEqual(V.cmdVivoParse('{"k":"tela","alvo":"Central"}', REFS, EPICS), { k: 'tela', tela: 'flow' });
  assert.deepEqual(V.cmdVivoParse('{"k":"espera"}', REFS, EPICS), { k: 'espera' });
  assert.deepEqual(V.cmdVivoParse('{"k":"parar","alvo":"todas"}', REFS, EPICS), { k: 'parar' });
  assert.deepEqual(V.cmdVivoParse('{"k":"epico","alvo":"checkout novo"}', REFS, EPICS), { k: 'epico', id: 'e1' });
  assert.deepEqual(V.cmdVivoParse('{"k":"provas"}', REFS, EPICS), { k: 'provas' });
});

test('via rápida: na dúvida vai pro agente (null)', () => {
  for (const raw of ['', 'ok', 'não sei', '{"k":"agente"}', '{"k":"encerrar","alvo":"LW-10"}', '{"k":"abrir","alvo":"LW-99"}', '{"k":"abrir"}', '{"k":"tela","alvo":"lua"}',
    '{"k":"epico","alvo":"checkout"}', '{"k":"status","alvo":"LW-10"}', '{"k":"parar","alvo":"LW-99"}', '{quebrado'])
    assert.equal(V.cmdVivoParse(raw, REFS, EPICS), null, raw);
  assert.deepEqual(V.cmdVivoParse('{"k":"aba","alvo":"LW-10","aba":"jardim"}', REFS, EPICS), { k: 'abrir', id: 't1' }); // aba que não existe: abre a tarefa
});

test('via rápida: só tenta em pedido curto, de uma linha, sem anexo e sem barra', () => {
  assert.equal(V.cmdVivoCabe('abre a tarefa do login'), true);
  assert.equal(V.cmdVivoCabe('abre a tarefa do login', true), false);
  assert.equal(V.cmdVivoCabe('/encerrar @LW-10'), false);
  for (const curta of ['sim', 'pode ser', 'obrigado']) assert.equal(V.cmdVivoCabe(curta), false, curta); // resposta de conversa: direto pro agente
  assert.equal(V.cmdVivoCabe('a do login mesmo', false, true), false); // está respondendo uma pergunta do Comando
  assert.equal(V.cmdVivoRespondendo([{ r: 'you', text: 'oi' }, { r: 'bot', text: 'Qual delas, a **LW-10** ou a LW-11?' }, { r: 'sys', text: 'parado' }]), true);
  assert.equal(V.cmdVivoRespondendo([{ r: 'bot', text: 'Abri a Central.' }]), false);
  assert.equal(V.cmdVivoRespondendo([{ r: 'bot', text: 'Quer ver?' }, { r: 'you', text: 'outra coisa' }]), false);
  assert.equal(V.cmdVivoCabe('linha um\nlinha dois'), false);
  assert.equal(V.cmdVivoCabe('quero que você olhe todas as tarefas do épico e me diga qual delas está mais atrasada e por quê'), false);
});

test('na hora, sem IA: só navegação em frase direta, com o código dito ou a tela pelo nome', () => {
  assert.deepEqual(V.cmdVivoInstante('abre a LW-11', { k: 'abrir', id: 't2' }, true), { k: 'abrir', id: 't2' });
  assert.deepEqual(V.cmdVivoInstante('abre a central', { k: 'tela', tela: 'flow' }, true), { k: 'tela', tela: 'flow' });
  assert.equal(V.cmdVivoInstante('abre a tela de login', { k: 'abrir', id: 't2' }, true), null); // achou pelo título: quem decide é a IA
  assert.equal(V.cmdVivoInstante('abre a LW-11', { k: 'abrir', id: 't2' }, false), null);       // frase não é direta
  assert.equal(V.cmdVivoInstante('encerra a LW-11', { k: 'encerrar', id: 't2' }, true), null);  // nunca o que muda coisa
  assert.equal(V.cmdVivoInstante('por favor abre pra mim a LW-11 agora', { k: 'abrir', id: 't2' }, true), null);
});

test('o pedido da via rápida é pequeno e leva as tarefas, a que está aberta e o pedido', () => {
  const p = V.cmdVivoPrompt({ refs: REFS.map((r) => ({ ...r, st: 'rodando' })), epics: EPICS, foco: 'LW-10', conversa: ['Pessoa: oi'], pedido: 'abre a do login' });
  assert.ok(p.includes('- LW-11 · Tela de login · rodando') && p.includes('TAREFA ABERTA AO LADO: LW-10') && p.endsWith('PEDIDO: abre a do login'));
  assert.ok(p.length < 600);
  assert.ok(V.cmdVivoPrompt({ refs: Array.from({ length: 300 }, (_, i) => ({ ref: 'X-' + i, title: 't' })), pedido: 'x' }).split('\n').length < 70);
});

test('interromper: "para", "cancela", "chega" param; frase comum não; Esc só vale em dupla rápida', () => {
  for (const s of ['para', 'Pare!', 'cancela', 'chega', 'pode parar', 'para tudo', 'esquece']) assert.equal(V.cmdVivoPara(s), true, s);
  for (const s of ['para a LW-10 de rodar e abre a outra', 'isso é para o cliente', 'abre a central', '']) assert.equal(V.cmdVivoPara(s), false, s);
  assert.equal(V.cmdVivoEsc(1000, 1400), true);
  assert.equal(V.cmdVivoEsc(1000, 1700), false);
  assert.equal(V.cmdVivoEsc(0, 300), false);
});

test('o rótulo do foco diz o que está sendo feito', () => {
  assert.equal(V.cmdVivoRotulo({ k: 'abrir' }, 'LW-11'), 'Abrindo LW-11');
  assert.equal(V.cmdVivoRotulo({ k: 'aba', aba: 'codigo' }, 'LW-11'), 'Abrindo o código da LW-11');
  assert.equal(V.cmdVivoRotulo({ k: 'tela' }, 'Entregas'), 'Indo pra Entregas');
});

test('ligação: entra antes do agente, a voz não desliga ao sair do Comando e respeita quem prefere menos movimento', () => {
  assert.ok(HTML.indexOf('js/89-comando-vivo.js') > HTML.indexOf('js/89-comando-agente.js'));
  assert.ok(CMD.indexOf('await cmdVivo(text') < CMD.indexOf('const ok=await cmdAgente(text)') && CMD.indexOf('await cmdVivo(text') > 0);
  assert.ok(CMD.includes("else if(CMDV.on){ if(typeof cmdVivoFora==='function') cmdVivoFora(); else cmdVoiceToggle(); }"));
  assert.ok(/if\(CMDV\.live \|\| !CMDV\.on \|\| CMDV\.speaking\) return;/.test(CMD), 'falando continua sem ouvir (senão ouve a própria voz)');
  assert.ok(JS.includes("invokeQuiet('comando_rapido'") && JS.includes('9000'), 'sem resposta em 9 s: o agente assume');
  assert.ok(/prefers-reduced-motion: reduce\)\{ \.cmdvivo-foco,\.cmdvivo-dot\{animation:none\}/.test(CSS));
  assert.ok(!/#[0-9a-fA-F]{3,8}\b/.test(CSS.slice(CSS.indexOf('COMANDO AO VIVO'))), 'só tokens de cor');
});
