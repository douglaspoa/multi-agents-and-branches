// ARTEFATOS DO CLAUDE dentro do Starfork (89-zz-artefatos-claude, 21/12). Dados fictícios.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const read = (f) => readFileSync(new URL('../src/' + f, import.meta.url), 'utf8');
const src = read('js/89-zz-artefatos-claude.js');
const K = new Function(src.slice(src.indexOf('// @art-puro-inicio'), src.indexOf('// @art-puro-fim')) + '\nreturn { artNorm, artEh, artExtrai, artJunta, artNome, artTituloPagina, artFiltra, artHa, artLinhaHtml, artPaginaHtml, artLadoHtml, ART_LADO_MAX, artTarefaHtml, ART_RESUMO, artTipoArq };')();
const U = (id) => 'https://claude.ai/artifact/' + id;

test('artefatos: só o endereço de artefato do claude.ai vale, e sai normalizado', () => {
  assert.equal(K.artNorm('https://www.claude.ai/artifact/AbC_123-xyz?x=1#topo'), U('AbC_123-xyz'));
  assert.equal(K.artNorm(' https://claude.ai/public/artifacts/8bcbf6ea-c9c0-487e-b2a8-2c9131a2b6bd '), 'https://claude.ai/public/artifacts/8bcbf6ea-c9c0-487e-b2a8-2c9131a2b6bd');
  for (const bad of ['', 'http://claude.ai/artifact/abcdef123', 'https://claude.ai/chat/abcdef123', 'https://claude.ai/artifact/abc', 'https://claude.ai.evil.example/artifact/abcdef123', 'https://evil.example/?u=https://claude.ai/artifact/abcdef123', 'javascript:alert(1)']) assert.equal(K.artEh(bad), false, bad);
});

test('artefatos: acha os links numa fala — soltos, em markdown e dentro de JSON — sem repetir', () => {
  const t = 'Publiquei: https://claude.ai/artifact/1r4LB3VTwNj9VPt.\nResumo em [Plano de testes](https://claude.ai/artifact/JGEiLWtaqeeoqm3) e de novo https://claude.ai/artifact/1r4LB3VTwNj9VPt "x https://www.claude.ai/artifacts/zzzzzz99\\n"';
  const a = K.artExtrai(t);
  assert.deepEqual(a.map(x => x.id), ['1r4LB3VTwNj9VPt', 'JGEiLWtaqeeoqm3', 'zzzzzz99']);
  assert.equal(a[1].title, 'Plano de testes'); assert.equal(a[0].title, '');
  assert.equal(K.artExtrai('[https://claude.ai/artifact/abcdef123](https://claude.ai/artifact/abcdef123)')[0].title, '', 'o próprio link não é nome');
  assert.deepEqual(K.artExtrai('nada aqui https://claude.ai/chat/abcdef123'), []);
});

test('artefatos: junta as fontes, um por endereço, do mais novo pro mais antigo', () => {
  const l = K.artJunta([{ url: U('aaaaaa1'), title: '', taskId: 't1', ts: 1700000000 }, { url: U('bbbbbb2'), title: 'Painel', taskId: 't2', ts: 1700000900 }], [{ url: 'https://www.claude.ai/artifact/aaaaaa1', title: 'Estudo', ts: 1700000500000, onde: 'comando' }, { url: 'https://x.example/y' }]);
  assert.deepEqual(l.map(a => a.id), ['bbbbbb2', 'aaaaaa1']);
  assert.equal(l[1].title, 'Estudo', 'o nome vem de onde houver'); assert.equal(l[1].taskId, 't1'); assert.equal(l[1].ts, 1700000500000, 'segundos e milissegundos na mesma régua');
});

test('artefatos: nome que a pessoa lê e o título que a página manda', () => {
  assert.equal(K.artNome({ url: U('abcdef123'), id: 'abcdef123', title: 'Estudo do chat' }, {}), 'Estudo do chat');
  assert.equal(K.artNome({ url: U('abcdef123'), id: 'abcdef123', title: '' }, { [U('abcdef123')]: 'Testes da v2' }), 'Testes da v2');
  assert.equal(K.artNome({ url: U('abcdef123'), id: 'abcdef123' }, {}), 'Artefato abcdef');
  assert.equal(K.artTituloPagina('Testes da v2 - Claude'), 'Testes da v2'); assert.equal(K.artTituloPagina('Testes | Claude'), 'Testes');
  for (const t of ['Claude', 'Log in - Claude', 'Sign in', '', null]) assert.equal(K.artTituloPagina(t), '', String(t));
});

