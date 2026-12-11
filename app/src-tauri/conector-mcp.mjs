#!/usr/bin/env node
// CONECTOR MCP do Starfork (HTTP "streamable", sem dependências). É o que permite controlar o Starfork a partir do Claude
// (conector personalizado). Diferente do comando-mcp.mjs (stdio, só pro agente do próprio app), este fala HTTP e por isso
// tem as travas que o outro não precisa:
//   · escuta SÓ em 127.0.0.1 (quem expõe pra fora é um túnel que a pessoa liga de propósito — este arquivo não abre nada);
//   · OAuth 2.1 com PKCE de UM usuário: o acesso só nasce quando a pessoa APROVA dentro do Starfork (cartão na tela);
//   · LER e AGIR são ferramentas e escopos separados: um acesso "só ler" não enxerga a ferramenta agir;
//   · cada chamada fica registrada (chamadas.jsonl) e toda resposta vazia/errada entra na fila de casos ruins.
// As ferramentas viram pedidos numa PONTE própria (uma pasta): o app executa com as MESMAS funções das telas.
import { createServer } from "node:http";
import { writeFileSync, readFileSync, existsSync, renameSync, unlinkSync, mkdirSync, appendFileSync, statSync, chmodSync } from "node:fs";
import { join } from "node:path";
import { randomBytes, createHash, timingSafeEqual } from "node:crypto";
import { pathToFileURL } from "node:url";

