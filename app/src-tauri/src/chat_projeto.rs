// CHAT DO PROJETO — a IA que responde perguntas lendo o código do projeto (só leitura).
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// PARA a resposta em andamento do Chat do projeto (mata o grupo do claude → PROJECT_CHAT_STOPPED).
#[tauri::command(async)]
pub(crate) fn project_chat_stop() -> Result<bool, String> { Ok(stop_slot(&PROJECT_CHAT_PID)) }

/// PARA a resposta em andamento da conversa com o orquestrador (→ ORQ_CHAT_STOPPED).
#[tauri::command(async)]
pub(crate) fn orq_chat_stop() -> Result<bool, String> { Ok(stop_slot(&ORQ_CHAT_PID)) }

/// System prompt do chat do projeto: instruções + QUEM ESTÁ FALANDO + cérebro do projeto.
pub(crate) fn project_chat_sys(repo: &Path, prompt: &str) -> String { estilo::with_style(&memoria::with_memory(PROJECT_CHAT_SYS, repo, prompt)) }

/// Chat do PROJETO: conversa livre sobre o repo (arquitetura, dúvidas, ideias)
/// com leitura REAL do código — sem tarefa e sem editar nada. A conversa pode
/// virar tarefa depois (a UI pede a spec pro mesmo session).
#[tauri::command(async)]
pub(crate) fn project_chat(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("project_chat", project_chat_inner(app, state, prompt, session_id, model))
}
pub(crate) fn project_chat_inner(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    let repo = chat_repo(&state, None)?;
    let sys = project_chat_sys(&repo, &prompt);
    let eng = chat_pick(&session_id).map_err(|e| repo_acesso::step("escolher a IA", e))?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("chat-projeto", eng, &sys, &prompt, &session_id, &repo, 600, ChatStop::Slot(&PROJECT_CHAT_PID), "PROJECT_CHAT_STOPPED", &emit_activity(&app, "project-chat-activity"));
    }
    let claude = claude_bin();
    let mut args: Vec<String> = vec![
        "-p".to_string(),
        prompt,
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--append-system-prompt".to_string(),
        sys.to_string(),
        "--allowedTools".to_string(),
        "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*)".to_string(),
    ];
    if let Some(sid) = &session_id {
        if !sid.is_empty() {
            args.push("--resume".to_string());
            args.push(sid.clone());
        }
    }
    push_model(&mut args, &model); // IA padrão do usuário (Configurações) — antes o chat do projeto ignorava
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude);
    cmd.args(&args).current_dir(&repo);
    // stream: cada leitura/busca vira uma linha "o que a IA está fazendo" na tela (antes: só "lendo o projeto…"
    // por minutos, parecia travado)
    run_claude_stream(&app, cmd, &PROJECT_CHAT_PID, "PROJECT_CHAT_STOPPED", 600, "project-chat-activity", usage_ledger::Tag::new("chat-projeto", &repo, &model, &session_id))
}
