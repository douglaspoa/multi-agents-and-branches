// CONECTOR MCP (HTTP) do Starfork: o servidor de verdade, numa porta livre, com um "app" de mentira respondendo na ponte.
// Cobre as travas: só 127.0.0.1, host/origem, OAuth com PKCE e aprovação no app, ler × agir, registro e casos ruins.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, readFileSync, readdirSync, renameSync, existsSync, statSync, utimesSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createHash, randomBytes } from 'node:crypto';
import http from 'node:http';
import { criaConector, redirectOk, respostaRuim, ferramentas } from '../src-tauri/conector-mcp.mjs';

const VOLTA = 'https://claude.ai/api/mcp/auth_callback';
const ACOES = '- instruir: manda uma instrução pra tarefa\n- encerrar: encerra a tarefa';
const linhas = (f) => (existsSync(f) ? readFileSync(f, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);
async function sobe(extra) {
  const dir = mkdtempSync(join(tmpdir(), 'sfconector-')), c = criaConector({ dir, porta: 0, acoes: ACOES, esperaMs: 1500, ...(extra || {}) });
  const porta = await c.ouvir(), base = 'http://127.0.0.1:' + porta;
  const vivo = () => writeFileSync(join(c.ponte, 'vivo'), '1');
  // o "app": responde cada pedido da ponte com o que a função disser
  let responde = (r) => 'ok ' + r.tool; const visto = [];
  const laco = setInterval(() => { for (const f of readdirSync(c.ponte)) { if (!f.endsWith('.req.json')) continue; const r = JSON.parse(readFileSync(join(c.ponte, f), 'utf8')); visto.push(r); const t = responde(r); if (t === undefined) continue;
    renameSync(join(c.ponte, f), join(c.ponte, r.id + '.run.json')); writeFileSync(join(c.ponte, r.id + '.res.json'), JSON.stringify({ texto: t })); } }, 30);
  return { c, dir, porta, base, vivo, visto, setResponde: (f) => { responde = f; }, fim: async () => { clearInterval(laco); await c.fechar(); } };
}
const pkce = () => { const v = randomBytes(32).toString('base64url'); return { v, d: createHash('sha256').update(v).digest('base64url') }; };
async function registra(base, redirects) { return fetch(base + '/register', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ client_name: 'Claude', redirect_uris: redirects || [VOLTA] }) }); }
/** Faz o caminho inteiro até o código: /authorize → o "app" aprova → /authorize/segue devolve o redirect com code. */
async function autoriza(s, client_id, desafio, escopos, ok = true) {
  const r = await fetch(`${s.base}/authorize?response_type=code&client_id=${client_id}&redirect_uri=${encodeURIComponent(VOLTA)}&code_challenge=${desafio}&code_challenge_method=S256&state=xyz&scope=starfork.ler%20starfork.agir`, { redirect: 'manual' });
  assert.equal(r.status, 302); const segue = s.base + r.headers.get('location'), id = new URL(segue).searchParams.get('id');
  const pedido = JSON.parse(readFileSync(join(s.c.ponte, id + '.auth.json'), 'utf8'));
  const espera = await fetch(segue, { redirect: 'manual' }); assert.equal(espera.status, 200); const html = await espera.text();
  assert.match(html, /Aprove no Starfork/); assert.ok(html.includes(pedido.visto), 'a página mostra o mesmo código que o app mostra');
  writeFileSync(join(s.c.ponte, id + '.authok.json'), JSON.stringify({ ok, escopos }));
  const fim = await fetch(segue, { redirect: 'manual' }); assert.equal(fim.status, 302);
  return { url: new URL(fim.headers.get('location')), pedido };
}
const troca = (base, o) => fetch(base + '/token', { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' }, body: new URLSearchParams(o) });
const mcp = (base, token, m) => fetch(base + '/mcp', { method: 'POST', headers: { 'content-type': 'application/json', ...(token ? { authorization: 'Bearer ' + token } : {}) }, body: JSON.stringify(m) });
async function entra(s, escopos) { const { client_id } = await (await registra(s.base)).json(), k = pkce(); s.vivo();
  const { url } = await autoriza(s, client_id, k.d, escopos); const t = await (await troca(s.base, { grant_type: 'authorization_code', code: url.searchParams.get('code'), code_verifier: k.v, client_id, redirect_uri: VOLTA })).json();
  return { client_id, ...t }; }

test('endereço de retorno: só o do Claude (ou loopback do Claude Code)', () => {
  assert.equal(redirectOk(VOLTA), true); assert.equal(redirectOk('https://claude.com/api/mcp/auth_callback'), true);
  assert.equal(redirectOk('http://127.0.0.1:53211/callback'), true);
  for (const ruim of ['https://claude.ai.evil.com/api/mcp/auth_callback', 'https://evil.com/api/mcp/auth_callback', 'https://claude.ai/outra', 'https://claude.ai/api/mcp/auth_callback?x=1', 'http://claude.ai/api/mcp/auth_callback', 'https://user@claude.ai/api/mcp/auth_callback', 'javascript:alert(1)', 'http://192.168.0.7/cb', ''])
    assert.equal(redirectOk(ruim), false, ruim);
});

test('resposta ruim: vazia, app calado e erro entram na fila; resposta normal não', () => {
  assert.equal(respostaRuim(''), 'vazia'); assert.equal(respostaRuim('(sem conteúdo)'), 'vazia');
  assert.equal(respostaRuim('O Starfork não está aberto no Mac da pessoa.'), 'sem resposta do app');
  assert.equal(respostaRuim('A ação rodou, mas o app não mostrou nenhum resultado.'), 'erro');
  assert.equal(respostaRuim('LW-212 rodando há 4 min'), '');
});

test('ler e agir são ferramentas e escopos separados; agir só aceita ação que existe', () => {
  const T = ferramentas(ACOES), agir = T.find((t) => t.name === 'agir');
  assert.deepEqual(T.filter((t) => t.escopo === 'starfork.agir').map((t) => t.name), ['agir']);
  assert.deepEqual(agir.inputSchema.properties.acao.enum, ['instruir', 'encerrar']);
  assert.equal(agir.annotations.readOnlyHint, false); assert.equal(T.find((t) => t.name === 'ver').annotations.readOnlyHint, true);
});

test('escuta só em 127.0.0.1; sem token é 401 com o ponteiro do OAuth; host e origem estranhos são barrados', async () => {
  const s = await sobe(); try {
    assert.equal(s.c.server.address().address, '127.0.0.1');
    const r = await mcp(s.base, null, { jsonrpc: '2.0', id: 1, method: 'tools/list' });
    assert.equal(r.status, 401); assert.match(r.headers.get('www-authenticate'), /^Bearer resource_metadata="http:\/\/127\.0\.0\.1:\d+\/\.well-known\/oauth-protected-resource"$/);
    const meta = await (await fetch(s.base + '/.well-known/oauth-protected-resource')).json(); assert.equal(meta.resource, s.base + '/mcp'); assert.deepEqual(meta.authorization_servers, [s.base]);
    const as = await (await fetch(s.base + '/.well-known/oauth-authorization-server')).json(); assert.deepEqual(as.code_challenge_methods_supported, ['S256']); assert.equal(as.registration_endpoint, s.base + '/register');
    const hostRuim = await new Promise((ok) => { const q = http.request({ host: '127.0.0.1', port: s.porta, path: '/.well-known/oauth-authorization-server', headers: { host: 'evil.example' } }, (x) => { x.resume(); ok(x.statusCode); }); q.end(); });
    assert.equal(hostRuim, 403, 'DNS rebinding: outro nome apontando pro 127.0.0.1 não entra');
    const origem = await fetch(s.base + '/mcp', { method: 'POST', headers: { origin: 'https://evil.example', 'content-type': 'application/json' }, body: '{}' }); assert.equal(origem.status, 403);
    assert.equal((await fetch(s.base + '/mcp')).status, 405);
  } finally { await s.fim(); }
});

test('registro recusa retorno que não é do Claude; sem o app aberto não há como aprovar', async () => {
  const s = await sobe(); try {
    assert.equal((await registra(s.base, ['https://evil.example/cb'])).status, 400);
    assert.equal((await registra(s.base, [VOLTA, 'https://evil.example/cb'])).status, 400);
    const { client_id } = await (await registra(s.base)).json(), k = pkce();
    const semApp = await fetch(`${s.base}/authorize?response_type=code&client_id=${client_id}&redirect_uri=${encodeURIComponent(VOLTA)}&code_challenge=${k.d}&code_challenge_method=S256`, { redirect: 'manual' });
    assert.equal(semApp.status, 503); assert.match(await semApp.text(), /Abra o Starfork/);
    s.vivo();
    const outroRetorno = await fetch(`${s.base}/authorize?response_type=code&client_id=${client_id}&redirect_uri=${encodeURIComponent('https://evil.example/cb')}&code_challenge=${k.d}&code_challenge_method=S256`, { redirect: 'manual' });
    assert.equal(outroRetorno.status, 400, 'retorno diferente do registrado: nem redireciona');
    const semPkce = await fetch(`${s.base}/authorize?response_type=code&client_id=${client_id}&redirect_uri=${encodeURIComponent(VOLTA)}`, { redirect: 'manual' });
    assert.equal(new URL(semPkce.headers.get('location')).searchParams.get('error'), 'invalid_request');
  } finally { await s.fim(); }
});

test('a pessoa recusa no app: volta access_denied e nenhum código nasce', async () => {
  const s = await sobe(); try { const { client_id } = await (await registra(s.base)).json(), k = pkce(); s.vivo();
    const { url } = await autoriza(s, client_id, k.d, [], false);
    assert.equal(url.searchParams.get('error'), 'access_denied'); assert.equal(url.searchParams.get('code'), null); assert.equal(url.searchParams.get('state'), 'xyz');
  } finally { await s.fim(); }
});

test('PKCE errado não troca o código, e o código queima no primeiro uso', async () => {
  const s = await sobe(); try { const { client_id } = await (await registra(s.base)).json(), k = pkce(); s.vivo();
    const { url } = await autoriza(s, client_id, k.d, ['starfork.ler']); const code = url.searchParams.get('code');
    const errado = await troca(s.base, { grant_type: 'authorization_code', code, code_verifier: pkce().v, client_id, redirect_uri: VOLTA }); assert.equal(errado.status, 400);
    const depois = await troca(s.base, { grant_type: 'authorization_code', code, code_verifier: k.v, client_id, redirect_uri: VOLTA }); assert.equal(depois.status, 400, 'mesmo com o verificador certo, o código já foi gasto');
  } finally { await s.fim(); }
});

test('acesso só de leitura: lê pela ponte, não enxerga agir, e cada chamada fica registrada', async () => {
  const s = await sobe(); try { const a = await entra(s, ['starfork.ler']);
    assert.equal(a.scope, 'starfork.ler'); assert.ok(a.access_token && a.refresh_token);
    const ini = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } })).json(); assert.equal(ini.result.protocolVersion, '2025-06-18');
    assert.equal((await mcp(s.base, a.access_token, { jsonrpc: '2.0', method: 'notifications/initialized' })).status, 202);
    const lista = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 2, method: 'tools/list' })).json();
    assert.deepEqual(lista.result.tools.map((t) => t.name), ['buscar', 'ver', 'perguntar_agente', 'relatar_problema']); assert.ok(!('escopo' in lista.result.tools[0]));
    s.setResponde((r) => 'LW-212 rodando · ' + r.args.o_que);
    const ver = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'ver', arguments: { o_que: 'geral' } } })).json();
    assert.equal(ver.result.content[0].text, 'LW-212 rodando · geral'); assert.equal(s.visto.at(-1).remoto, true);
    const agir = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'agir', arguments: { acao: 'encerrar', tarefas: ['LW-212'] } } })).json();
    assert.equal(agir.result.isError, true); assert.match(agir.result.content[0].text, /SÓ DE LEITURA/); assert.ok(!s.visto.some((r) => r.tool === 'agir'), 'o pedido de agir nem chega ao app');
    const log = linhas(join(s.dir, 'chamadas.jsonl')); assert.deepEqual(log.map((l) => [l.ferramenta, l.ok]), [['ver', true], ['agir', false]]); assert.equal(log[0].cliente, a.client_id);
    // o token em si nunca vai pro disco, e o arquivo é só do dono
    const bruto = readFileSync(join(s.dir, 'estado.json'), 'utf8'); assert.ok(!bruto.includes(a.access_token) && !bruto.includes(a.refresh_token));
    if (process.platform !== 'win32') assert.equal(statSync(join(s.dir, 'estado.json')).mode & 0o777, 0o600);
  } finally { await s.fim(); }
});

