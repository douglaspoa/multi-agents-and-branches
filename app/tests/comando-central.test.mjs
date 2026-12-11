// A Central abre na conversa do Comando (89-comando-central, 11/12). Dados fictícios.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const src = read('js/89-comando-central.js');
const K = new Function(src.slice(src.indexOf('// @cmdc-puro-inicio'), src.indexOf('// @cmdc-puro-fim')) + '\nreturn { CMDC_KEY, cmdcLe, cmdcOla, cmdcVerHtml, cmdcInsere };')();

test('central: abre na conversa por padrão; só "tarefas" gravado muda isso', () => {
  for (const v of [null, undefined, '', 'conversa', 'lixo']) assert.equal(K.cmdcLe(v), 'conversa');
  assert.equal(K.cmdcLe('tarefas'), 'tarefas');
  assert.deepEqual([0, 4, 5, 11, 12, 17, 18, 23].map(K.cmdcOla), ['Boa madrugada', 'Boa madrugada', 'Bom dia', 'Bom dia', 'Boa tarde', 'Boa tarde', 'Boa noite', 'Boa noite']);
  const h = K.cmdcVerHtml('conversa');
  assert.deepEqual([...h.matchAll(/data-cmdvis="(\w+)" aria-pressed="(\w+)"/g)].map(m => m[1] + ':' + m[2]), ['conversa:true', 'list:false', 'board:false', 'mesa:false']);
});

test('central: "@ Tarefa" e "/ Comandos" escrevem no cursor sem colar na palavra', () => {
  assert.deepEqual(K.cmdcInsere('', 0, 0, '@'), { v: '@', pos: 1 });
  assert.deepEqual(K.cmdcInsere('aprova', 6, 6, '@'), { v: 'aprova @', pos: 8 });
  assert.deepEqual(K.cmdcInsere('aprova ', 7, 7, '/'), { v: 'aprova /', pos: 8 });
  assert.deepEqual(K.cmdcInsere('ver isso aqui', 4, 8, '@'), { v: 'ver @ aqui', pos: 5 }, 'troca a seleção');
  assert.deepEqual(K.cmdcInsere('ab', 99, 99, '@'), { v: 'ab @', pos: 4 }, 'cursor fora do texto não quebra');
});

test('central: ganchos — uma tela só, com volta, e nada de nome repetido', () => {
  const idx = read('index.html'), cm = read('js/89-comando.js'), kb = read('js/72-kanban.js'), qf = read('js/22-quadro-fluxo.js'), css = read('css/99-zz-leve.css');
  assert.match(idx, /89-comando-tarefas\.js"><\/script>\s*<script src="js\/89-comando-central\.js"/);
  assert.match(src, /openTab=function\(kind\)\{ if\(kind==='comando'/, 'abrir o Comando leva pra aba Central, não cria outra aba');
  assert.match(src, /showActiveView=function\(\)\{[\s\S]*cmdcNaCentral\(\) && cmdcOn\(\)[\s\S]*classList\.add\('astab'\)/);
  assert.match(cm, /function cmdAtiva\(\)\{[^\n]*t\.kind==='flow' && typeof cmdcOn==='function' && cmdcOn\(\)/, 'a Central na conversa conta como Comando à vista (voz e avisos dependem disso)');
  assert.match(kb, /cmdcBtnHtml\(\):''\}<button/); assert.match(kb, /v==='conversa' && typeof cmdcVai==='function'\) return cmdcVai\('conversa'\)/);
  assert.match(qf, /cmdcBtnHtml\(\):''\)\+/, 'a barra da Central tem o botão que volta pra conversa');
  assert.match(cm, /<b id="cmdOla">Comando<\/b>/); assert.match(cm, /data-cmdins="@"[\s\S]{0,200}data-cmdins="\/"/); assert.match(cm, /id="cmdSend" aria-label="enviar"/);
  // .cmdver já é dos "versões" do radar (99-comando.css): o seletor novo usa outro nome
  assert.ok(!/cmdver\b/.test(src) && /\.cmdvis\{/.test(css));
  const sec = css.slice(css.indexOf('Comando na Central: visual da conversa')); assert.ok(sec.length > 1500 && !/#[0-9a-fA-F]{3,8}\b|rgba?\(/.test(sec), 'cor só por token');
  for (const m of sec.matchAll(/([^{}]*:focus-visible[^{}]*)\{([^}]*)\}/g)) assert.ok(/var\(--ring\)/.test(m[2]), 'foco visível: ' + m[1]);
});