test('artefatos: a aba — vazia, carregando, com erro, busca e linhas escapadas', () => {
  assert.match(K.artPaginaHtml({ itens: [], total: 0 }), /Nenhum artefato por aqui ainda/);
  assert.match(K.artPaginaHtml({ itens: [], total: 0, carregando: true }), /Procurando artefatos/);
  assert.match(K.artPaginaHtml({ itens: [], total: 0, erro: 'banco <fechado>' }), /Não consegui ler os artefatos: banco &lt;fechado&gt;/);
  assert.match(K.artPaginaHtml({ itens: [], total: 6, q: 'zz"z' }), /Nenhum artefato com “zz&quot;z”/);
  const it = { url: U('abcdef123'), nome: 'Plano <b>x</b>', de: 'LW-12 · Prazo "CEP"', taskId: 't"1', quando: 'há 3 min' };
  const h = K.artPaginaHtml({ itens: [it], total: 1 });
  assert.match(h, /id="artLink"/, 'dá pra colar um link e abrir');
  assert.match(h, /data-artabrir="https:\/\/claude\.ai\/artifact\/abcdef123"[^>]*><b>Plano &lt;b&gt;x&lt;\/b&gt;<\/b>/);
  assert.match(h, /LW-12 · Prazo &quot;CEP&quot; · há 3 min/); assert.match(h, /data-arttask="t&quot;1"/);
  assert.match(h, /data-artfora=/); assert.match(h, /data-artcopia=/); assert.match(h, /class="btn sm primary" data-artabrir=[^>]*>Abrir</);
  assert.doesNotMatch(h, /id="artQ"/, 'busca só aparece com mais de 4');
  assert.match(K.artPaginaHtml({ itens: [it], total: 5 }), /id="artQ"/);
  assert.doesNotMatch(K.artLinhaHtml({ ...it, taskId: '' }), /data-arttask/, 'sem tarefa (veio do Comando), sem botão de tarefa');
  const f = K.artFiltra([{ nome: 'Relatório de Março', de: 'LW-1', url: 'u' }, { nome: 'Painel', de: 'LW-2', url: 'u2' }], 'relatorio', a => a.nome);
  assert.equal(f.length, 1); assert.equal(K.artFiltra([{ nome: 'A', de: 'LW-2', url: 'u' }], 'lw-2', a => a.nome).length, 1, 'acha pela tarefa');
});

test('artefatos: o bloco ao lado da conversa — some sem artefato, mostra os mais novos e leva pra aba', () => {
  assert.equal(K.artLadoHtml([]), '');
  const mk = (i) => ({ url: U('abcdef12' + i), nome: 'Art ' + i, de: '', quando: '' });
  const h = K.artLadoHtml(Array.from({ length: K.ART_LADO_MAX + 2 }, (_, i) => mk(i)));
  assert.equal((h.match(/data-artabrir=/g) || []).length, K.ART_LADO_MAX);
  assert.match(h, /data-artver="1">Ver os 6 artefatos</); assert.match(K.artLadoHtml([mk(1)]), /Ver todos/);
  assert.equal(K.artHa(10 * 60000, 7 * 60000), 'há 3 min'); assert.equal(K.artHa(1e9, 0), ''); assert.equal(K.artHa(3 * 86400000 + 1, 1), 'há 3 d');
});

