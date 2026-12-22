// Tipos compartilhados do núcleo do Starfork.

export type ClarMode = "ask" | "assume" | "strict" | "auto"; // "auto" = decide sozinho (planner/CLI já gravam)
export type CommitMode = "per-step" | "at-end" | "never";
export type ClaimMode = "read" | "write";
export type AgentStatus =
  | "draft" // rascunho: criada sem iniciar (--no-start)
  | "queued"
  | "running"
  | "plan-review" // pausa após o planner até o humano aprovar o plano
  | "thinking"
  | "review"
  | "conflict"
  | "needs-you" // parou numa exceção do ciclo (teto a 80%, 3ª rodada de revisão, veredito ilegível): "precisa de você"
  | "done"
  | "error"
  | "merged";

/** Papel/especialidade de um agente. Aberto — comuns: planner, builder,
 * reviewer, designer, tester, security, docs. */
export type Role = string;

/** Um agente atribuído a uma tarefa, com o seu papel. */
export interface AgentRole {
  role: Role;
  /** P7: identidade ESTÁVEL do agente (id do catálogo, ex.: "nyx"). Renomear não muda. Ausente = tarefa antiga ("sem ficha"). */
  agentId?: string;
  name: string; // nome do agente (ex.: "Íris")
  engine: string; // "mock" | "claude"
  model?: string;
  /** "auto" = o modelo veio da escolha automática por etapa (src/model-choice.ts); ausente = a pessoa/o padrão. */
  modelBy?: "auto";
  /** por que o automático escolheu este modelo (frase de gente, aparece na tarefa) */
  modelWhy?: string;
  persona?: string; // instrução de perfil injetada no system prompt
}

/** Definição reutilizável de um agente (do cardume.config.json). */
export interface Agent {
  id: string;
  name: string;
  role: Role;
  engine: string;
  model?: string;
  persona?: string;
  color?: string;
}

/** Um workflow = sequência de agentes (por id) para tocar uma tarefa. */
export interface Workflow {
  id: string;
  name: string;
  steps: string[]; // ids de agentes, em ordem
}

export interface TaskScope {
  owns: string[];
  offLimits: string[];
}

export type ApprovalMode = "auto" | "ask";

/** Política do barramento ao colidir escopo (write × write). */
export type BusPolicy = "first-claim-wins" | "human-tiebreak" | "sequential-lock";

export interface TaskAutonomy {
  clarifications: ClarMode;
  commit: CommitMode;
  runTests: boolean;
  /** "auto" = aprova as ações do agente sozinho; "ask" = pede aprovação humana. */
  approval: ApprovalMode;
  /** "review" = pausa após o planner para o humano aprovar o plano; "auto" = segue direto. */
  planApproval?: "auto" | "review";
  /** Como o bus resolve colisão de escopo. Padrão: first-claim-wins. */
  busPolicy?: BusPolicy;
}

/** O "briefing" declarativo de uma tarefa — vira o .cardume/TASK.yaml na worktree. */
/** Artefato pedido na criação da tarefa (doc de arquitetura, prova, etc.). */
export interface ArtifactReq {
  kind: "doc" | "proof" | "tests";
  name: string;
  desc?: string;
}

/** Um requisito do épico, citado pelas tarefas em `covers` (ex.: "R1"). */
export interface EpicRequirement {
  id: string;
  text: string;
}
/** Um item do "Done when" do épico: checagem que uma pessoa roda sem abrir tarefa. */
export interface DoneWhenItem {
  id: string;
  text: string;
  /** uuid de quem marcou, ou "agent:<taskId>" quando foi o agente revisor. Ausente = em aberto. */
  checkedBy?: string;
  checkedAt?: string;
  evidence?: string;
}
/** Envelope do épico — vive em epics.spec (jsonb) na nuvem. Épico antigo tem {}. */
export interface EpicSpec {
  description?: string;
  outcome?: string;
  requirements?: EpicRequirement[];
  doneWhen?: DoneWhenItem[];
  boundaries?: string[];
}
export type TaskRisk = "low" | "medium" | "high";
/** Nota de uma tarefa: decisão tomada, suposição a confirmar ou pergunta em aberto. */
export interface TaskNote {
  kind: "decision" | "assumption" | "open";
  text: string;
}

