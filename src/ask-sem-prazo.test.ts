// Revisão da interface (11/12): "ele fecha as sessões de chat se eu demoro pra responder".
// No chat headless a pergunta do agente expirava em 20 min ("(sem resposta — inatividade)") e o turno acabava sozinho:
// 58 vezes no uso real. Agora a pergunta espera a pessoa o tempo que for e ela é avisada de novo.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");

test("conversa e etapa extra: a pergunta ao humano não tem mais prazo", () => {
  const orq = read("./orchestrator.ts");
  assert.ok(!/askTimeoutMin: 20/.test(orq), "o prazo de 20 min saiu");
  assert.equal((orq.match(/dbFile: this\.ws\.dbFile, askTimeoutMin: 0,/g) ?? []).length, 2, "chat e etapa extra esperam pra sempre");
  assert.match(orq, /askTimeoutMin: 1 \}/, "a amostra (sem ninguém pra responder) continua com prazo curto");
});

test("quem demora é avisado de novo, em vez de perder a pergunta", () => {
  const tools = read("./mcp/tools.ts");
  assert.match(tools, /export const ASK_LEMBRETES_MIN = \[10, 60\];/);
  assert.match(tools, /if \(lembrete < ASK_LEMBRETES_MIN\.length && Date\.now\(\) - desde >= ASK_LEMBRETES_MIN\[lembrete\] \* 60 \* 1000\)/);
  assert.match(tools, /ainda espera a sua resposta/);
});