test('acesso com agir: a ação vai pra ponte marcada como remota', async () => {
  const s = await sobe(); try { const a = await entra(s, ['starfork.ler', 'starfork.agir']);
    const lista = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 1, method: 'tools/list' })).json(); assert.ok(lista.result.tools.some((t) => t.name === 'agir'));
    s.setResponde(() => 'A pessoa confirmou. Tarefa encerrada.');
    const r = await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'agir', arguments: { acao: 'encerrar', tarefas: ['LW-212'] } } })).json();
    assert.match(r.result.content[0].text, /confirmou/); assert.deepEqual(s.visto.at(-1).args, { acao: 'encerrar', tarefas: ['LW-212'] });
  } finally { await s.fim(); }
});

test('casos ruins: resposta vazia, app fechado, app que não responde e o relato manual entram na fila', async () => {
  const s = await sobe(); try { const a = await entra(s, ['starfork.ler']); const chama = async (name, args) => (await (await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name, arguments: args } })).json()).result.content[0].text;
    s.setResponde(() => ''); assert.equal(await chama('ver', { o_que: 'geral' }), '(sem conteúdo)');
    s.setResponde(() => undefined); s.vivo(); assert.match(await chama('buscar', { texto: 'frete' }), /ainda não respondeu/);
    const velho = new Date(Date.now() - 60000); utimesSync(join(s.c.ponte, 'vivo'), velho, velho);
    assert.match(await chama('ver', { o_que: 'geral' }), /não está aberto/);
    assert.match(await chama('relatar_problema', { o_que_pedi: 'como está a LW-212', o_que_veio: 'nada', o_que_esperava: 'o estado da tarefa' }), /Anotado/);
    const R = linhas(join(s.dir, 'casos-ruins.jsonl'));
    assert.deepEqual(R.map((x) => [x.origem, x.motivo || '']), [['automatico', 'vazia'], ['automatico', 'sem resposta do app'], ['automatico', 'sem resposta do app'], ['relato', '']]);
    assert.equal(R[3].esperava, 'o estado da tarefa'); assert.equal(R[0].ferramenta, 'ver');
  } finally { await s.fim(); }
});