export interface TaskSpec {
  id: string;
  title: string;
  objective: string;
  deliverables: string[];
  requirements: string[];
  /** Artefatos que o agente deve produzir em .cardume/artifacts/. */
  artifacts?: ArtifactReq[];
  /** Documentos de referência anexados (basenames em .cardume/refs/). */
  refs?: string[];
  /** Convenção de branch: tipo (feat/fix/chore…) e código da issue (FND-xxx), se houver. */
  branchType?: string;
  issueCode?: string;
  /** Ajuste pedido pelo humano num rework — injetado no contexto de TODOS os papéis. */
  adjustment?: string;
  /** Tipo da tarefa: "build" (padrão, cria branch/worktree) ou "review" (revisa um PR por link, sem branch). */
  kind?: "build" | "review";
  /** Só para kind="review": link e número do PR sendo revisado. */
  prUrl?: string;
  prNumber?: number;
  /** PRs anteriores desta tarefa (ex.: PR já MERGEADO antes de a conversa ser retomada numa branch nova). */
  prHistory?: string[];
  /** sha do commit do merge do PR (quando se sabe) — reabrir a tarefa integrada pra conversa parte dele */
  prMergeCommit?: string;
  /**
   * Link da ISSUE do tracker desta demanda (visível pro time). Preenchido pelo
   * humano na Nova demanda (issue já existente) OU pelo agente via mcp__cardume__set_issue
   * quando o projeto tem "criar issue ao abrir demanda" ligado. Espelha prUrl.
   */
  issueUrl?: string;
  /** Branch base da worktree. Se vazio, usa a default do repo (main). */
  base?: string;
  /** PR ao concluir: "no" (não abre), "ask" (avisa e pergunta — padrão), "auto" (abre sozinho se não houver pendências). */
  autoPr?: "no" | "ask" | "auto";
  /** Base do PR (padrão: main/default do repo). */
  prBase?: string;
  /** Tarefa de ORIGEM quando esta é uma correção/continuação linkada. */
  linkedTo?: string;
  /** Faixa leve: pula linkar deps + setup.sh na worktree (mudança pequena). */
  light?: boolean;
  /**
   * TETO de custo desta tarefa em US$ (0 = sem teto; ausente = padrão de Configurações).
   * Gravado pelo app (patch_task_spec). Ao chegar nele o app PAUSA a tarefa e pergunta.
   */
  budgetUsd?: number;
  /** A tarefa bateu no teto e espera a decisão do humano (continuar/parar). Limpo ao decidir. */
  budgetHit?: { usd: number; cap: number; at: number; mode: "paused" | "stopped" } | null;
  /**
   * MODO DA TAREFA (fixo depois de iniciar): "terminal" = o CLI oficial (claude/codex) num terminal dentro do
   * app, com hooks alimentando o feed (src/terminal.ts); "auto" = sem terminal (`claude -p`, o pipeline de
   * papéis). Ausente = "auto" (tarefas de antes do terminal). Piloto, ondas e épico em auto-start usam "auto".
   */
  termMode?: "terminal" | "auto";
  /** IA do terminal escolhida no app (term_switch_ai): claude | codex | deepseek | gemini | opencode. Ausente = a do
   * motor da tarefa. O shell do terminal reabre com ela (src/terminal.ts › termAiOf). */
  termAi?: string;
  /** Modelo escolhido junto com a termAi (vazio = o padrão da IA). Só vale quando termAi está gravada. */
  termModel?: string;
  /** Terminal sempre vivo (09/10) — quem fala no terminal agora (ausente = quem constrói). O app mostra
   * "Iris está revisando o trabalho de Vega · rodada 1 de 2". */
  termRole?: { role: "reviewer"; name: string; builder: string; round: number; max: number } | null;
  /** A rodada de CONSTRUÇÃO em curso no terminal (kickoff, pedir ajuste, "muda" do revisor) — no fim dela, com revisor
   * na equipe e o revisor automático ligado, o terminal troca pro revisor. Conversa comum não liga. */
  termBuild?: boolean | null;
  /** Troca de papel pedida pelo fim de turno (o app executa no PTY: fecha a IA e digita `starfork ia … --papel …`). */
  termHandoff?: { to: "reviewer" | "builder"; round?: number; msg?: string; at: number } | null;
  /** Sessão do CONSTRUTOR guardada enquanto o revisor fala (a volta retoma ela, nunca a do revisor). */
  termBuilderSid?: string | null;
  /** já avisou (uma vez) que o revisor automático está desligado */
  termReviewHint?: boolean;
  /** Tarefa do PILOTO AUTOMÁTICO (src/autopilot.ts): ninguém responde — o app não pausa no teto (o piloto decide). */
  autopilot?: boolean;
  // ---- Tarefa SOB ÉPICO. Todos opcionais: tarefa criada fora do planner não tem nenhum. ----
  /** id do épico na nuvem (epics.id). */
  epicId?: string;
  /** Como se prova que esta tarefa entregou, em uma linha; o builder deriva os critérios daqui + Requirements do épico. */
  verify?: string;
  /** R-ids do épico que esta tarefa cobre (ex.: ["R1", "R3"]). */
  covers?: string[];
  /** Tarefas irmãs (ids) que precisam estar done antes desta começar. */
  after?: string[];
  /** Onda derivada de `after` ao aprovar o card (1 = sem pré-requisito). O motor só carrega. */
  wave?: number;
  /** O que NÃO pode mudar (comportamento, não arquivos). Vai no bloco `epic:` do TASK.yaml; scope.off continua só com caminhos. */
  boundaries?: string[];
  notes?: TaskNote[];
  risk?: TaskRisk;
  /** Parte do trabalho precisa de uma pessoa. */
  hitl?: boolean;
  /** Itens do "pronto quando" do épico ("D1: texto"), copiados ao assumir a tarefa — é o que o revisor lê pra julgar. */
  epicDoneWhen?: string[];
  /** Itens do "pronto quando" que o agente revisor marcou via mcp__cardume__check_done_when; o app espelha em epics.spec. */
  epicChecks?: { id: string; evidence: string; at: string }[];
  /** Selo da VERIFICAÇÃO INDEPENDENTE (src/test-runner.ts): testes reais × relato do agente + CI do PR (o app grava `ci`). */
  verification?: import("./test-runner.ts").Verification | null;
  /** A pessoa entregou sem esperar os testes (motivo obrigatório; o app grava com o HEAD da hora). */
  testsSkip?: { reason: string; at: number; sha?: string } | null;
  /** Vigia do CI no PR (o app grava): voltas automáticas ao agente (máx. 2) e o último commit já tratado. */
  ciGate?: { rounds: number; lastSha?: string; asked?: boolean; awaiting?: boolean; at?: number; ci?: { total: number; fail: number; pending: number } | null } | null;
  /** Rastro das edições de spec feitas por agentes (src/agent-edits.ts) — o app mostra antes/depois e desfaz. */
  agentEdits?: import("./agent-edits.ts").AgentEditRecord[];
  /** Ids de edições já aplicadas (idempotência da fila do app) — separado do rastro, que é cortado. */
  agentEditIds?: string[];
  /** Remoções propostas por agentes, esperando o humano aprovar/recusar. */
  agentProposals?: import("./agent-edits.ts").AgentProposal[];
  /** Maior Dn já visto no "pronto quando" deste épico (id removido não volta). */
  epicDoneWhenSeq?: number;
  scope: TaskScope;
  autonomy: TaskAutonomy;
  engine: string; // motor padrão (fallback)
  model?: string;
  /** CONSELHEIRO (advisor do Claude Code, src/advisor.ts): modelo consultado em momentos-chave. Ausente = desligado. */
  advisor?: "opus" | "fable" | null;
  agent: string; // agente-líder (exibição / retrocompat)
  /** Equipe da tarefa. Se vazio, sintetiza [{role:"builder", name:agent}]. */
  roles: AgentRole[];
  // ---- ciclo da tarefa (decisão da mesa 03/10, src/lifecycle.ts) ----
  /** Tipo de entrega: muda as etapas (FLOW_BY_KIND). Ausente = tarefa antiga (etapas = papéis). */
  taskKind?: import("./lifecycle.ts").TaskKind;
  /** Rodadas de revisão com veredito (P3). Zera num ajuste pedido pelo humano. */
  reviewRounds?: import("./lifecycle.ts").ReviewRound[];
  /** A tarefa parou numa exceção e espera a pessoa (teto, 3ª rodada, veredito ilegível). Limpo ao decidir. */
  needsYou?: import("./lifecycle.ts").NeedsYou | null;
  /** Liberações de teto feitas pela pessoa (valor + motivo) — vão pro Relatório Starfork do PR. */
  budgetReleases?: import("./lifecycle.ts").BudgetRelease[];
  /** A pessoa liberou "mais uma rodada" de revisão (depois da 3ª rodada/veredito ilegível) — o motor consome. */
  reviewExtra?: boolean;
  /** A pessoa seguiu pra prova sem nova revisão (com motivo) — vai pro Relatório do PR. */
  reviewOverride?: { reason: string; at: number; kind: string } | null;
  /** P10: o que rodou em cada papel (agente@versão · motor · skills) — vai pro Relatório do PR. */
  roleRuns?: import("./lifecycle.ts").RoleRun[];
  /** Notas da memória que entraram inteiras no contexto do agente (orchestrator.projectMemory) — Entrega › "Feito com". */
  memNotes?: { title: string; by: string; scope: string }[];
  /** Revisão: agentes chamados como ETAPA EXTRA ("Chamar outro agente…") — o que cada um mudou vai pra Revisão e pro PR. */
  extraStages?: import("./revisao-alteracao.ts").ExtraStage[];
  /** F5 · P14: a política da organização (Empresa) que valia quando a tarefa nasceu — em frases, vai pro Relatório do PR. */
  /** o modelo que a IA do terminal relatou de fato (id real) — alimenta a medição por modelo */
  ranModel?: string;
  /** medição por modelo: a prova passou na 1ª rodada de construção? (gravado uma vez por tarefa) */
  medGate?: "ok" | "falhou";
  orgPolicy?: { rules: string[]; tetoMaxUsd?: number; portao?: boolean; guard?: { secretsBlock?: boolean; codeHighBlock?: boolean }; testMode?: import("./test-plan.ts").TestMode } | null;
  /** Frente 2: o último resultado da guarda de segurança no diff (src/guard.ts) — a Revisão mostra os achados. */
  guard?: import("./guard.ts").GuardResult | null;
}

