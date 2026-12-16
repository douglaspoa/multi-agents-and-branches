#!/usr/bin/env node
// IA FALSA do e2e do Comando: faz o papel do planejador. Registra o que o APP mandou de verdade (tamanho, se o pedido e
// as regras chegaram inteiros, o que veio nos ACHADOS) e devolve um plano fixo por pedido. Nunca é o `claude` real.
import { appendFileSync } from "node:fs";
const argv = process.argv.slice(2), val = (f) => { const i = argv.indexOf(f); return i >= 0 ? argv[i + 1] : ""; };
if (argv.includes("--version")) { console.log("9.9.9 (Claude Code FALSO)"); process.exit(0); }
if (argv.includes("--help")) { console.log("--resume --permission-mode --model --append-system-prompt --mcp-config"); process.exit(0); }
const prompt = val("-p") || "", sys = val("--system-prompt") || "";
const out = (result) => { console.log(JSON.stringify({ type: "result", subtype: "success", result, session_id: "fake", total_cost_usd: 0, usage: { input_tokens: 1, output_tokens: 1 } })); process.exit(0); };
// ---------- VIA RÁPIDA (15/12): uma linha JSON com a ação, ou {"k":"agente"} — como o modelo rápido de verdade responderia
if (/via rápida do Starfork/.test(sys)) { const ped = (/PEDIDO: (.*)$/m.exec(prompt) || [])[1] || "", refs = [...prompt.matchAll(/^- (\S+) · /gm)].map((m) => m[1]);
  appendFileSync(process.env.STUB_LOG, JSON.stringify({ rapida: true, pedido: ped, promptLen: prompt.length, refs: refs.length, tools: val("--tools"), model: val("--model") }) + "\n");
  if (/via rapida abre a primeira/i.test(ped)) out(JSON.stringify({ k: "abrir", alvo: refs[0] || "" }));
  if (/via rapida o que me espera/i.test(ped)) out('{"k":"espera"}');
  if (/via rapida inventa/i.test(ped)) out('{"k":"abrir","alvo":"ZZ-999"}');
  out('{"k":"agente"}'); }
