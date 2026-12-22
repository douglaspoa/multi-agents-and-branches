// MODELO CERTO POR ETAPA (22/12, pedido do dono): cada etapa da tarefa (planejar, construir, revisar, segurança,
// testar) roda no modelo que está rendendo mais NAQUELE tipo de trabalho. A tabela não é fixa: uma pesquisa diária
// (app/src-tauri/src/modelos.rs) junta o que foi MEDIDO aqui (resultados.jsonl) com o que saiu de novo no mercado e
// regrava tabela.json. Regras que não mudam:
//  - quem ESCOLHEU um modelo na tarefa manda: o automático só entra onde o modelo ficou no padrão;
//  - dá pra desligar: Ajustes (`modeloAuto`) e a regra da organização (`modeloAutoOrg`, espelhada pelo app);
//  - sem tabela, ou sem linha pra etapa, nada muda — nenhum palpite embutido no código;
//  - o modelo em uso e o motivo ficam sempre à vista (evento `modelo` + `modelBy`/`modelWhy` no papel).
import { appendFileSync, existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export type Etapa = "plan" | "build" | "review" | "security" | "test" | "design" | "docs";
export const ETAPAS: Etapa[] = ["plan", "build", "review", "security", "test", "design", "docs"];
export const ETAPA_NOME: Record<Etapa, string> = { plan: "planejar", build: "construir", review: "revisar", security: "segurança", test: "testar", design: "desenhar", docs: "documentar" };
const DE_PAPEL: Record<string, Etapa> = { planner: "plan", investigator: "plan", builder: "build", reviewer: "review", performance: "review", security: "security", tester: "test", designer: "design", docs: "docs" };
/** A etapa de um papel ("" = papel que o automático não conhece). */
export function etapaDe(role: string | undefined): Etapa | "" {
  return DE_PAPEL[String(role ?? "").trim().toLowerCase()] ?? "";
}

export interface Escolha {
  /** id ou apelido que o motor aceita em `--model` */
  model: string;
  /** por quê, numa frase de gente */
  motivo: string;
  /** de onde veio: medido aqui, pesquisa na web, ou os dois */
  fonte: "medido" | "pesquisa" | "medido+pesquisa";
  /** quantas entregas medidas sustentam a escolha (0 = só pesquisa) */
  amostras?: number;
}
export interface Tabela {
  v: 1;
  atualizadaEm: number;
  porEtapa: Partial<Record<Etapa, Escolha>>;
  /** modelos que a pesquisa conhece; `novo` = apareceu nesta rodada */
  modelos?: Array<{ id: string; novo?: boolean; nota?: string }>;
  resumo?: string;
}

const ID_OK = /^[A-Za-z0-9][A-Za-z0-9._:\/-]{0,79}$/;
/** Id comparável: sem o sufixo de janela (`[1m]`), sem espaços, minúsculo. "" = não é um id de modelo. */
export function normModel(id: unknown): string {
  const s = String(id ?? "").trim().replace(/\[[^\]]*\]$/, "").trim().toLowerCase();
  return ID_OK.test(s) ? s : "";
}

export function modelosDir(env: NodeJS.ProcessEnv = process.env): string {
  return env.STARFORK_MODELOS_DIR || join(homedir(), ".constellation", "modelos");
}

/** Valida o que veio do arquivo/da pesquisa: etapa desconhecida, id estranho ou motivo vazio caem fora. */
export function tabelaDe(raw: unknown): Tabela | null {
  if (!raw || typeof raw !== "object") return null;
  const o = raw as Record<string, unknown>;
  const pe = o.porEtapa && typeof o.porEtapa === "object" ? (o.porEtapa as Record<string, unknown>) : {};
  const porEtapa: Partial<Record<Etapa, Escolha>> = {};
  for (const e of ETAPAS) {
    const x = pe[e] as Record<string, unknown> | undefined;
    if (!x || typeof x !== "object") continue;
    const raw0 = String(x.model ?? "").trim().replace(/\[[^\]]*\]$/, "");
    if (!normModel(raw0)) continue;
    const fonte = x.fonte === "medido" || x.fonte === "medido+pesquisa" ? x.fonte : "pesquisa";
    const am = Number(x.amostras);
    porEtapa[e] = { model: raw0, motivo: String(x.motivo ?? "").replace(/\s+/g, " ").trim().slice(0, 240) || "indicado pela pesquisa", fonte, ...(Number.isFinite(am) && am > 0 ? { amostras: Math.round(am) } : {}) };
  }
  const modelos = (Array.isArray(o.modelos) ? o.modelos : []).map((m) => {
    const x = (m && typeof m === "object" ? m : { id: m }) as Record<string, unknown>;
    const id = String(x.id ?? "").trim();
    return normModel(id) ? { id, ...(x.novo === true ? { novo: true } : {}), ...(x.nota ? { nota: String(x.nota).slice(0, 160) } : {}) } : null;
  }).filter(Boolean).slice(0, 40) as Tabela["modelos"];
  const at = Number(o.atualizadaEm);
  return { v: 1, atualizadaEm: Number.isFinite(at) && at > 0 ? at : 0, porEtapa, ...(modelos?.length ? { modelos } : {}), ...(o.resumo ? { resumo: String(o.resumo).slice(0, 600) } : {}) };
}

