// Semeia os três projetos fictícios do e2e do painel: estados, atividade (um evento por minuto trabalhado), previsão
// salva, sessão de terminal ocupada e os arquivos de sub-agente que o Claude Code grava (subagents/agent-<id>.jsonl).
//   node semear.mjs <pasta do e2e> <pid vivo>                  → semeia tudo
//   node semear.mjs <pasta do e2e> <pid vivo> termina <id>      → faz o sub-agente <id> terminar (roteiro pede no meio)
import { DatabaseSync } from "node:sqlite";
import fs from "node:fs";
import path from "node:path";
const [E, VIVO, modo, alvo] = process.argv.slice(2);
const MIN = 60000, DIA = 86400000, agora = Date.now();
const enc = (cwd) => cwd.replace(/[^A-Za-z0-9]/g, "-");
const iso = (ms) => new Date(ms).toISOString();
const SID = "sessao-frete-0001";
const wtDe = (db, id) => db.prepare("SELECT worktree FROM task WHERE id=?").get(id).worktree;
const pastaSub = (wt) => path.join(E, "home", ".claude", "projects", enc(wt), SID, "subagents");
const linha = (o) => JSON.stringify({ isSidechain: true, ...o });
const usa = (ts, name, input) => linha({ type: "assistant", timestamp: iso(ts), message: { stop_reason: "tool_use", content: [{ type: "tool_use", id: "tu" + ts, name, input }] } });
const volta = (ts) => linha({ type: "user", timestamp: iso(ts), message: { content: [{ type: "tool_result", tool_use_id: "tu", content: "ok" }] } });
const fecha = (ts, texto) => linha({ type: "assistant", timestamp: iso(ts), message: { stop_reason: "end_turn", content: [{ type: "text", text: texto }] } });

if (modo === "termina") {
  const db = new DatabaseSync(path.join(E, "loja-api", ".cardume", "state.sqlite"));
  const f = path.join(pastaSub(wtDe(db, "frete")), `agent-${alvo}.jsonl`);
  fs.appendFileSync(f, "\n" + volta(Date.now() - 500) + "\n" + fecha(Date.now(), "Testes do frete: 14 passaram, nenhum falhou."));
  process.exit(0);
}

function abre(repo) {
  const db = new DatabaseSync(path.join(E, repo, ".cardume", "state.sqlite"));
  for (const sql of ["ALTER TABLE task ADD COLUMN closed_at INTEGER", "ALTER TABLE task ADD COLUMN flag TEXT",
    "CREATE TABLE IF NOT EXISTS estimate (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, created_at INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS term_session (task_id TEXT PRIMARY KEY, pid INTEGER, engine TEXT, busy INTEGER NOT NULL DEFAULT 0, session_id TEXT, started_at INTEGER, updated_at INTEGER, cli TEXT, waiting INTEGER)"]) { try { db.exec(sql); } catch { /* já existe */ } }
  return db;
}
// `mins` minutos de trabalho terminando em `fim`: um evento por minuto, com o texto do último passo por cima
function trabalho(db, id, mins, fim, ultimo) {
  const ins = db.prepare("INSERT INTO event(task_id,agent,role,ts,type,text) VALUES(?,?,?,?,?,?)");
  for (let k = mins; k >= 1; k--) ins.run(id, "Vega", "builder", fim - k * MIN, k % 3 ? "bash" : "edit", k === 1 ? ultimo : "passo " + (mins - k + 1));
}
const poe = (db, id, status, criada) => db.prepare("UPDATE task SET status=?, created_at=? WHERE id=?").run(status, criada, id);
const entrega = (db, id, quando, mins) => { poe(db, id, "merged", quando - 3 * 3600000); db.prepare("UPDATE task SET closed_at=? WHERE id=?").run(quando, id); trabalho(db, id, mins, quando, "integrada na main"); };
const previsao = (db, id, min) => db.prepare("INSERT OR REPLACE INTO estimate VALUES(?,?,?)").run(id, JSON.stringify({ v: 1, points: 8, total: { min, minLo: min * 0.7, minHi: min * 1.5, usd: 1.2, tok: 900000 } }), agora);

