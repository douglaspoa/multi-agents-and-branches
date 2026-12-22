import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { aplicar, autoDesligadoPor, escolher, etapaDe, fraseEscolha, lerMedidas, lerTabela, normModel, placar, registrar, tabelaDe, vencedoresMedidos, type Medida, type Tabela } from "./model-choice.ts";

const TAB: Tabela = { v: 1, atualizadaEm: 1, porEtapa: {
  build: { model: "modelo-a", motivo: "melhor em código nas suas tarefas", fonte: "medido", amostras: 12 },
  security: { model: "modelo-b", motivo: "achou mais falhas na pesquisa", fonte: "pesquisa" },
} };

test("modelo por etapa: papel → etapa e id comparável", () => {
  assert.equal(etapaDe("builder"), "build"); assert.equal(etapaDe("security"), "security"); assert.equal(etapaDe("reviewer"), "review");
  assert.equal(etapaDe("planner"), "plan"); assert.equal(etapaDe("investigator"), "plan"); assert.equal(etapaDe("outro"), ""); assert.equal(etapaDe(undefined), "");
  assert.equal(normModel("Modelo-A[1m]"), "modelo-a"); assert.equal(normModel(" opus "), "opus");
  assert.equal(normModel("rm -rf /"), ""); assert.equal(normModel(""), ""); assert.equal(normModel(null), "");
});

test("modelo por etapa: o automático só entra onde a pessoa não escolheu", () => {
  assert.deepEqual(escolher({ role: "builder", engine: "claude" }, TAB), { model: "modelo-a", motivo: "melhor em código nas suas tarefas", etapa: "build", fonte: "medido" });
  assert.equal(escolher({ role: "builder", engine: "claude", model: "modelo-x" }, TAB), null, "modelo escolhido pela pessoa manda");
  assert.equal(escolher({ role: "builder", engine: "claude", model: "modelo-x", modelBy: "auto" }, TAB)?.model, "modelo-a", "o que o automático pôs ele pode atualizar");
  assert.equal(escolher({ role: "builder", engine: "codex" }, TAB), null, "outro motor não troca sozinho");
  assert.equal(escolher({ role: "reviewer", engine: "claude" }, TAB), null, "etapa sem linha na tabela");
  assert.equal(escolher({ role: "builder", engine: "claude" }, null), null, "sem pesquisa ainda, nada muda");
  assert.equal(escolher({ role: "builder", engine: "claude" }, TAB, "desligada em Ajustes"), null);
});

test("modelo por etapa: aplicar marca o papel e desligar desfaz", () => {
  const r: { role: string; engine: string; model?: string; modelBy?: string; modelWhy?: string } = { role: "security", engine: "claude" };
  const a = aplicar(r, TAB);
  assert.equal(a.mudou, true); assert.deepEqual([r.model, r.modelBy, r.modelWhy], ["modelo-b", "auto", "achou mais falhas na pesquisa"]);
  assert.match(fraseEscolha(a.decisao!), /segurança\): modelo-b — escolha automática: achou mais falhas/);
  assert.equal(aplicar(r, TAB).mudou, false, "de novo: nada a avisar");
  const off = aplicar(r, TAB, "desligada pela organização");
  assert.equal(off.mudou, true); assert.deepEqual([r.model, r.modelBy, r.modelWhy], [undefined, undefined, undefined]);
  const manual = { role: "security", engine: "claude", model: "modelo-x" };
  assert.equal(aplicar(manual, TAB, "desligada em Ajustes").mudou, false); assert.equal(manual.model, "modelo-x", "o da pessoa nunca é mexido");
});

test("modelo por etapa: quem desligou", () => {
  assert.equal(autoDesligadoPor({}, {}), "");
  assert.equal(autoDesligadoPor({}, { modeloAuto: "off" }), "desligada em Ajustes");
  assert.equal(autoDesligadoPor({}, { modeloAuto: false }), "desligada em Ajustes");
  assert.equal(autoDesligadoPor({}, { modeloAutoOrg: "off", modeloAuto: "on" }), "desligada pela organização");
  assert.equal(autoDesligadoPor({ STARFORK_MODELO_AUTO: "1" }, { modeloAuto: "off" }), "");
  assert.equal(autoDesligadoPor({ STARFORK_MODELO_AUTO: "0" }, {}), "desligada nesta execução");
});

