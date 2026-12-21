// As TAREFAS ao lado da conversa do Comando (89-comando-tarefas, 11/12). Dados fictícios.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const src = read('js/89-comando-tarefas.js');
const K = new Function(src.slice(src.indexOf('// @cmdtk-puro-inicio'), src.indexOf('// @cmdtk-puro-fim')) + '\nreturn { CMDTK_MAX, cmdTkGrupos, cmdTkCardHtml, cmdTkHtml, CMDTK_NOTA, cmdTkViva, cmdTkHa, cmdTkMs };')();
const it = (id, grupo, o) => ({ id, title: 'Tarefa ' + id, code: 'LW-' + id, grupo, nota: '', live: '', ...o });

test('comando: tarefas ao lado — sua vez, trabalhando, entregue hoje, nessa ordem', () => {
  const g = K.cmdTkGrupos([it('3', 'hoje'), it('2', 'rodando'), it('1', 'voce')]);
  assert.deepEqual(g.map(x => x.k), ['voce', 'rodando', 'hoje']);
  assert.deepEqual(K.cmdTkGrupos([it('2', 'rodando')]).map(x => x.nome), ['Trabalhando agora'], 'grupo vazio não aparece');
  const h = K.cmdTkHtml([it('1', 'voce', { nota: 'perguntou algo', title: 'Prazo <b>CEP</b>' }), it('2', 'rodando', { live: 'npm test <x>' }), it('3', 'rodando')], '2');
  assert.match(h, /Sua vez · 1[\s\S]*Trabalhando agora · 2/);
  assert.match(h, /class="cmdtk g-voce" data-cmdopen="1"/, 'clicar abre a tarefa (o mesmo data-cmdopen do chat)');
  assert.match(h, /Prazo &lt;b&gt;CEP&lt;\/b&gt;/); assert.match(h, /<span class="cmdtk-n">perguntou algo<\/span>/);
  assert.match(h, /class="cmdtk g-rodando sel" data-cmdopen="2"[\s\S]*<span class="cmdtk-live">npm test &lt;x&gt;<\/span>/, 'a tarefa de que a conversa fala fica marcada; a ação ao vivo é escapada');
  assert.match(h, /<span class="cmdtk-live">trabalhando…<\/span>/, 'rodando sem notícia ainda');
  const muitas = Array.from({ length: K.CMDTK_MAX + 3 }, (_, i) => it('r' + i, 'rodando'));
  const hm = K.cmdTkHtml(muitas, ''); assert.equal((hm.match(/class="cmdtk /g) || []).length, K.CMDTK_MAX); assert.match(hm, /e mais 3/);
  assert.match(K.cmdTkHtml([], ''), /Nenhuma tarefa aberta/);
});

test('comando: o painel traz as tarefas antes das pendências, e o botão diz o que esconde', () => {
  const cm = read('js/89-comando.js'), idx = read('index.html'), css = read('css/99-zz-leve.css');
  assert.match(cm, /if\(lsGet\('cmdpainel'\)==='fechado'\) return '';[\s\S]{0,260}cmdTarefasHtml\(\):''\)\+\(typeof artLadoCentral==='function'\?artLadoCentral\(\):''\)\+\(typeof pdPainelHtml==='function'\?pdPainelHtml\(\):''\)/);
  assert.match(cm, /'Mostrar tarefas e pendências':'Esconder tarefas e pendências'/);
  assert.match(idx, /89-comando-pendencias\.js"><\/script>\s*<script src="js\/89-comando-tarefas\.js"/);
  const sec = css.slice(css.indexOf('Comando: as tarefas ao lado')); assert.ok(sec.length > 800 && !/#[0-9a-fA-F]{3,8}\b|rgba?\(/.test(sec), 'cor só por token');
  assert.match(src, /cmdNeedsNow\(\)/, 'o "sua vez" é o mesmo do aviso do Comando (uma fonte só)');
});

test('comando: "trabalhando agora" é só quem deu notícia há pouco, e só do projeto aberto', () => {
  const agora = Date.parse('2026-12-11T15:00:00Z');
  assert.equal(K.cmdTkViva(agora, agora - 9 * 60000), true); assert.equal(K.cmdTkViva(agora, agora - 11 * 60000), false);
  assert.equal(K.cmdTkViva(agora, 0), true, 'sem hora conhecida vale o estado');
  assert.equal(K.cmdTkViva(agora, Math.floor((agora - 30 * 60000) / 1000)), false, 'hora em segundos também');
  assert.equal(K.cmdTkViva(agora, '2026-12-11T14:58:00Z'), true);
  assert.deepEqual([40 * 60000, 3 * 3600000, 50 * 3600000].map(d => K.cmdTkHa(agora, agora - d)), ['40 min', '3 h', '2 d']);
  const g = K.cmdTkGrupos([{ id: 'a', grupo: 'parada' }, { id: 'b', grupo: 'rodando' }]); assert.deepEqual(g.map(x => x.nome), ['Trabalhando agora', 'Abertas, sem atividade']);
  assert.match(src, /daqui=new Set\(minhas\.map/); assert.match(src, /needs\.filter\(n=>daqui\.has\(n\.id\)\)/); assert.match(src, /flowLiveTasks\(minhas\)/);
  assert.match(src, /poe\(t, 'parada', 'sem novidade do agente há '/);
});

test('comando: o agente lista uma pasta do computador e traz um arquivo (planilha já lida)', () => {
  const ag = read('js/89-comando-agente.js'), anx = read('js/89-comando-anexos.js'), mcp = readFileSync(new URL('../src-tauri/comando-mcp.mjs', import.meta.url), 'utf8');
  const P = new Function(ag.slice(ag.indexOf('/** A listagem de uma pasta em texto'), ag.indexOf('/** As ações que entram na ferramenta "agir"')) + '\nreturn cmdPastaTexto;')();
  const agora = Date.parse('2026-12-11T15:00:00Z');
  const t = P('Downloads', 'xls', [{ nome: 'embarques.xls', caminho: '/Users/fulana/Downloads/embarques.xls', pasta: false, tamanho: 20480, mexido: agora - 5 * 60000 }, { nome: 'antigos', caminho: '/Users/fulana/Downloads/antigos', pasta: true, tamanho: 0, mexido: agora - 3 * 86400000 }], agora);
  assert.match(t, /Em “Downloads” com “xls” no nome \(2, mais novos primeiro\)/); assert.match(t, /embarques\.xls \(20 KB, mexido há 5 min\) — \/Users\/fulana\/Downloads\/embarques\.xls/); assert.match(t, /\[pasta\] antigos — /);
  assert.match(P('Mesa', '', [], agora), /Nada em “Mesa”\. Diga isso à pessoa; não invente/);
  for (const k of ['pasta_do_computador', 'arquivo_do_computador']) { assert.ok(mcp.includes('"' + k + '"'), 'no esquema: ' + k); assert.ok(ag.includes(k + ":'"), 'no app: ' + k); }
  assert.match(mcp, /filtro: \{ type: "string"/); assert.match(ag, /invoke\('comando_pasta'/); assert.match(ag, /invoke\('comando_arquivo'/);
  assert.match(ag, /NÃO peça o caminho: liste com ver pasta_do_computador/);
  const B = new Function(anx.slice(anx.indexOf('// @anexos-puro-inicio'), anx.indexOf('// @anexos-puro-fim')) + '\nreturn cmdAnexosBloco;')();
  assert.match(B([{ name: 'embarques.xls', kind: 'text', size: 2048, text: '## Aba: A\nnavio\tcontainer\n', truncated: true }]), /embarques\.xls \(text, 2 KB\) — PLANILHA lida pelo app[^\n]*— TRUNCADO[^\n]*conteúdo:\n<<<\n## Aba: A/);
});