if (!/Comando do Starfork/.test(sys)) out("ok");
// ---------- AGENTE (tem --mcp-config): em vez de um modelo, um roteiro que USA A PONTE de verdade como o servidor MCP usaria
if (argv.includes("--mcp-config")) {
  const { readFileSync, writeFileSync, renameSync, existsSync, unlinkSync } = await import("node:fs"); const { join } = await import("node:path");
  const cfg = JSON.parse(readFileSync(val("--mcp-config"), "utf8")), PONTE = cfg.mcpServers.starfork.env.STARFORK_PONTE, acoes = cfg.mcpServers.starfork.env.STARFORK_ACOES || "";
  const pedido = prompt.slice(prompt.lastIndexOf("[/CONTEXTO]") + 11).trim(), resume = val("--resume");
  appendFileSync(process.env.STUB_LOG, JSON.stringify({ agente: true, pedido, resume, temContexto: /\[CONTEXTO DO APP AGORA\]/.test(prompt), sysOk: /COMO VOCÊ TRABALHA/.test(sys), acoesOk: /abrir_pr/.test(acoes) && /criar_issue/.test(acoes), allowed: val("--allowedTools"), tools: val("--tools"), cwd: process.cwd() }) + "\n");
  const linha = (o) => console.log(JSON.stringify(o));
  // SUBIDA TRAVADA (02/12): na 1ª vez fica mudo (como o claude de verdade às vezes fica, antes do init); o app tem que matar e subir de novo
  if (/trava na subida/i.test(pedido)) { const marca = join(process.env.HOME, "travou-uma-vez"); if (!existsSync(marca)) { writeFileSync(marca, "1"); await new Promise((r) => setTimeout(r, 120000)); process.exit(0); } }
  const falhou = /falha mcp/i.test(pedido);
  linha({ type: "system", subtype: "init", session_id: "fake-ag-1", mcp_servers: [{ name: "starfork", status: falhou ? "failed" : "connected" }] });
  let n = 0;
  const ferramenta = async (tool, args) => { const id = "e2e-" + (++n) + "-" + process.pid, tmp = join(PONTE, id + ".tmp");
    linha({ type: "assistant", message: { content: [{ type: "tool_use", name: "mcp__starfork__" + tool, input: args }] } });
    writeFileSync(tmp, JSON.stringify({ id, tool, args })); renameSync(tmp, join(PONTE, id + ".req.json"));
    const res = join(PONTE, id + ".res.json"), t0 = Date.now(); while (!existsSync(res) && Date.now() - t0 < 60000) await new Promise((r) => setTimeout(r, 100));
    if (!existsSync(res)) return "SEM RESPOSTA DO APP"; const t = JSON.parse(readFileSync(res, "utf8")).texto; unlinkSync(res); return t; };
  let texto = "não sei";
  if (falhou) { await new Promise((r) => setTimeout(r, 3000)); texto = "**agir**(fingindo)"; }
  // ANEXOS: o agente de verdade abre o arquivo com Read no caminho do bloco, relativo à pasta dele. O de mentira confere que o arquivo ESTÁ lá.
  else if (/\[ANEXOS DA PESSOA NESTA MENSAGEM\]/.test(pedido)) { const cams = [...pedido.matchAll(/ em (anexos\/\S+) :/g)].map((m) => m[1]), temTexto = /conteúdo:\n<<<\n([\s\S]*?)\n>>>/.exec(pedido);
    texto = "VI-ANEXO: " + cams.map((c) => c + " existe=" + existsSync(join(process.cwd(), c)) + " bytes=" + (existsSync(join(process.cwd(), c)) ? readFileSync(join(process.cwd(), c)).length : 0)).join(" | ") + (temTexto ? " | TEXTO=" + temTexto[1].slice(0, 60) : "") + " | pedido=" + pedido.split("\n")[0].slice(0, 60); }
  else if (/trava na subida/i.test(pedido)) texto = "SUBIU-DE-NOVO: respondi na segunda tentativa.";
  else if (/^ol[aá]$/i.test(pedido)) texto = "Oi! Tudo certo por aqui.";
  else if (/google/i.test(pedido)) texto = "LIDO: " + await ferramenta("ver", { o_que: "issue", alvo: "entrar com a conta do google", mostrar: true });
  else if (/busca/i.test(pedido)) texto = "ACHEI: " + await ferramenta("buscar", { texto: "carrinho demorando" });
  else if (/como est[aã]o/i.test(pedido)) texto = "GERAL: " + await ferramenta("ver", { o_que: "geral" });
  else if (/encerra/i.test(pedido)) texto = "RES: " + await ferramenta("agir", { acao: "encerrar", tarefas: ["t1"] });
  else if (/dois passos/i.test(pedido)) { const a = await ferramenta("buscar", { texto: "planilha financeiro" }); const b = await ferramenta("ver", { o_que: "issue", alvo: "LW-301" }); texto = "A: " + a.slice(0, 80) + " B: " + b.slice(0, 120); }
  else if (/anota/i.test(pedido)) { const a1 = await ferramenta("agir", { acao: "anotar_memoria", titulo: "PR passa por homol", texto: "Todo PR vai pra homol antes da main.", alvo: "regra" }); const a2 = await ferramenta("ver", { o_que: "memoria", alvo: "homol antes da main" }); texto = "ANOTEI: " + a1 + " LI: " + a2; }
  else if (/skills/i.test(pedido)) texto = "SKILLS: " + await ferramenta("ver", { o_que: "skills" });
  else if (/olha a p[aá]gina/i.test(pedido)) texto = "OLHEI: " + await ferramenta("olhar_pagina", { tarefa: "t2", caminho: "/pedidos", pergunta: "o que o botão de exportar faz?" });
  else if (/abre o c[oó]digo/i.test(pedido)) texto = "ABRI: " + await ferramenta("agir", { acao: "abrir_codigo", tarefas: [(/da (\S+)\s*$/.exec(pedido.trim()) || [])[1] || "t3"] });
  else if (/abre a imagem/i.test(pedido)) texto = "ABRI: " + await ferramenta("agir", { acao: "abrir_entrega", tarefas: [(/da (\S+)\s*$/.exec(pedido.trim()) || [])[1] || "t3"], alvo: "as imagens" });
  else if (/nome errado/i.test(pedido)) texto = "RES: " + await ferramenta("agir", { acao: "memorizar", texto: "x" });
  else if (/desconhecida/i.test(pedido)) texto = "RES: " + await ferramenta("agir", { acao: "voar", tarefas: [] });
  linha({ type: "assistant", message: { content: [{ type: "text", text: texto }] } });
  linha({ type: "result", subtype: "success", result: texto, session_id: "fake-ag-1", total_cost_usd: 0, usage: { input_tokens: 1, output_tokens: 1 } });
  process.exit(0);
}
const pedido = (/PEDIDO DA PESSOA: (.*)/.exec(prompt) || [])[1] || "", ach = (/ACHADOS PELA BUSCA[^\n]*\n([\s\S]*?)\n\n/.exec(prompt + "\n\n") || [])[1] || "";
const codigos = [...ach.matchAll(/\] (LW-\d+)/g)].map((m) => m[1]);
appendFileSync(process.env.STUB_LOG, JSON.stringify({ pedido, promptLen: prompt.length, sysLen: sys.length, temPedido: !!pedido, temRegras: /REGRAS:/.test(sys) && /ACHAR SEM O CÓDIGO/.test(sys), temFormato: /"passos"/.test(sys), achados: codigos }) + "\n");
const plano = (fala, passos, duvida) => out(JSON.stringify({ fala: fala || "", passos: passos || [], duvida: duvida || "" }));
if (!pedido) plano("PEDIDO NÃO CHEGOU");
if (/^ol[aá]$/i.test(pedido.trim())) plano("Oi! Estou por aqui. Quer ver como estão as tarefas?");
if (/conta do google/i.test(pedido)) codigos.includes("LW-302") ? plano("", [{ acao: "issue", alvo: "LW-302" }]) : plano("A LW-302 NÃO VEIO NOS ACHADOS");
if (/carrinho/i.test(pedido)) plano("", [{ acao: "issue", alvo: "carrinho demorando" }]);
if (/rodap/i.test(pedido)) plano("", [{ acao: "issue", alvo: "ajuste de layout do rodapé" }]);
if (/banana/i.test(pedido)) plano("", [{ acao: "issue", alvo: "banana nanica" }]);
plano("não sei");
