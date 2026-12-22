import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Orchestrator } from "./orchestrator.ts";
import type { AgentRole, TaskSpec } from "./types.ts";

// O orquestrador aplicando a tabela num papel: só os métodos que autoModel usa (store de mentira).
function cena(roles: AgentRole[], tabela: unknown, env: Record<string, string> = {}) {
  const dir = mkdtempSync(join(tmpdir(), "sf-modelos-orq-"));
  if (tabela) writeFileSync(join(dir, "tabela.json"), JSON.stringify(tabela));
  const antes = { d: process.env.STARFORK_MODELOS_DIR, a: process.env.STARFORK_MODELO_AUTO };
  process.env.STARFORK_MODELOS_DIR = dir; process.env.STARFORK_MODELO_AUTO = env.STARFORK_MODELO_AUTO ?? "1";
  const spec = { roles } as unknown as TaskSpec;
  const eventos: string[] = []; const patches: unknown[] = [];
  const fake = { freshSpec: () => spec, ws: { repo: "/r" }, store: { patchSpec: (_: string, p: unknown) => patches.push(p), addEvent: (_t: string, _a: string, kind: string, text: string) => eventos.push(`${kind}: ${text}`) } };
  const run = (r: AgentRole) => (Orchestrator.prototype as unknown as { autoModel: (this: unknown, id: string, s: TaskSpec, r: AgentRole) => void }).autoModel.call(fake, "t1", spec, r);
  const fim = () => { if (antes.d === undefined) delete process.env.STARFORK_MODELOS_DIR; else process.env.STARFORK_MODELOS_DIR = antes.d; if (antes.a === undefined) delete process.env.STARFORK_MODELO_AUTO; else process.env.STARFORK_MODELO_AUTO = antes.a; };
  return { spec, eventos, patches, run, fim };
}
const TAB = { v: 1, atualizadaEm: 1, porEtapa: { build: { model: "modelo-a", motivo: "melhor em código", fonte: "pesquisa" }, review: { model: "modelo-a", motivo: "igual", fonte: "pesquisa" }, security: { model: "modelo-b", motivo: "acha mais falhas", fonte: "pesquisa" } } };

test("orquestrador: etapa sem modelo escolhido ganha o da tabela, grava e avisa uma vez", () => {
  const b: AgentRole = { role: "builder", name: "Ana", engine: "claude" } as AgentRole;
  const c = cena([b], TAB);
  try {
    c.run(b);
    assert.deepEqual([b.model, b.modelBy], ["modelo-a", "auto"]);
    assert.equal(c.patches.length, 1);
    assert.deepEqual(c.eventos, ["modelo: modelo desta etapa (construir): modelo-a — escolha automática: melhor em código"]);
    c.run(b);
    assert.equal(c.eventos.length, 1, "mesma escolha de novo não repete aviso");
  } finally { c.fim(); }
});

test("orquestrador: modelo escolhido pela pessoa fica; sem tabela nada muda; desligado desfaz", () => {
  const manual: AgentRole = { role: "builder", name: "Ana", engine: "claude", model: "modelo-x" } as AgentRole;
  const c1 = cena([manual], TAB);
  try { c1.run(manual); assert.equal(manual.model, "modelo-x"); assert.equal(c1.eventos.length, 0); } finally { c1.fim(); }
  const livre: AgentRole = { role: "builder", name: "Ana", engine: "claude" } as AgentRole;
  const c2 = cena([livre], null);
  try { c2.run(livre); assert.equal(livre.model, undefined); assert.equal(c2.eventos.length, 0); } finally { c2.fim(); }
  const auto: AgentRole = { role: "builder", name: "Ana", engine: "claude", model: "modelo-a", modelBy: "auto", modelWhy: "x" } as AgentRole;
  const c3 = cena([auto], TAB, { STARFORK_MODELO_AUTO: "0" });
  try { c3.run(auto); assert.deepEqual([auto.model, auto.modelBy], [undefined, undefined]); assert.match(c3.eventos[0], /desligada nesta execução — Ana volta pro modelo padrão/); } finally { c3.fim(); }
});

test("orquestrador: quem revisa nunca cai no mesmo modelo de quem constrói", () => {
  const b: AgentRole = { role: "builder", name: "Ana", engine: "claude", model: "modelo-a", modelBy: "auto" } as AgentRole;
  const r: AgentRole = { role: "reviewer", name: "Rui", engine: "claude" } as AgentRole;
  const c = cena([b, r], TAB);
  try { c.run(r); assert.equal(r.model, undefined); assert.equal(c.eventos.length, 0); } finally { c.fim(); }
  const s: AgentRole = { role: "security", name: "Sara", engine: "claude" } as AgentRole;
  const c2 = cena([b, s], TAB);
  try { c2.run(s); assert.equal(s.model, "modelo-b"); assert.match(c2.eventos[0], /modelo desta etapa \(segurança\): modelo-b/); } finally { c2.fim(); }
});