test('artefatos: ligado no app — aba, lateral, Central, Comando e o login guardado só pro claude.ai', () => {
  const html = read('index.html');
  assert.match(html, /id="artefatosOverlay"[^>]*><div class="pgpage sempage" id="artefatosPage">/); assert.match(html, /id="artefatosBtn"/);
  assert.ok(html.indexOf('js/89-zz-artefatos-claude.js') > html.indexOf('js/89-comando.js'));
  assert.match(html, /css\/99-artefatos-claude\.css/);
  assert.match(src, /VIEW_META\.artefatos=/); assert.match(src, /cvOpenTop\(\{ kind:'web', url:u \}/, 'abre numa aba do próprio app');
  assert.match(src, /addEventListener\('click',[\s\S]*data-cmdlk[\s\S]*\}, true\)/, 'link de artefato clicado em qualquer tela é capturado antes de ir pra fora');
  assert.match(read('js/89-comando.js'), /artLadoCentral\(\)/);
  assert.match(read('js/89-comando-abrir.js'), /'abrir_artefato'/); assert.match(read('js/89-comando-agente.js'), /abrir_artefato/);
  assert.doesNotMatch(src, /window\.confirm|[^a-zA-Z]confirm\(/);
  const rs = readFileSync(new URL('../src-tauri/src/navexterno.rs', import.meta.url), 'utf8');
  assert.match(rs, /\.incognito\(!guardado\)/); assert.match(rs, /h == "claude\.ai" \|\| h == "www\.claude\.ai"/);
});

test('artefatos da tarefa: resumo padrão, publicados no Claude e arquivos — cada um com o seu vazio', () => {
  const v = K.artTarefaHtml({ claude: [], arquivos: ['requirements.json'], rodando: true });
  assert.match(v, /Artefatos desta tarefa/); assert.match(v, /O agente escreve este resumo ao terminar/);
  assert.match(v, /ainda não publicou nenhuma página no Claude/); assert.match(v, /Nenhum outro arquivo entregue/);
  assert.doesNotMatch(v, /data-artarq/, 'requirements.json não é artefato pra abrir');
  assert.match(K.artTarefaHtml({ claude: [], arquivos: [], encerrada: true }), /terminou antes de o resumo padrão existir/);
  const h = K.artTarefaHtml({ claude: [{ url: U('abcdef123'), nome: 'Estudo <x>', quando: 'há 2 h' }], arquivos: [K.ART_RESUMO, 'proof.png', 'video "1".mp4'] });
  assert.match(h, /class="artcard on" data-artarq="como-foi-feito\.md"/, 'o resumo padrão vem em destaque e abre');
  assert.match(h, /Publicados no Claude <small>1<\/small>/); assert.match(h, /data-artabrir="https:\/\/claude\.ai\/artifact\/abcdef123"[^>]*><b>Estudo &lt;x&gt;/);
  assert.match(h, /Arquivos entregues <small>2<\/small>/); assert.match(h, /data-artarq="video &quot;1&quot;\.mp4"/);
  assert.equal(K.artTipoArq('a.PNG'), 'imagem'); assert.equal(K.artTipoArq('x.mp4'), 'vídeo'); assert.equal(K.artTipoArq('notas.md'), 'documento');
});

test('artefato padrão: todo agente que executa recebe a regra; planejador e revisor não', async () => {
  const rs = readFileSync(new URL('../../src/resumo-padrao.ts', import.meta.url), 'utf8');
  assert.match(rs, /RESUMO_ARQUIVO = "como-foi-feito\.md"/); assert.equal(K.ART_RESUMO, 'como-foi-feito.md', 'o app procura o mesmo nome que o agente escreve');
  for (const sec of ['Que problema resolve', 'O que foi feito', 'Como foi feito', 'Onde mexeu', 'Como ver funcionando', 'O que ficou de fora']) assert.ok(rs.includes('## ' + sec), sec);
  assert.match(rs, /role === "planner" \|\| kind === "review"\) return ""/);
  for (const e of ['claude', 'codex', 'dsh']) assert.match(readFileSync(new URL('../../src/engine/' + e + '.ts', import.meta.url), 'utf8'), /resumoRule\(input\.role, input\.spec\.kind\)/, e);
  assert.match(read('js/77-tarefa-etapas.js'), /k:'artefatos', n:'Artefatos'/); assert.match(read('js/20-workspace-tarefa.js'), /fwRenderArtefatos\(t, main\)/);
});

test('tarefa: o resumo publicado no Claude abre a página e sai da lista dos outros', () => {
  const U = (id) => 'https://claude.ai/artifact/' + id;
  const j = K.artJunta([{ url: U('Resumo000001'), title: '', taskId: 't1', ts: 5, resumo: true }, { url: U('Respostas0002'), title: 'Respostas', taskId: 't1', ts: 9 }], [{ url: U('Respostas0002'), resumo: false }]);
  assert.deepEqual(j.map((a) => [a.id, a.resumo]), [['Respostas0002', false], ['Resumo000001', true]]);
  const h = K.artTarefaHtml({ claude: j.map((a) => Object.assign({ nome: a.title || 'Resumo' }, a)), arquivos: [K.ART_RESUMO, 'proof.md'] });
  assert.match(h, /Resumo padrão · publicado no Claude/);
  assert.match(h, /class="btn sm primary" data-artabrir="https:\/\/claude\.ai\/artifact\/Resumo000001"/);
  assert.match(h, /data-artarq="como-foi-feito\.md">ver o texto/);
  assert.match(h, /Publicados no Claude <small>1<\/small>/, 'o resumo não conta duas vezes');
  const s = K.artTarefaHtml({ claude: [], arquivos: [] });
  assert.match(s, /ainda não publicou nenhuma página no Claude/);
  const rs = readFileSync(new URL('../../src/resumo-padrao.ts', import.meta.url), 'utf8');
  const rust = readFileSync(new URL('../src-tauri/src/artefatos_claude.rs', import.meta.url), 'utf8');
  const marca = /RESUMO_MARCA = "([^"]+)"/.exec(rs)[1];
  assert.ok(rust.includes('MARCA_RESUMO: &str = "' + marca.toLowerCase() + '"'), 'o app procura a mesma marca que o agente escreve');
  assert.match(rs, /PUBLIQUE NO CLAUDE/);
});