/** Uma função descoberta no diff, para o review humano. */
export interface ReviewFunction {
  name: string;
  file: string;
  kind: string; // function | class | const | fn | def
  purpose: string;
}

/** Resumo estruturado do trabalho de uma tarefa — para revisão humana. */
export interface Review {
  summary: string;
  functions: ReviewFunction[];
  files: { path: string; add: number; del: number }[];
  howToTest: string;
  byAgent: string;
}

/** Linha persistida de uma tarefa. */
export interface TaskRow {
  id: string;
  title: string;
  objective: string;
  status: AgentStatus;
  agent: string;
  stage: string;
  roles_json: string;
  branch: string;
  worktree: string;
  base: string;
  engine: string;
  model: string | null;
  spec_json: string;
  created_at: number;
  session_id?: string | null;
  done_roles?: number;
}

export interface ClaimRow {
  id: number;
  task_id: string;
  agent: string;
  path: string;
  mode: ClaimMode;
  yielded_to: string | null;
  created_at: number;
}

export interface EventRow {
  id: number;
  task_id: string;
  agent: string;
  agent_id?: string | null;
  role: string | null;
  ts: number;
  type: string;
  text: string;
  ok: number | null;
}

/** Helper para nome de função em camelCase válido a partir de um texto livre. */
export function camelId(input: string, fallback: string): string {
  const words = input
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9]+/g, " ")
    .trim()
    .split(/\s+/)
    .slice(0, 4);
  if (words.length === 0) return fallback;
  const id = words
    .map((w, i) => (i === 0 ? w : w.charAt(0).toUpperCase() + w.slice(1)))
    .join("");
  return /^[a-z]/.test(id) ? id : fallback;
}

export interface DiffRow {
  task_id: string;
  files: number;
  additions: number;
  deletions: number;
  updated_at: number;
}

/** Faz um slug curto e seguro para nome de branch/pasta a partir de um título. */
export function slugify(input: string): string {
  const s = input
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  // corta em FRONTEIRA DE PALAVRA (nunca "…-apare", "…-cadastr"): 48 chars e,
  // se o corte caiu no meio de uma palavra, recua até o último '-'
  let cut = s.slice(0, 48);
  if (s.length > 48) {
    const i = cut.lastIndexOf("-");
    if (i > 0) cut = cut.slice(0, i);
  }
  cut = cut.replace(/-+$/g, "");
  return cut || "tarefa";
}