export const ESCOPOS = ["starfork.ler", "starfork.agir"];
export const PROTOCOLOS = ["2025-06-18", "2025-03-26", "2024-11-05"];
/** Pra onde o Claude manda a pessoa de volta depois do "sim". Nada fora desta lista vira cliente. */
export function redirectOk(u) {
  let x; try { x = new URL(String(u)); } catch (_) { return false; }
  if (x.hash || x.username || x.password) return false;
  if (x.protocol === "https:") return (x.host === "claude.ai" || x.host === "claude.com") && x.pathname === "/api/mcp/auth_callback" && !x.search;
  // Claude Code no próprio Mac (RFC 8252: volta por loopback, a porta varia)
  return x.protocol === "http:" && (x.hostname === "127.0.0.1" || x.hostname === "localhost");
}
const VER = ["pendencias", "geral", "tarefa", "issue", "fila_issues", "epicos", "epico", "plano", "provas", "arquivos", "pr_ci", "porque_parou", "o_que_foi_feito", "links", "time", "entregas", "uso", "prontas_pra_aprovar", "conflitos", "esperando_voce", "memoria", "aprendizados", "skills"];
export function ferramentas(acoes) {
  const nomes = [...String(acoes || "").matchAll(/^- ([a-z_]+):/gm)].map((m) => m[1]);
  const ler = { readOnlyHint: true, destructiveHint: false, openWorldHint: false };
  return [
    { name: "buscar", escopo: "starfork.ler", annotations: { title: "Buscar no Starfork", ...ler }, description: "Procura por SENTIDO em tarefas (abertas e encerradas), issues do painel e cartões do time do Starfork. Use quando a pessoa descrever algo sem dar o código. Devolve os mais parecidos com código, título, situação e um trecho.",
      inputSchema: { type: "object", properties: { texto: { type: "string", description: "o que procurar, com as palavras da pessoa" } }, required: ["texto"] } },
    { name: "ver", escopo: "starfork.ler", annotations: { title: "Ver no Starfork", ...ler }, description: "Lê o estado REAL de algo no Starfork e devolve em texto. o_que: geral (todas as tarefas abertas) | tarefa (estado completo) | pr_ci (PR, checagens e revisão da tarefa) | esperando_voce | prontas_pra_aprovar | porque_parou | o_que_foi_feito | arquivos | provas | plano | pendencias | issue | fila_issues | epicos | epico | links | time | entregas | uso | conflitos | memoria | aprendizados | skills. alvo = código da tarefa/issue ou nome do épico/pessoa.",
      inputSchema: { type: "object", properties: { o_que: { type: "string", enum: VER }, alvo: { type: "string" }, periodo: { type: "string", description: "hoje | ontem | esta semana | semana passada | este mês (pra entregas e uso)" } }, required: ["o_que"] } },
    { name: "perguntar_agente", escopo: "starfork.ler", annotations: { title: "Perguntar ao agente da tarefa", ...ler }, description: "Pergunta ao porta-voz de uma tarefa (lê a sessão e o código da branch sem interromper quem trabalha) e devolve a resposta. Leva de 20 s a alguns minutos e gasta IA da pessoa.",
      inputSchema: { type: "object", properties: { tarefa: { type: "string", description: "código da tarefa" }, pergunta: { type: "string" } }, required: ["tarefa", "pergunta"] } },
    { name: "agir", escopo: "starfork.agir", annotations: { title: "Agir no Starfork", readOnlyHint: false, destructiveHint: true, openWorldHint: true }, description: "Executa UMA ação no Starfork e devolve o que aconteceu de verdade. Ações:\n" + (acoes || "(o Starfork ainda não informou as ações: abra o app)") + "\nAções sem volta fácil pedem a confirmação da pessoa NA TELA do Starfork antes de rodar: se ela recusar ou não responder, o resultado diz isso e você NÃO insiste.",
      inputSchema: { type: "object", properties: { acao: nomes.length ? { type: "string", enum: nomes } : { type: "string" }, tarefas: { type: "array", items: { type: "string" } }, alvo: { type: "string" }, texto: { type: "string" }, titulo: { type: "string" }, requisitos: { type: "array", items: { type: "string" } }, detalhe: { type: "string" }, projeto: { type: "string" } }, required: ["acao"] } },
    { name: "relatar_problema", escopo: "starfork.ler", annotations: { title: "Relatar resposta ruim do Starfork", readOnlyHint: false, destructiveHint: false, openWorldHint: false }, description: "Registra que uma resposta do Starfork veio ERRADA, vazia ou confusa, pra ser corrigida depois. Use sempre que o que voltou não bate com o que a pessoa esperava. Não muda nada no Starfork: só anota o caso.",
      inputSchema: { type: "object", properties: { o_que_pedi: { type: "string" }, o_que_veio: { type: "string" }, o_que_esperava: { type: "string" } }, required: ["o_que_pedi", "o_que_veio"] } },
  ];
}
/** Resposta que não serve: vazia, sem conteúdo, o app calado ou erro. Vai pra fila de casos ruins. */
export function respostaRuim(t) {
  const s = String(t == null ? "" : t).trim();
  if (!s || s === "(sem conteúdo)") return "vazia";
  if (/^O Starfork (não está aberto|ainda não respondeu)/.test(s)) return "sem resposta do app";
  if (/^(resposta ilegível do app|Erro ao executar|Não sei ver )/.test(s) || /não mostrou nenhum resultado/.test(s)) return "erro";
  return "";
}
const sha = (s) => createHash("sha256").update(String(s)).digest("hex");
const b64u = (b) => Buffer.from(b).toString("base64url");
const igual = (a, b) => { const x = Buffer.from(String(a)), y = Buffer.from(String(b)); return x.length === y.length && timingSafeEqual(x, y); };
const esc = (s) => String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Cria o conector. opts: dir (pasta dele), porta, base (endereço público https, quando houver túnel), acoes, agora (teste). */
export function criaConector(opts) {
  const dir = opts.dir, ponte = join(dir, "ponte"), agora = opts.agora || (() => Date.now());
  mkdirSync(ponte, { recursive: true });
  const fEstado = join(dir, "estado.json"), fLog = join(dir, "chamadas.jsonl"), fRuins = join(dir, "casos-ruins.jsonl");
  const esperaMs = opts.esperaMs || 200000, vivoMs = opts.vivoMs || 15000;
  let porta = opts.porta || 0, base = String(opts.base || "").replace(/\/+$/, "");
  // estado em disco (0600): clientes registrados e os acessos (só o HASH dos tokens — o token em si nunca é gravado)
  let E = { clientes: {}, acessos: [] };
  try { const j = JSON.parse(readFileSync(fEstado, "utf8")); if (j && typeof j === "object") E = { clientes: j.clientes || {}, acessos: Array.isArray(j.acessos) ? j.acessos : [] }; } catch (_) { }
  const salva = () => { const tmp = fEstado + ".tmp"; writeFileSync(tmp, JSON.stringify(E), { mode: 0o600 }); renameSync(tmp, fEstado); try { chmodSync(fEstado, 0o600); } catch (_) { } };
  const pedidos = new Map(), codigos = new Map(), ritmo = [];
  const linha = (f, o) => { try { try { if (statSync(f).size > 2 * 1024 * 1024) renameSync(f, f + ".1"); } catch (_) { } appendFileSync(f, JSON.stringify(o) + "\n", { mode: 0o600 }); } catch (_) { } };
  const raiz = () => base || "http://127.0.0.1:" + porta;
  const freio = () => { const t = agora(); while (ritmo.length && t - ritmo[0] > 60000) ritmo.shift(); if (ritmo.length >= 20) return false; ritmo.push(t); return true; };
  const appVivo = () => { try { return agora() - statSync(join(ponte, "vivo")).mtimeMs < vivoMs; } catch (_) { return false; } };
  const acoes = () => { try { return readFileSync(join(dir, "acoes.txt"), "utf8"); } catch (_) { return opts.acoes || ""; } };

  async function naPonte(tool, args) {
    if (!appVivo()) return "O Starfork não está aberto no Mac da pessoa (ou o conector está desligado nos Ajustes). Nada foi feito. Diga isso em vez de supor o resultado.";
    const id = agora().toString(36) + "-" + randomBytes(4).toString("hex"), tmp = join(ponte, id + ".tmp"), req = join(ponte, id + ".req.json"), res = join(ponte, id + ".res.json");
    writeFileSync(tmp, JSON.stringify({ id, tool, args, at: agora(), remoto: true })); renameSync(tmp, req);
    const teto = Date.now() + esperaMs;
    while (Date.now() < teto) {
      if (existsSync(res)) { let t = ""; try { t = JSON.parse(readFileSync(res, "utf8")).texto || ""; } catch (e) { t = "resposta ilegível do app: " + e.message; } try { unlinkSync(res); } catch (_) { } return t || "(sem conteúdo)"; }
      await sleep(120);
    }
    try { unlinkSync(req); } catch (_) { } // se o app ainda não pegou, o pedido morre aqui; se já pegou, ele termina e a resposta é descartada
    return "O Starfork ainda não respondeu (pode estar esperando a confirmação da pessoa na tela do app). Nada está confirmado: confira com a ferramenta ver antes de afirmar qualquer coisa.";
  }

  function acessoDe(req) {
    const h = String(req.headers.authorization || ""), m = /^Bearer\s+(\S+)$/i.exec(h); if (!m) return null;
    const k = sha(m[1]), a = E.acessos.find((x) => igual(x.token, k)); if (!a || a.ate < agora()) return null; return a;
  }
  function novoAcesso(cliente, escopos, familia) {
    const token = b64u(randomBytes(32)), refresh = b64u(randomBytes(32));
    E.acessos = E.acessos.filter((x) => x.refAte > agora()).slice(-9);
    E.acessos.push({ familia: familia || b64u(randomBytes(8)), cliente, escopos, token: sha(token), ate: agora() + 3600e3, refresh: sha(refresh), refAte: agora() + 30 * 864e5, criado: agora() }); salva();
    return { access_token: token, token_type: "Bearer", expires_in: 3600, refresh_token: refresh, scope: escopos.join(" ") };
  }

  const json = (res, st, o, h) => { const b = JSON.stringify(o); res.writeHead(st, { "content-type": "application/json", "cache-control": "no-store", ...(h || {}) }); res.end(b); };
  const pagina = (res, st, titulo, corpo, refresh) => { res.writeHead(st, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'", "x-frame-options": "DENY", "referrer-policy": "no-referrer" });
    res.end(`<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">${refresh ? `<meta http-equiv="refresh" content="2;url=${esc(refresh)}">` : ""}<title>${esc(titulo)}</title><style>body{font:16px/1.5 system-ui,sans-serif;max-width:32rem;margin:15vh auto;padding:0 1.25rem;color:#1c1c1c;background:#fafaf7}@media (prefers-color-scheme:dark){body{color:#eee;background:#141614}}h1{font-size:1.25rem}</style><h1>${esc(titulo)}</h1>${corpo}`); };
  const corpoDe = (req, max) => new Promise((ok, no) => { let n = 0; const ps = []; req.on("data", (d) => { n += d.length; if (n > max) { no(new Error("grande demais")); req.destroy(); } else ps.push(d); }); req.on("end", () => ok(Buffer.concat(ps).toString("utf8"))); req.on("error", no); });
  /** Só atende quem chegou pelo endereço certo (trava contra "DNS rebinding": uma página qualquer apontando pro 127.0.0.1). */
  function hostOk(req) { const h = String(req.headers.host || "").toLowerCase(); const ok = new Set(["127.0.0.1:" + porta, "localhost:" + porta]); if (base) { try { ok.add(new URL(base).host.toLowerCase()); } catch (_) { } } return ok.has(h); }
  function origemOk(req) { const o = req.headers.origin; if (!o) return true; const ok = new Set(["https://claude.ai", "https://claude.com", "http://127.0.0.1:" + porta, "http://localhost:" + porta]); if (base) { try { ok.add(new URL(base).origin); } catch (_) { } } return ok.has(String(o)); }

  async function rpc(m, acesso) {
    const { id, method, params } = m || {};
    if (method === "initialize") { const pv = params && params.protocolVersion; return { jsonrpc: "2.0", id, result: { protocolVersion: PROTOCOLOS.includes(pv) ? pv : PROTOCOLOS[0], capabilities: { tools: {} }, serverInfo: { name: "starfork", title: "Starfork", version: "1.0.0" }, instructions: "Controla o Starfork no Mac da pessoa: buscar e ver leem; agir executa (ações sem volta pedem o sim dela na tela do app). Se uma resposta vier errada ou vazia, registre com relatar_problema." } }; }
    if (method === "ping") return { jsonrpc: "2.0", id, result: {} };
    const T = ferramentas(acoes()).filter((t) => acesso.escopos.includes(t.escopo));
    if (method === "tools/list") return { jsonrpc: "2.0", id, result: { tools: T.map(({ escopo, ...t }) => t) } };
    if (method === "tools/call") {
      const nome = params && params.name, args = (params && params.arguments) || {}, t0 = Date.now(), t = T.find((x) => x.name === nome);
      const fim = (texto, erro) => { const ruim = erro ? "recusada" : respostaRuim(texto);
        linha(fLog, { at: agora(), cliente: acesso.cliente, ferramenta: nome, args: JSON.stringify(args).slice(0, 600), ms: Date.now() - t0, ok: !ruim, tamanho: String(texto).length });
        if (ruim && !erro && nome !== "relatar_problema") linha(fRuins, { at: agora(), origem: "automatico", motivo: ruim, ferramenta: nome, args, veio: String(texto).slice(0, 2000) });
        return { jsonrpc: "2.0", id, result: { content: [{ type: "text", text: String(texto).slice(0, 24000) }], ...(erro ? { isError: true } : {}) } }; };
      if (!t) return fim(ferramentas("").some((x) => x.name === nome) ? "Este acesso é SÓ DE LEITURA: a pessoa não liberou agir. Pra agir, ela precisa conectar de novo e aprovar “ler e agir” no Starfork." : "ferramenta desconhecida: " + nome, true);
      if (nome === "relatar_problema") { linha(fRuins, { at: agora(), origem: "relato", pedi: String(args.o_que_pedi || "").slice(0, 2000), veio: String(args.o_que_veio || "").slice(0, 4000), esperava: String(args.o_que_esperava || "").slice(0, 2000) }); return fim("Anotado na fila de casos ruins do Starfork. Diga à pessoa que o caso ficou registrado pra correção."); }
      return fim(await naPonte(nome, args));
    }
    if (id === undefined) return null;
    return { jsonrpc: "2.0", id, error: { code: -32601, message: "método não suportado: " + method } };
  }

  async function atende(req, res) {
    const u = new URL(req.url, "http://x"), p = u.pathname;
    if (!hostOk(req)) return json(res, 403, { error: "host não permitido" });
    if (!origemOk(req)) return json(res, 403, { error: "origem não permitida" });
    if (req.method === "GET" && (p === "/.well-known/oauth-protected-resource" || p === "/.well-known/oauth-protected-resource/mcp")) return json(res, 200, { resource: raiz() + "/mcp", authorization_servers: [raiz()], scopes_supported: ESCOPOS, bearer_methods_supported: ["header"], resource_name: "Starfork" });
    if (req.method === "GET" && p === "/.well-known/oauth-authorization-server") return json(res, 200, { issuer: raiz(), authorization_endpoint: raiz() + "/authorize", token_endpoint: raiz() + "/token", registration_endpoint: raiz() + "/register", response_types_supported: ["code"], grant_types_supported: ["authorization_code", "refresh_token"], code_challenge_methods_supported: ["S256"], token_endpoint_auth_methods_supported: ["none"], scopes_supported: ESCOPOS });
    if (req.method === "POST" && p === "/register") {
      if (!freio()) return json(res, 429, { error: "too_many_requests" });
      let b; try { b = JSON.parse(await corpoDe(req, 16384)); } catch (_) { return json(res, 400, { error: "invalid_client_metadata" }); }
      const rs = Array.isArray(b && b.redirect_uris) ? b.redirect_uris.map(String) : [];
      if (!rs.length || rs.length > 5 || !rs.every(redirectOk)) return json(res, 400, { error: "invalid_redirect_uri", error_description: "só o endereço de retorno do Claude é aceito" });
      const ids = Object.keys(E.clientes); if (ids.length >= 20) { const usados = new Set(E.acessos.map((a) => a.cliente)); for (const k of ids) { if (!usados.has(k)) { delete E.clientes[k]; if (Object.keys(E.clientes).length < 20) break; } } }
      if (Object.keys(E.clientes).length >= 20) return json(res, 429, { error: "too_many_clients" });
      const client_id = "sf-" + b64u(randomBytes(12)); E.clientes[client_id] = { nome: String((b && b.client_name) || "Claude").slice(0, 80), redirects: rs, criado: agora() }; salva();
      return json(res, 201, { client_id, client_name: E.clientes[client_id].nome, redirect_uris: rs, grant_types: ["authorization_code", "refresh_token"], response_types: ["code"], token_endpoint_auth_method: "none" });
    }
    if (req.method === "GET" && p === "/authorize") {
      if (!freio()) return pagina(res, 429, "Muitas tentativas", "<p>Espere um minuto e tente de novo.</p>");
      const q = u.searchParams, c = E.clientes[q.get("client_id")], ru = q.get("redirect_uri") || "";
      if (!c || !c.redirects.includes(ru)) return pagina(res, 400, "Pedido inválido", "<p>Este pedido de acesso não veio de um Claude registrado. Nada foi liberado.</p>");
      const volta = (e) => { const x = new URL(ru); x.searchParams.set("error", e); if (q.get("state")) x.searchParams.set("state", q.get("state")); res.writeHead(302, { location: x.href, "cache-control": "no-store" }); res.end(); };
      if (q.get("response_type") !== "code") return volta("unsupported_response_type");
      if (q.get("code_challenge_method") !== "S256" || !/^[A-Za-z0-9_-]{43,128}$/.test(q.get("code_challenge") || "")) return volta("invalid_request");
      for (const [k, v] of pedidos) if (agora() - v.at > 5 * 60000) pedidos.delete(k);
      if (pedidos.size >= 3) return pagina(res, 429, "Já existe um pedido esperando", "<p>Abra o Starfork e responda ao pedido de acesso que está na tela.</p>");
      if (!appVivo()) return pagina(res, 503, "Abra o Starfork", "<p>O Starfork precisa estar aberto no seu Mac, com o conector ligado nos Ajustes, pra aprovar este acesso. Abra o app e tente conectar de novo.</p>");
      const pedidoEsc = (q.get("scope") || "").split(/\s+/).filter((s) => ESCOPOS.includes(s));
      const id = b64u(randomBytes(18)), visto = b64u(randomBytes(3)).toUpperCase().replace(/[^A-Z0-9]/g, "X").slice(0, 4);
      pedidos.set(id, { at: agora(), cliente: q.get("client_id"), ru, state: q.get("state") || "", desafio: q.get("code_challenge"), visto });
      const tmp = join(ponte, id + ".tmp"); writeFileSync(tmp, JSON.stringify({ id, cliente: c.nome, retorno: new URL(ru).host, pediu: pedidoEsc.length ? pedidoEsc : ESCOPOS, visto, at: agora() })); renameSync(tmp, join(ponte, id + ".auth.json"));
      res.writeHead(302, { location: "/authorize/segue?id=" + id, "cache-control": "no-store" }); return res.end();
    }
    if (req.method === "GET" && p === "/authorize/segue") {
      const id = u.searchParams.get("id") || "", pd = pedidos.get(id);
      if (!pd || agora() - pd.at > 5 * 60000) { pedidos.delete(id); try { unlinkSync(join(ponte, id.replace(/[^A-Za-z0-9_-]/g, "") + ".auth.json")); } catch (_) { } return pagina(res, 410, "Pedido expirado", "<p>Este pedido de acesso passou do tempo. Volte ao Claude e conecte de novo.</p>"); }
      const fOk = join(ponte, id + ".authok.json");
      if (!existsSync(fOk)) return pagina(res, 200, "Aprove no Starfork", `<p>Abra o <b>Starfork</b> no seu Mac: há um pedido de acesso do Claude esperando o seu sim.</p><p>Confira se o código mostrado lá é <b>${esc(pd.visto)}</b>.</p><p>Esta página segue sozinha depois que você responder.</p>`, "/authorize/segue?id=" + id);
      let d = {}; try { d = JSON.parse(readFileSync(fOk, "utf8")); } catch (_) { } try { unlinkSync(fOk); } catch (_) { } pedidos.delete(id);
      const x = new URL(pd.ru); if (pd.state) x.searchParams.set("state", pd.state);
      const esc2 = (Array.isArray(d.escopos) ? d.escopos : []).filter((s) => ESCOPOS.includes(s));
      if (d.ok !== true || !esc2.includes("starfork.ler")) { x.searchParams.set("error", "access_denied"); }
      else { const code = b64u(randomBytes(24)); codigos.set(sha(code), { at: agora(), cliente: pd.cliente, ru: pd.ru, desafio: pd.desafio, escopos: esc2 }); x.searchParams.set("code", code); }
      res.writeHead(302, { location: x.href, "cache-control": "no-store" }); return res.end();
    }
    if (req.method === "POST" && p === "/token") {
      let f; try { f = new URLSearchParams(await corpoDe(req, 16384)); } catch (_) { return json(res, 400, { error: "invalid_request" }); }
      const tipo = f.get("grant_type");
      if (tipo === "authorization_code") {
        const k = sha(f.get("code") || ""), c = codigos.get(k); codigos.delete(k); // uso único, mesmo se o resto falhar
        if (!c || agora() - c.at > 60000 || c.cliente !== f.get("client_id") || c.ru !== f.get("redirect_uri")) return json(res, 400, { error: "invalid_grant" });
        if (!igual(b64u(createHash("sha256").update(String(f.get("code_verifier") || "")).digest()), c.desafio)) return json(res, 400, { error: "invalid_grant", error_description: "PKCE não confere" });
        return json(res, 200, novoAcesso(c.cliente, c.escopos));
      }
      if (tipo === "refresh_token") {
        const k = sha(f.get("refresh_token") || ""), i = E.acessos.findIndex((x) => igual(x.refresh, k));
        if (i < 0 || E.acessos[i].refAte < agora() || E.acessos[i].cliente !== f.get("client_id")) return json(res, 400, { error: "invalid_grant" });
        const [a] = E.acessos.splice(i, 1); return json(res, 200, novoAcesso(a.cliente, a.escopos, a.familia)); // rotação: o refresh antigo morre
      }
      return json(res, 400, { error: "unsupported_grant_type" });
    }
    if (p === "/mcp") {
      if (req.method !== "POST") { res.writeHead(405, { allow: "POST" }); return res.end(); }
      const acesso = acessoDe(req);
      if (!acesso) return json(res, 401, { error: "invalid_token" }, { "www-authenticate": `Bearer resource_metadata="${raiz()}/.well-known/oauth-protected-resource"` });
      let m; try { m = JSON.parse(await corpoDe(req, 262144)); } catch (_) { return json(res, 400, { jsonrpc: "2.0", id: null, error: { code: -32700, message: "JSON inválido" } }); }
      if (Array.isArray(m)) return json(res, 400, { jsonrpc: "2.0", id: null, error: { code: -32600, message: "uma mensagem por vez" } });
      const r = await rpc(m, acesso); if (!r) { res.writeHead(202); return res.end(); }
      return json(res, 200, r);
    }
    json(res, 404, { error: "não existe" });
  }

  const server = createServer((req, res) => { atende(req, res).catch((e) => { try { json(res, /grande demais/.test(String(e && e.message)) ? 413 : 500, { error: "erro interno" }); } catch (_) { } }); });
  return {
    server, ponte,
    /** Escuta SÓ em 127.0.0.1 — nunca em todas as interfaces. */
    ouvir: () => new Promise((ok, no) => { server.once("error", no); server.listen(porta, "127.0.0.1", () => { porta = server.address().port; ok(porta); }); }),
    fechar: () => new Promise((ok) => server.close(() => ok())),
    get porta() { return porta; },
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const dir = process.env.STARFORK_CONECTOR_DIR; if (!dir) { console.error("STARFORK_CONECTOR_DIR não definido"); process.exit(2); }
  const c = criaConector({ dir, porta: +process.env.STARFORK_CONECTOR_PORTA || 47600, base: process.env.STARFORK_CONECTOR_BASE || "" });
  c.ouvir().then((p) => console.log("conector MCP do Starfork em http://127.0.0.1:" + p + "/mcp"), (e) => { console.error("não consegui abrir a porta: " + e.message); process.exit(1); });
  process.on("SIGTERM", () => process.exit(0));
  if (process.env.STARFORK_CONECTOR_PAI) setInterval(() => { try { process.kill(+process.env.STARFORK_CONECTOR_PAI, 0); } catch (_) { process.exit(0); } }, 3000).unref?.(); // o app fechou: o conector sai junto
}