test("modelo por etapa: tabela vinda de fora é limpa", () => {
  const t = tabelaDe({ atualizadaEm: 5, resumo: "ok", porEtapa: { build: { model: "modelo-a[1m]", motivo: "  bom   em código ", fonte: "medido", amostras: 9.4 }, review: { model: "x y; rm", motivo: "ruim" }, voar: { model: "modelo-z" }, plan: { model: "modelo-p" } }, modelos: [{ id: "modelo-a", novo: true }, "modelo-b", { id: "$(x)" }] })!;
  assert.deepEqual(t.porEtapa.build, { model: "modelo-a", motivo: "bom em código", fonte: "medido", amostras: 9 });
  assert.deepEqual(t.porEtapa.plan, { model: "modelo-p", motivo: "indicado pela pesquisa", fonte: "pesquisa" });
  assert.equal(t.porEtapa.review, undefined); assert.deepEqual(Object.keys(t.porEtapa).sort(), ["build", "plan"]);
  assert.deepEqual(t.modelos, [{ id: "modelo-a", novo: true }, { id: "modelo-b" }]);
  assert.equal(tabelaDe(null), null); assert.equal(tabelaDe("x"), null);
  const d = mkdtempSync(join(tmpdir(), "sf-modelos-"));
  assert.equal(lerTabela(d), null);
  writeFileSync(join(d, "tabela.json"), JSON.stringify(TAB));
  assert.equal(lerTabela(d)?.porEtapa.build?.model, "modelo-a");
});

test("modelo por etapa: medidas, placar e vencedor só com comparação de verdade", () => {
  const d = mkdtempSync(join(tmpdir(), "sf-modelos-"));
  assert.equal(registrar({ etapa: "build", model: "", resultado: "aprovado" }, d), false, "sem modelo conhecido não mede");
  assert.equal(registrar({ etapa: "", model: "modelo-a", resultado: "aprovado" }, d), false);
  assert.equal(registrar({ etapa: "build", model: "Modelo-A[1m]", resultado: "aprovado", repo: "/r", task: "t1", ts: 10 }, d), true);
  assert.equal(registrar({ etapa: "build", model: "modelo-a", resultado: "mudancas", ts: 20 }, d), true);
  writeFileSync(join(d, "resultados.jsonl"), readFileSync(join(d, "resultados.jsonl"), "utf8") + "linha quebrada\n");
  assert.deepEqual(lerMedidas(d).map((m) => [m.model, m.resultado]), [["modelo-a", "aprovado"], ["modelo-a", "mudancas"]]);
  assert.equal(lerMedidas(d, 15).length, 1);
  assert.deepEqual(placar(lerMedidas(d)), [{ etapa: "build", model: "modelo-a", n: 2, bons: 1, taxa: 0.5 }]);
  const m = (model: string, bons: number, ruins: number): Medida[] => [...Array(bons).fill(0).map(() => ({ ts: 1, etapa: "build" as const, model, resultado: "aprovado" as const })), ...Array(ruins).fill(0).map(() => ({ ts: 1, etapa: "build" as const, model, resultado: "mudancas" as const }))];
  assert.deepEqual(vencedoresMedidos(placar(m("modelo-a", 9, 1))), {}, "um modelo só: não há o que comparar");
  assert.deepEqual(vencedoresMedidos(placar([...m("modelo-a", 9, 1), ...m("modelo-b", 3, 2)])), {}, "o outro tem amostra pequena demais");
  assert.deepEqual(vencedoresMedidos(placar([...m("modelo-a", 8, 2), ...m("modelo-b", 8, 2)])), {}, "empate não troca nada");
  const v = vencedoresMedidos(placar([...m("modelo-a", 9, 1), ...m("modelo-b", 5, 5)]));
  assert.equal(v.build?.model, "modelo-a"); assert.equal(v.build?.fonte, "medido"); assert.equal(v.build?.amostras, 10);
  assert.match(v.build!.motivo, /90% das entregas foram aprovadas \(10 medidas\), contra 50% do modelo-b/);
});