let cacheTab: { path: string; mtime: number; tab: Tabela | null } | null = null;
/** A tabela em vigor (relida só quando o arquivo muda). null = ainda não houve pesquisa. */
export function lerTabela(dir: string = modelosDir()): Tabela | null {
  const p = join(dir, "tabela.json");
  try {
    const m = statSync(p).mtimeMs;
    if (cacheTab && cacheTab.path === p && cacheTab.mtime === m) return cacheTab.tab;
    const tab = tabelaDe(JSON.parse(readFileSync(p, "utf8")));
    cacheTab = { path: p, mtime: m, tab };
    return tab;
  } catch { return null; }
}

function settings(): Record<string, unknown> {
  try { return JSON.parse(readFileSync(join(homedir(), ".constellation", "settings.json"), "utf8")) ?? {}; } catch { return {}; }
}
const off = (v: unknown) => v === false || v === "0" || v === "false" || v === "off";
/** A troca automática está ligada? "" = sim; senão, quem desligou (frase curta). Lido a cada turno: desligar vale na hora. */
export function autoDesligadoPor(env: NodeJS.ProcessEnv = process.env, st: Record<string, unknown> = settings()): string {
  if (env.STARFORK_MODELO_AUTO === "0") return "desligada nesta execução";
  if (env.STARFORK_MODELO_AUTO === "1") return "";
  if (off(st.modeloAutoOrg)) return "desligada pela organização";
  if (off(st.modeloAuto)) return "desligada em Ajustes";
  return "";
}

type RoleLike = { role?: string; engine?: string; model?: string; modelBy?: string; modelWhy?: string };
/** Só o motor Claude troca de modelo sozinho (a tabela é de modelos dele; Codex/DeepSeek/gateway seguem como estão). */
function motorClaude(engine: string | undefined): boolean {
  const e = String(engine ?? "").trim().toLowerCase();
  return e === "" || e === "claude" || e.startsWith("claude:");
}

export interface Decisao { model: string; motivo: string; etapa: Etapa; fonte: Escolha["fonte"] }
/**
 * PURA. O modelo automático pra este papel — ou null quando nada muda: troca desligada, modelo escolhido pela
 * pessoa (model preenchido sem a marca `auto`), motor que não é o Claude, etapa sem linha na tabela.
 */
export function escolher(role: RoleLike, tabela: Tabela | null, desligadoPor = ""): Decisao | null {
  if (desligadoPor || !tabela) return null;
  if (!motorClaude(role.engine)) return null;
  if (String(role.model ?? "").trim() && role.modelBy !== "auto") return null;
  const etapa = etapaDe(role.role);
  if (!etapa) return null;
  const e = tabela.porEtapa[etapa];
  if (!e) return null;
  return { model: e.model, motivo: e.motivo, etapa, fonte: e.fonte };
}

/**
 * Aplica a decisão no papel (muta e devolve o que mudou). Com a troca desligada, um modelo que o automático tinha
 * posto SAI (volta o padrão da pessoa) — desligar tem que valer pra tarefa já aberta.
 */
export function aplicar<T extends RoleLike>(role: T, tabela: Tabela | null, desligadoPor = ""): { mudou: boolean; decisao: Decisao | null } {
  const d = escolher(role, tabela, desligadoPor);
  if (!d) {
    if (role.modelBy === "auto" && (desligadoPor || !tabela || !tabela.porEtapa[etapaDe(role.role) as Etapa])) {
      delete role.model; delete role.modelBy; delete role.modelWhy;
      return { mudou: true, decisao: null };
    }
    return { mudou: false, decisao: null };
  }
  const mudou = normModel(role.model) !== normModel(d.model) || role.modelBy !== "auto" || role.modelWhy !== d.motivo;
  role.model = d.model; role.modelBy = "auto"; role.modelWhy = d.motivo;
  return { mudou, decisao: d };
}