test('renovação troca o par inteiro: o refresh antigo morre e o token novo funciona', async () => {
  const s = await sobe(); try { const a = await entra(s, ['starfork.ler']);
    const b = await (await troca(s.base, { grant_type: 'refresh_token', refresh_token: a.refresh_token, client_id: a.client_id })).json(); assert.ok(b.access_token && b.access_token !== a.access_token); assert.equal(b.scope, 'starfork.ler');
    assert.equal((await troca(s.base, { grant_type: 'refresh_token', refresh_token: a.refresh_token, client_id: a.client_id })).status, 400);
    assert.equal((await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 1, method: 'ping' })).status, 401, 'o token antigo sai junto');
    assert.equal((await mcp(s.base, b.access_token, { jsonrpc: '2.0', id: 1, method: 'ping' })).status, 200);
    assert.equal((await mcp(s.base, 'inventado', { jsonrpc: '2.0', id: 1, method: 'ping' })).status, 401);
  } finally { await s.fim(); }
});

test('token vencido não entra', async () => {
  let t = Date.now(); const s = await sobe({ agora: () => t }); try { const a = await entra(s, ['starfork.ler']);
    assert.equal((await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 1, method: 'ping' })).status, 200);
    t += 3601e3; assert.equal((await mcp(s.base, a.access_token, { jsonrpc: '2.0', id: 1, method: 'ping' })).status, 401);
  } finally { await s.fim(); }
});