// ── loja-api (o projeto aberto): a tarefa do frete está no terminal com cinco sub-agentes
{
  const db = abre("loja-api");
  poe(db, "frete", "running", agora - 50 * MIN); trabalho(db, "frete", 22, agora, "rodando npm test -- frete"); previsao(db, "frete", 40);
  db.prepare("UPDATE task SET session_id=? WHERE id='frete'").run(SID);
  db.prepare("INSERT OR REPLACE INTO term_session(task_id,pid,engine,busy,session_id,started_at,updated_at,cli) VALUES('frete',?,?,1,?,?,?,'claude')").run(Number(VIVO), "claude", SID, agora - 50 * MIN, agora);
  poe(db, "csv", "needs-you", agora - 3 * 3600000); trabalho(db, "csv", 9, agora - 20 * MIN, "parou: precisa da sua decisão sobre o separador");
  poe(db, "rastreio", "review", agora - 5 * 3600000); trabalho(db, "rastreio", 31, agora - 70 * MIN, "pronta pra revisar");
  poe(db, "cupom", "queued", agora - 30 * MIN);
  entrega(db, "boleto", agora - 2 * 3600000, 18); entrega(db, "estoque", agora - 5 * 3600000, 26);
  entrega(db, "webhook", agora - DIA - 2 * 3600000, 34); entrega(db, "nota", agora - 3 * DIA, 41);
  const wt = wtDe(db, "frete"), sub = pastaSub(wt); fs.mkdirSync(sub, { recursive: true });
  fs.writeFileSync(path.join(path.dirname(sub) + ".jsonl"), JSON.stringify({ type: "user", timestamp: iso(agora - 50 * MIN), message: { role: "user", content: "Implemente o frete grátis" } }) + "\n");
  // [id, tipo, descrição, começou há (min), durou (min; 0 = ainda rodando), passos, último passo]
  const AG = [
    ["a1mapa", "Explore", "Mapear onde o frete é calculado", 14, 3, 9, ["Grep", { pattern: "calculaFrete" }], "O frete é calculado em 3 lugares: carrinho, checkout e pedido."],
    ["a2regra", "general-purpose", "Regra de frete grátis no carrinho", 13.5, 6, 21, ["Edit", { file_path: wt + "/src/carrinho/frete.ts" }], "Regra aplicada no carrinho, com o limite de R$ 200 em config."],
    ["a3check", "general-purpose", "Regra de frete grátis no checkout", 13, 8, 27, ["Edit", { file_path: wt + "/src/checkout/total.ts" }], "Checkout atualizado; total recalcula quando o frete zera."],
    ["a4teste", "general-purpose", "Testes do frete grátis", 7, 0, 12, ["Bash", { command: "npm test -- frete" }], ""],
    ["a5doc", "general-purpose", "Atualizar a documentação da API", 4, 0, 5, ["Write", { file_path: wt + "/docs/frete.md" }], ""],
  ];
  for (const [id, tipo, desc, ha, durou, passos, [ferr, inp], fim] of AG) {
    const t0 = agora - ha * MIN, t1 = durou ? t0 + durou * MIN : agora - 4000, L = [linha({ type: "user", timestamp: iso(t0), message: { role: "user", content: desc } })];
    for (let k = 1; k <= passos; k++) { const ts = t0 + Math.round((t1 - t0) * k / (passos + 1)); L.push(usa(ts, k === passos ? ferr : "Read", k === passos ? inp : { file_path: wt + "/src/arquivo" + k + ".ts" })); if (k < passos || durou) L.push(volta(ts + 300)); }
    if (durou) L.push(fecha(t1, fim));
    fs.writeFileSync(path.join(sub, `agent-${id}.jsonl`), L.join("\n"));
    fs.writeFileSync(path.join(sub, `agent-${id}.meta.json`), JSON.stringify({ agentType: tipo, description: desc, toolUseId: "tu-" + id, spawnDepth: 1 }));
  }
}
// ── loja-web: uma tarefa rodando sem previsão salva (vale a mediana das entregues do projeto)
{
  const db = abre("loja-web");
  poe(db, "carrinho", "running", agora - 25 * MIN); trabalho(db, "carrinho", 14, agora, "editando src/carrinho/Lista.tsx");
  db.prepare("UPDATE task SET busy_pid=?, busy_since=? WHERE id='carrinho'").run(Number(VIVO), agora - 25 * MIN);
  poe(db, "login", "review", agora - 6 * 3600000); trabalho(db, "login", 24, agora - 2 * 3600000, "pronta pra revisar");
  entrega(db, "busca", agora - 4 * 3600000, 20); entrega(db, "vitrine", agora - DIA - 3600000, 30); entrega(db, "rodape", agora - 2 * DIA, 12);
}
// ── painel-admin: quase parado — uma na fila, uma com erro, uma entrega (pouco histórico: sem previsão)
{
  const db = abre("painel-admin");
  poe(db, "relatorio", "queued", agora - 2 * 3600000);
  poe(db, "permissoes", "error", agora - 4 * 3600000); trabalho(db, "permissoes", 6, agora - 90 * MIN, "erro: a migração falhou");
  entrega(db, "grafico", agora - 2 * DIA - 3600000, 22);
}