/** A frase que aparece na conversa da tarefa quando o automático escolhe. */
export function fraseEscolha(d: Decisao): string {
  return `modelo desta etapa (${ETAPA_NOME[d.etapa]}): ${d.model} — escolha automática: ${d.motivo}`;
}

// ---------------------------------------------------------------- medição: o que cada modelo entregou em cada etapa
export type Resultado = "aprovado" | "mudancas" | "bloqueado" | "prova_ok" | "prova_falhou";
export interface Medida { ts: number; etapa: Etapa; model: string; resultado: Resultado; repo?: string; task?: string }

/** Guarda UMA medida (uma linha). Sem modelo conhecido não grava: "padrão da assinatura" não compara nada. Nunca lança. */
export function registrar(m: { etapa: Etapa | ""; model: unknown; resultado: Resultado; repo?: string; task?: string; ts?: number }, dir: string = modelosDir()): boolean {
  const model = normModel(m.model);
  if (!m.etapa || !model) return false;
  try {
    if (!existsSync(dir)) mkdirSync(dir, { recursive: true });
    appendFileSync(join(dir, "resultados.jsonl"), JSON.stringify({ ts: m.ts ?? Date.now(), etapa: m.etapa, model, resultado: m.resultado, ...(m.repo ? { repo: m.repo } : {}), ...(m.task ? { task: m.task } : {}) }) + "\n", "utf8");
    return true;
  } catch { return false; }
}
export function lerMedidas(dir: string = modelosDir(), desde = 0): Medida[] {
  let txt = "";
  try { txt = readFileSync(join(dir, "resultados.jsonl"), "utf8"); } catch { return []; }
  const out: Medida[] = [];
  for (const l of txt.split("\n")) {
    if (!l.trim()) continue;
    try {
      const j = JSON.parse(l);
      const model = normModel(j.model);
      if (!model || !ETAPAS.includes(j.etapa) || !(Number(j.ts) >= desde)) continue;
      out.push({ ts: Number(j.ts), etapa: j.etapa, model, resultado: j.resultado, repo: j.repo, task: j.task });
    } catch { /* linha quebrada: pula */ }
  }
  return out;
}

export interface Placar { etapa: Etapa; model: string; n: number; bons: number; taxa: number }
const BOM: Record<string, boolean> = { aprovado: true, prova_ok: true };
/** PURA. Por (etapa, modelo): quantas medidas, quantas boas (aprovado de primeira / prova que passou) e a taxa. */
export function placar(medidas: Medida[]): Placar[] {
  const por = new Map<string, Placar>();
  for (const m of medidas) {
    const k = m.etapa + "|" + m.model;
    const p = por.get(k) ?? { etapa: m.etapa, model: m.model, n: 0, bons: 0, taxa: 0 };
    p.n++; if (BOM[m.resultado]) p.bons++;
    por.set(k, p);
  }
  return [...por.values()].map((p) => ({ ...p, taxa: p.n ? Math.round((p.bons / p.n) * 100) / 100 : 0 })).sort((a, b) => a.etapa.localeCompare(b.etapa) || b.n - a.n);
}
/** Mínimo de entregas medidas pra um modelo entrar na comparação de uma etapa. */
export const MIN_AMOSTRAS = 8;
/**
 * PURA. O que a medição sozinha sustenta: por etapa, o modelo com a melhor taxa — só quando DOIS ou mais modelos
 * têm amostra suficiente (com um só não há o que comparar) e a diferença passa de 10 pontos.
 */
export function vencedoresMedidos(pl: Placar[], min = MIN_AMOSTRAS): Partial<Record<Etapa, Escolha>> {
  const out: Partial<Record<Etapa, Escolha>> = {};
  for (const e of ETAPAS) {
    const c = pl.filter((p) => p.etapa === e && p.n >= min).sort((a, b) => b.taxa - a.taxa || b.n - a.n);
    if (c.length < 2 || c[0].taxa - c[1].taxa < 0.1) continue;
    out[e] = { model: c[0].model, fonte: "medido", amostras: c[0].n, motivo: `nas suas tarefas, ${Math.round(c[0].taxa * 100)}% das entregas foram aprovadas (${c[0].n} medidas), contra ${Math.round(c[1].taxa * 100)}% do ${c[1].model}` };
  }
  return out;
}
