// COMANDO — o assistente pessoal do Starfork, lado Rust (extraído do lib.rs em 09/12: primeiro corte do monolito).
// Aqui mora tudo o que o chat do Comando chama no sistema: o planejador de uma chamada (comando_plan), o diário
// (comando_log), o porta-voz de uma tarefa, o AGENTE com ferramentas (servidor MCP + ponte por rodada + limpeza de
// órfãos), as pendências da pessoa, os anexos, a voz tratada (`say`) e a foto de uma página do ambiente.
use super::*;

/// COMANDO (89-comando.js): traduz o pedido da pessoa num PLANO (JSON) de ações do app. Sem ferramentas e sem ler o
/// repo — o estado vem inteiro no prompt —, pra responder em segundos. Quem valida e executa o plano é o front.
#[tauri::command(async)]
pub(crate) fn comando_plan(state: State<AppState>, prompt: String, system: Option<String>) -> Result<String, String> {
    let p = prompt.trim();
    if p.is_empty() { return Err("sem pedido".to_string()); }
    // o front já orça o pedido (cmdPlanDados) e manda as regras no sistema: estes tetos são só rede de segurança.
    // (25/11: o corte em 24 mil jogava fora o pedido da pessoa e as regras quando havia muitas tarefas.)
    let p: String = p.chars().take(80000).collect();
    let sys = system.map(|s| s.trim().chars().take(40000).collect::<String>()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Você é o Comando do Starfork. Responda somente com o JSON pedido.".to_string());
    // MODO ENXUTO (medido em 12/11: de ~18 s e ~46 mil tokens pra ~4,6 s e ~1,2 mil): sem ferramentas, sem os servidores
    // conectados (MCP), sem ganchos/ajustes do usuário, instrução própria no lugar da padrão e sem gravar sessão.
    // Modelo médio: escolher ações numa lista não precisa do maior. Roda numa pasta neutra (não carrega o CLAUDE.md do repo).
    let extra: Vec<String> = ["--strict-mcp-config", "--tools", "", "--system-prompt", sys.as_str(), "--setting-sources", "", "--no-session-persistence"].iter().map(|x| x.to_string()).collect();
    let tmp = std::env::temp_dir();
    ai_once::ai_once_as("comando", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &p, tier: ai_once::Tier::Capaz, claude_model: Some("claude-sonnet-5"), claude_extra: &extra, cwd: Some(tmp.as_path()), secs: 90 })
}
/// VIA RÁPIDA DO COMANDO (15/12, 89-comando-vivo.js): pedido curto e simples (abrir uma tarefa, ir pra uma tela, ver o que
/// espera a pessoa) não precisa do agente com ferramentas (mediana medida de 37 s por resposta). Uma chamada enxuta, com o
/// modelo rápido e um pedido pequeno, devolve UMA linha JSON com a ação; o front valida contra a lista do que é permitido
/// e, na dúvida, entrega ao agente. Mesmo modo enxuto do comando_plan (sem ferramentas, sem MCP, sem sessão).
#[tauri::command(async)]
pub(crate) fn comando_rapido(state: State<AppState>, prompt: String, system: String) -> Result<String, String> {
    let p: String = prompt.trim().chars().take(12000).collect();
    let sys: String = system.trim().chars().take(6000).collect();
    if p.is_empty() || sys.is_empty() { return Err("sem pedido".to_string()); }
    let extra: Vec<String> = ["--strict-mcp-config", "--tools", "", "--system-prompt", sys.as_str(), "--setting-sources", "", "--no-session-persistence"].iter().map(|x| x.to_string()).collect();
    let tmp = std::env::temp_dir();
    ai_once::ai_once_as("comando", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &p, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-5-5"), claude_extra: &extra, cwd: Some(tmp.as_path()), secs: 20 })
}
/// DIÁRIO DO COMANDO: cada pedido, o plano que saiu e se a pessoa confirmou ou disse "não é isso" — uma linha JSON por
/// evento em ~/.constellation/comando.jsonl (só nesta máquina). É a matéria-prima pra medir a assertividade.
#[tauri::command(async)]
pub(crate) fn comando_log(line: String) -> Result<(), String> {
    use std::io::Write;
    let l: String = line.trim().replace('\n', " ").chars().take(6000).collect();
    if l.is_empty() { return Ok(()); }
    let f = constellation_home().join("comando.jsonl");
    if let Ok(m) = std::fs::metadata(&f) { if m.len() > 2_000_000 { if let Ok(t) = std::fs::read_to_string(&f) { let keep: Vec<&str> = t.lines().rev().take(1500).collect(); let _ = std::fs::write(&f, keep.into_iter().rev().collect::<Vec<_>>().join("\n") + "\n"); } } }
    let mut o = std::fs::OpenOptions::new().create(true).append(true).open(&f).map_err(|e| e.to_string())?;
    writeln!(o, "{l}").map_err(|e| e.to_string())
}

/// COMANDO · PORTA-VOZ: o SEGUNDO agente da tarefa. Mora na pasta da branch, só LÊ (arquivos, git) e responde a quem
/// coordena — com sessão própria (lembra das conversas anteriores) e acionado só quando o Comando precisa. O agente que
/// executa nunca é interrompido: nada é escrito no terminal dele.
pub(crate) static PORTAVOZ_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) const PORTAVOZ_SYS: &str = "Você é o PORTA-VOZ desta tarefa no Starfork: o segundo agente dela. Outro agente (o executor) trabalha nesta mesma pasta, talvez agora mesmo. Você NÃO altera nada: só lê (arquivos; git status/log/diff/show/branch/ls-remote; e o GitHub pelo gh, só consulta: gh pr list/view/checks/diff/status e gh run list/view) e responde a quem coordena a tarefa, em português. A cada pergunta você recebe o que o app sabe (pedido, requisitos com prova, plano, últimos passos e falas do executor). Confira no código e no git antes de afirmar; quando perguntarem de PR ou de CI, consulte o GitHub (gh pr list --head <branch>, e também branches derivadas que o executor tenha criado; gh pr checks <número>) e dê o link; só afirme o que viu e diga quando não conseguiu conferir. Seja curto: Markdown, no máximo 12 linhas. Quando a pergunta for sobre estado ou prontidão, use: **Veredito** (uma frase) · **Feito** (com arquivos) · **Falta** (agrupe e conte) · **Impede a entrega**. Nas outras, responda direto.";
#[tauri::command(async)]
pub(crate) fn comando_portavoz_stop() -> Result<bool, String> { Ok(stop_slot(&PORTAVOZ_PID)) }
#[tauri::command(async)]
pub(crate) fn comando_portavoz(app: tauri::AppHandle, state: State<AppState>, task_id: String, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("comando_portavoz", comando_portavoz_inner(app, state, task_id, prompt, session_id, model))
}
pub(crate) fn comando_portavoz_inner(app: tauri::AppHandle, state: State<AppState>, task_id: String, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    let prompt: String = prompt.trim().chars().take(24000).collect();
    if prompt.is_empty() { return Err("sem pergunta".to_string()); }
    let wt: String = {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&db)?;
        conn.query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get::<_, Option<String>>(0)).map_err(|e| e.to_string())?.unwrap_or_default()
    };
    let wt = PathBuf::from(wt.trim());
    if !wt_viva(&wt) { return Err("a pasta desta tarefa não está mais nesta máquina".to_string()); }
    // NUNCA grava sessão nem carrega os ajustes da pasta: os ganchos da worktree (.claude/settings.local.json) registram
    // a sessão de quem roda ali como a DA TAREFA — foi o que cegou o painel em 12/11. A memória do porta-voz vem no pedido.
    let _ = session_id;
    let session_id: Option<String> = None;
    let eng = chat_pick(&session_id).map_err(|e| repo_acesso::step("escolher a IA", e))?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("comando", eng, PORTAVOZ_SYS, &prompt, &session_id, &wt, 300, ChatStop::Slot(&PORTAVOZ_PID), "PORTAVOZ_STOPPED", &emit_activity(&app, "portavoz-activity"));
    }
    let claude = claude_bin();
    let mut args: Vec<String> = vec![
        "-p".to_string(), prompt,
        "--output-format".to_string(), "stream-json".to_string(), "--verbose".to_string(),
        "--system-prompt".to_string(), PORTAVOZ_SYS.to_string(),
        "--setting-sources".to_string(), "".to_string(), "--strict-mcp-config".to_string(), "--no-session-persistence".to_string(),
        "--tools".to_string(), "Read,Grep,Glob,LS,Bash".to_string(),
        "--allowedTools".to_string(), "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*),Bash(git branch:*),Bash(git ls-remote:*),Bash(gh pr view:*),Bash(gh pr list:*),Bash(gh pr checks:*),Bash(gh pr diff:*),Bash(gh pr status:*),Bash(gh run list:*),Bash(gh run view:*)".to_string(),
    ];
    push_model(&mut args, &model);
    let mut cmd = claude_cmd(&claude);
    cmd.args(&args).current_dir(&wt);
    run_claude_stream(&app, cmd, &PORTAVOZ_PID, "PORTAVOZ_STOPPED", 300, "portavoz-activity", usage_ledger::Tag::new("comando", &wt, &model, &session_id))
}

// ---------- COMANDO · AGENTE (25/11): o chat deixa de ser "frase → plano" e vira um agente com ferramentas ----------
// O `claude` roda com UM servidor MCP nosso (comando-mcp.mjs: buscar, ver, agir, perguntar_agente). Cada chamada de
// ferramenta vira um arquivo na PONTE (~/.constellation/comando-agente/ponte); o front lê (comando_ponte_ler), executa
// com as mesmas funções das telas e devolve (comando_ponte_responder). A conversa tem memória (sessão do claude).
pub(crate) static AGENTE_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) const COMANDO_MCP_JS: &str = include_str!("../comando-mcp.mjs");
pub(crate) fn comando_agente_dir() -> PathBuf { PathBuf::from(home_dir_s()).join(".constellation").join("comando-agente") }
/// A ponte da RODADA em curso (…/ponte/<rodada>). Cada resposta do agente tem a sua: pedido escrito por um agente de uma
/// rodada anterior (órfão) cai numa pasta que ninguém mais lê — nunca é executado como se fosse da rodada nova.
pub(crate) static PONTE_ATUAL: Mutex<Option<PathBuf>> = Mutex::new(None);
pub(crate) fn comando_ponte_raiz() -> PathBuf { comando_agente_dir().join("ponte") }
pub(crate) fn comando_ponte_dir() -> PathBuf { PONTE_ATUAL.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| comando_ponte_raiz().join("parada")) }
/// AGENTE ÓRFÃO (02/12, uso real): o app fechou no meio de uma resposta e o `claude` do Comando seguiu vivo por 28 min,
/// gastando IA e com um pedido pendurado na ponte. Antes de subir um agente novo (e quando o app abre), encerra qualquer
/// `claude` que ainda esteja rodando com a configuração do agente do Comando — só ele usa esse arquivo.
pub(crate) fn comando_mata_orfaos(agente: &Path) -> usize {
    #[cfg(unix)]
    {
        let alvo = agente.join("mcp.json").to_string_lossy().to_string();
        let Ok(o) = Command::new("ps").args(["-axo", "pid=,command="]).output() else { return 0 };
        let eu = std::process::id() as i32; let mut n = 0;
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            let l = l.trim_start(); let Some((pid, cmd)) = l.split_once(' ') else { continue };
            let Ok(pid) = pid.trim().parse::<i32>() else { continue };
            if pid <= 1 || pid == eu || !cmd.contains(&alvo) || !cmd.contains("--mcp-config") { continue; }
            signal_group(pid, procsig::KILL); unsafe_kill_um(pid); n += 1;
        }
        n
    }
    #[cfg(not(unix))]
    { let _ = agente; 0 }
}
/// O órfão pode não ser líder de grupo (subiu por outro caminho): além do grupo, o próprio processo.
#[cfg(unix)]
pub(crate) fn unsafe_kill_um(pid: i32) { let _ = Command::new("kill").args(["-9", &pid.to_string()]).output(); }
pub(crate) fn ponte_id_ok(id: &str) -> bool { !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') }
#[tauri::command(async)]
pub(crate) fn comando_agente_stop() -> Result<bool, String> { Ok(stop_slot(&AGENTE_PID)) }
#[tauri::command(async)]
pub(crate) fn comando_agente(app: tauri::AppHandle, prompt: String, system: String, acoes: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("comando_agente", comando_agente_inner(app, prompt, system, acoes, session_id, model))
}
pub(crate) fn comando_agente_inner(app: tauri::AppHandle, prompt: String, system: String, acoes: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    let prompt: String = prompt.trim().chars().take(60000).collect();
    if prompt.is_empty() { return Err("sem pedido".to_string()); }
    let session_id = session_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let eng = chat_pick(&session_id).map_err(|e| repo_acesso::step("escolher a IA", e))?;
    if eng != ai_once::AiEngine::Claude { return Err("AGENTE_SO_CLAUDE".to_string()); } // o front cai no planejador de uma chamada
    let dir = comando_agente_dir();
    // nenhum agente antigo fica vivo, e a ponte desta rodada é só dela
    let orf = comando_mata_orfaos(&dir); if orf > 0 { web_log(format!("[agente] encerrei {orf} agente(s) do Comando que tinham ficado de uma rodada anterior")); }
    let _ = std::fs::remove_dir_all(comando_ponte_raiz());
    let ponte = comando_ponte_raiz().join(format!("r{}", now_ms()));
    std::fs::create_dir_all(&ponte).map_err(|e| e.to_string())?;
    *PONTE_ATUAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(ponte.clone());
    let mcp_js = dir.join("comando-mcp.mjs");
    std::fs::write(&mcp_js, COMANDO_MCP_JS).map_err(|e| e.to_string())?;
    let cfg = serde_json::json!({ "mcpServers": { "starfork": { "command": node_bin(), "args": [mcp_js.to_string_lossy()], "env": { "STARFORK_PONTE": ponte.to_string_lossy(), "STARFORK_ACOES": acoes.chars().take(12000).collect::<String>() } } } });
    let cfg_path = dir.join("mcp.json");
    std::fs::write(&cfg_path, cfg.to_string()).map_err(|e| e.to_string())?;
    let claude = claude_bin();
    let sys: String = system.trim().chars().take(40000).collect();
    let mut args: Vec<String> = vec![
        "-p".to_string(), prompt,
        "--output-format".to_string(), "stream-json".to_string(), "--verbose".to_string(),
        "--system-prompt".to_string(), sys,
        "--setting-sources".to_string(), "".to_string(), "--strict-mcp-config".to_string(),
        "--mcp-config".to_string(), cfg_path.to_string_lossy().to_string(),
        // ANEXOS (02/12): a única ferramenta do próprio claude é o Read, e ele só lê DENTRO da pasta do agente (cwd) — é lá
        // que comando_anexos põe o que a pessoa anexou. Fora dela o modo sem tela nega a leitura (Read não entra no allowedTools).
        "--tools".to_string(), "Read".to_string(),
        "--allowedTools".to_string(), "mcp__starfork__buscar,mcp__starfork__ver,mcp__starfork__agir,mcp__starfork__perguntar_agente,mcp__starfork__olhar_pagina".to_string(),
    ];
    if let Some(sid) = &session_id { args.push("--resume".to_string()); args.push(sid.clone()); }
    push_model(&mut args, &model);
    let mut cmd = claude_cmd(&claude);
    // pasta fixa e neutra: a sessão do claude é guardada por pasta (precisa ser a mesma pra retomar) e não carrega CLAUDE.md de repo nenhum
    cmd.args(&args).current_dir(&dir).env("MCP_TOOL_TIMEOUT", "900000").env("MCP_TIMEOUT", "20000");
    run_claude_stream(&app, cmd, &AGENTE_PID, "AGENTE_STOPPED", 1200, "comando-agente-activity", usage_ledger::Tag::new("comando", &dir, &model, &session_id))
}
/// PENDÊNCIAS da pessoa (09/12): as anotações do que ELA tem pra fazer, ditas ao Comando. Um arquivo só, dela, nesta
/// máquina (~/.constellation/pendencias.json). A tela e o agente leem e gravam a lista inteira; aqui só se garante que
/// o que entra é uma lista de tamanho razoável e que a gravação não deixa o arquivo pela metade.
pub(crate) fn pendencias_arquivo() -> PathBuf { PathBuf::from(home_dir_s()).join(".constellation").join("pendencias.json") }
#[tauri::command(async)]
pub(crate) fn pendencias_ler() -> Vec<serde_json::Value> {
    std::fs::read_to_string(pendencias_arquivo()).ok().and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok()).unwrap_or_default()
}
#[tauri::command(async)]
pub(crate) fn pendencias_gravar(itens: Vec<serde_json::Value>) -> Result<usize, String> {
    let itens: Vec<serde_json::Value> = itens.into_iter().filter(|v| v.is_object() && v.get("id").and_then(|x| x.as_str()).is_some_and(|x| !x.is_empty())).take(500).collect();
    let txt = serde_json::to_string(&itens).map_err(|e| e.to_string())?;
    if txt.len() > 1_500_000 { return Err("as pendências ficaram grandes demais pra guardar".into()); }
    let f = pendencias_arquivo();
    if let Some(d) = f.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, txt).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())?;
    Ok(itens.len())
}
/// ANEXOS DO COMANDO: copia o que a pessoa anexou no chat pra pasta do agente (…/comando-agente/anexos), que é o único
/// lugar que ele consegue ler. Devolve, na mesma ordem, o caminho relativo de cada um ("anexos/print.png"; "" = não deu).
/// Só as 60 cópias mais novas ficam.
#[tauri::command(async)]
pub(crate) fn comando_anexos(paths: Vec<String>) -> Result<Vec<String>, String> {
    comando_anexos_em(&comando_agente_dir(), &paths)
}
pub(crate) fn comando_anexos_em(agente: &Path, paths: &[String]) -> Result<Vec<String>, String> {
    let dir = agente.join("anexos");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for p in paths.iter().take(20) {
        let src = PathBuf::from(p);
        let ok = src.is_file() && std::fs::metadata(&src).map(|m| m.len() <= 25_000_000).unwrap_or(false);
        if !ok { out.push(String::new()); continue; }
        let base = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "anexo".into());
        let name = attachment_name(&dir, &base);
        match std::fs::copy(&src, dir.join(&name)) { Ok(_) => out.push(format!("anexos/{name}")), Err(_) => out.push(String::new()) }
    }
    // poda: fica o que acabou de entrar + os mais novos, até 60
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut fs: Vec<(std::time::SystemTime, PathBuf)> = rd.flatten().filter_map(|e| { let p = e.path(); let t = e.metadata().ok()?.modified().ok()?; p.is_file().then_some((t, p)) }).collect();
        fs.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, f) in fs.into_iter().skip(60) { let _ = std::fs::remove_file(f); }
    }
    Ok(out)
}
// ---------- ARQUIVOS DO COMPUTADOR (11/12) ----------
// O agente do Comando só enxerga a pasta dele. Pra "veja o xls que está em Downloads" ele ganhou duas leituras:
// listar uma pasta da PESSOA e trazer UM arquivo pro alcance dele. Só dentro da pasta pessoal, nunca em pasta
// oculta (.ssh, .aws, .config…) nem em ~/Library — é onde moram chaves e senhas.
/// "Downloads", "/Downloads", "~/Downloads/x.xls", "documentos" → caminho real dentro da pasta pessoal. Puro (não toca o disco).
pub(crate) fn comando_caminho(home: &Path, entrada: &str) -> Result<PathBuf, String> {
    let e = entrada.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`');
    if e.is_empty() { return Err("diga a pasta ou o arquivo (ex.: Downloads)".into()); }
    let h = home.display().to_string();
    let rel = if let Some(r) = e.strip_prefix("~/") { r.to_string() } else if e == "~" { String::new() }
        else if let Some(r) = e.strip_prefix(&format!("{h}/")) { r.to_string() } else if e == h { String::new() }
        else { e.trim_start_matches('/').to_string() };
    let mut partes: Vec<String> = Vec::new();
    for (i, p) in rel.split('/').filter(|x| !x.is_empty()).enumerate() {
        if p == "." { continue; }
        if p == ".." { return Err("caminho com “..” não é aceito".into()); }
        if p.starts_with('.') { return Err("pastas e arquivos ocultos (que começam com ponto) ficam fora do alcance".into()); }
        let nome = if i == 0 { match p.to_lowercase().as_str() {
            "downloads" | "download" | "transferências" | "transferencias" => "Downloads".to_string(),
            "desktop" | "mesa" | "área de trabalho" | "area de trabalho" => "Desktop".to_string(),
            "documents" | "documentos" => "Documents".to_string(),
            "library" | "biblioteca" => return Err("a pasta Library (dados e chaves dos apps) fica fora do alcance".into()),
            _ => p.to_string() } } else { p.to_string() };
        partes.push(nome);
    }
    Ok(partes.iter().fold(home.to_path_buf(), |a, p| a.join(p)))
}
/// O caminho REAL (atalhos resolvidos) tem que continuar dentro da pasta pessoal e fora de pasta oculta/Library:
/// um atalho em Downloads apontando pra ~/.ssh ou /etc não vira porta dos fundos.
pub(crate) fn comando_real(home: &Path, p: &Path) -> Result<PathBuf, String> {
    let (h, real) = (home.canonicalize().map_err(|e| e.to_string())?, p.canonicalize().map_err(|_| format!("não achei {}", p.display()))?);
    let rel = real.strip_prefix(&h).map_err(|_| "esse caminho aponta pra fora da sua pasta pessoal".to_string())?;
    if rel.components().next().map(|c| c.as_os_str() == "Library").unwrap_or(false) || rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) { return Err("esse caminho aponta pra uma pasta fora do alcance (oculta ou Library)".into()); }
    Ok(real)
}
#[derive(Serialize)]
pub(crate) struct ComandoItem { nome: String, caminho: String, pasta: bool, tamanho: u64, mexido: u64 }
/// O que tem numa pasta da pessoa: mais novos primeiro, até 80; `filtro` = pedaço do nome (ex.: "xls").
#[tauri::command(async)]
pub(crate) fn comando_pasta(pasta: String, filtro: Option<String>) -> Result<Vec<ComandoItem>, String> {
    comando_pasta_em(Path::new(&home_dir_s()), &pasta, filtro.as_deref())
}
pub(crate) fn comando_pasta_em(home: &Path, pasta: &str, filtro: Option<&str>) -> Result<Vec<ComandoItem>, String> {
    let dir = comando_caminho(home, pasta)?;
    if !dir.is_dir() { return Err(format!("não achei a pasta {}", dir.display())); }
    let dir = comando_real(home, &dir)?;
    let f = filtro.unwrap_or("").trim().to_lowercase();
    let mut itens: Vec<ComandoItem> = std::fs::read_dir(&dir).map_err(|e| format!("não consegui abrir {}: {e}", dir.display()))?.flatten().filter_map(|e| {
        let nome = e.file_name().to_string_lossy().to_string();
        if nome.starts_with('.') || (!f.is_empty() && !nome.to_lowercase().contains(&f)) { return None; }
        let m = e.metadata().ok()?;
        let mexido = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
        Some(ComandoItem { caminho: e.path().display().to_string(), nome, pasta: m.is_dir(), tamanho: if m.is_dir() { 0 } else { m.len() }, mexido })
    }).collect();
    itens.sort_by(|a, b| b.mexido.cmp(&a.mexido));
    itens.truncate(80);
    Ok(itens)
}
/// Traz UM arquivo da pessoa pro alcance do agente (cópia em anexos/) e o descreve como um anexo: texto e planilha
/// já vêm lidos; imagem e PDF o agente abre pelo caminho relativo devolvido em `rel`.
#[tauri::command(async)]
pub(crate) fn comando_arquivo(caminho: String) -> Result<Attachment, String> {
    comando_arquivo_em(Path::new(&home_dir_s()), &comando_agente_dir(), &caminho)
}
pub(crate) fn comando_arquivo_em(home: &Path, agente: &Path, caminho: &str) -> Result<Attachment, String> {
    let src = comando_caminho(home, caminho)?;
    if !src.is_file() { return Err(format!("não achei o arquivo {}", src.display())); }
    let src = comando_real(home, &src)?;
    if std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0) > 25_000_000 { return Err("arquivo maior que 25 MB".into()); }
    let rels = comando_anexos_em(agente, &[src.display().to_string()])?;
    let rel = rels.into_iter().next().filter(|r| !r.is_empty()).ok_or("não consegui copiar o arquivo")?;
    let dest = agente.join(&rel);
    let nome = src.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| "arquivo".into());
    let mut a = describe_attachment(&dest, nome, rel)?;
    a.data_url = None; // a miniatura não vai pro agente
    Ok(a)
}
#[cfg(test)]
mod comando_arquivos_tests {
    use super::*;
    #[test]
    fn caminho_fica_na_pasta_pessoal_e_fora_do_que_guarda_chaves() {
        let h = Path::new("/Users/fulana");
        let ok = |e: &str| comando_caminho(h, e).unwrap().display().to_string();
        assert_eq!(ok("Downloads"), "/Users/fulana/Downloads");
        assert_eq!(ok("/Downloads"), "/Users/fulana/Downloads", "a pessoa escreve /Downloads querendo a dela");
        assert_eq!(ok("downloads/Relatorio Final.xls"), "/Users/fulana/Downloads/Relatorio Final.xls");
        assert_eq!(ok("~/Documents/a.pdf"), "/Users/fulana/Documents/a.pdf");
        assert_eq!(ok("/Users/fulana/Desktop"), "/Users/fulana/Desktop");
        assert_eq!(ok("documentos"), "/Users/fulana/Documents");
        assert_eq!(ok("`mesa`"), "/Users/fulana/Desktop");
        for ruim in ["", "~/.ssh/id_rsa", ".aws", "Downloads/../.ssh", "Library/Keychains", "~/Library", "Documents/.env"] {
            assert!(comando_caminho(h, ruim).is_err(), "tinha que recusar {ruim:?}");
        }
        // caminho de OUTRA pessoa/sistema cai dentro da pasta pessoal (não escapa): /etc/passwd → ~/etc/passwd
        assert_eq!(ok("/etc/passwd"), "/Users/fulana/etc/passwd");
    }
    #[test]
    fn lista_a_pasta_filtra_e_traz_o_arquivo_lido() {
        let d = std::env::temp_dir().join(format!("sf-cmd-arq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (home, ag) = (d.join("casa"), d.join("agente"));
        std::fs::create_dir_all(home.join("Downloads").join("sub")).unwrap();
        std::fs::write(home.join("Downloads").join("pedidos.csv"), "cliente;total\nLoja A;10\n").unwrap();
        std::fs::write(home.join("Downloads").join("foto.png"), b"x").unwrap();
        std::fs::write(home.join("Downloads").join(".oculto"), b"x").unwrap();
        let todos = comando_pasta_em(&home, "/Downloads", None).unwrap();
        let nomes: Vec<&str> = todos.iter().map(|i| i.nome.as_str()).collect();
        assert!(nomes.contains(&"pedidos.csv") && nomes.contains(&"foto.png") && nomes.contains(&"sub") && !nomes.contains(&".oculto"), "{nomes:?}");
        assert!(todos.iter().find(|i| i.nome == "sub").unwrap().pasta);
        let so = comando_pasta_em(&home, "downloads", Some("CSV")).unwrap();
        assert_eq!(so.len(), 1); assert_eq!(so[0].tamanho, 24);
        assert!(comando_pasta_em(&home, "NaoExiste", None).is_err());
        let a = comando_arquivo_em(&home, &ag, "Downloads/pedidos.csv").unwrap();
        assert_eq!(a.kind, "text"); assert!(a.text.as_deref().unwrap().contains("Loja A")); assert!(a.rel.starts_with("anexos/pedidos"));
        assert!(ag.join(&a.rel).is_file(), "a cópia fica na pasta do agente");
        assert!(comando_arquivo_em(&home, &ag, "Downloads/sub").is_err(), "pasta não é arquivo");
        assert!(comando_arquivo_em(&home, &ag, "Downloads/.oculto").is_err());
        #[cfg(unix)]
        { std::fs::create_dir_all(home.join(".ssh")).unwrap(); std::fs::write(home.join(".ssh").join("chave"), b"segredo").unwrap(); std::fs::write(d.join("fora.txt"), b"fora").unwrap();
          std::os::unix::fs::symlink(home.join(".ssh").join("chave"), home.join("Downloads").join("atalho.txt")).unwrap();
          std::os::unix::fs::symlink(d.join("fora.txt"), home.join("Downloads").join("fora.txt")).unwrap();
          assert!(comando_arquivo_em(&home, &ag, "Downloads/atalho.txt").is_err(), "atalho pra pasta oculta não passa");
          assert!(comando_arquivo_em(&home, &ag, "Downloads/fora.txt").is_err(), "atalho pra fora da pasta pessoal não passa"); }
        let _ = std::fs::remove_dir_all(&d);
    }
}
#[cfg(all(test, unix))]
mod comando_orfao_tests {
    use super::*;
    #[test]
    fn encerra_o_agente_antigo_e_so_ele() {
        let d = std::env::temp_dir().join(format!("sf-cmd-orfao-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
        let sobe = |cfg: &Path| Command::new("sh").args(["-c", "sleep 60; true", "claude-de-mentira", "--mcp-config"]).arg(cfg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut orfao = sobe(&d.join("mcp.json")); let mut outro = sobe(&d.join("outra-pasta").join("mcp.json"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(comando_mata_orfaos(&d), 1, "só o que usa a configuração DESTA pasta");
        let morreu = (0..40).any(|_| { std::thread::sleep(std::time::Duration::from_millis(50)); orfao.try_wait().ok().flatten().is_some() });
        assert!(morreu, "o agente antigo tinha que morrer");
        assert!(outro.try_wait().unwrap().is_none(), "processo de outra pasta não pode ser tocado");
        let _ = outro.kill(); let _ = outro.wait();
        assert_eq!(comando_mata_orfaos(&d), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
#[cfg(test)]
mod comando_anexos_tests {
    use super::*;
    #[test]
    fn copia_pra_pasta_do_agente_sem_colidir_e_ignora_o_que_nao_existe() {
        let d = std::env::temp_dir().join(format!("sf-cmd-anexos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("orig")).unwrap();
        let a = d.join("orig").join("Print do Bug.png"); std::fs::write(&a, b"png-de-mentira").unwrap();
        let ag = d.join("agente");
        let r = comando_anexos_em(&ag, &[a.display().to_string(), d.join("nao-existe.txt").display().to_string(), a.display().to_string()]).unwrap();
        assert_eq!(r.len(), 3); assert_eq!(r[1], "", "arquivo que não existe não quebra os outros");
        assert!(r[0].starts_with("anexos/") && r[0].ends_with(".png") && !r[0].contains(' '), "{}", r[0]);
        assert_ne!(r[0], r[2], "o mesmo nome de novo ganha sufixo, não sobrescreve");
        assert_eq!(std::fs::read(ag.join(&r[0])).unwrap(), b"png-de-mentira");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn so_as_mais_novas_ficam() {
        let d = std::env::temp_dir().join(format!("sf-cmd-anexos-poda-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("orig")).unwrap();
        let ag = d.join("agente");
        for lote in 0..4 { let ps: Vec<String> = (0..20).map(|i| { let f = d.join("orig").join(format!("a{lote}-{i}.txt")); std::fs::write(&f, b"x").unwrap(); f.display().to_string() }).collect(); comando_anexos_em(&ag, &ps).unwrap(); }
        assert_eq!(std::fs::read_dir(ag.join("anexos")).unwrap().count(), 60);
        let _ = std::fs::remove_dir_all(&d);
    }
}
/// OLHAR A PÁGINA (25/11): fotografa e lê o HTML renderizado de uma página do ambiente LOCAL da tarefa, com um navegador
/// sem janela (Chrome/Edge/Brave/Chromium já instalado). A foto e o HTML ficam em <worktree>/.cardume/olhar/ pro
/// porta-voz da tarefa abrir junto com o código. Só endereço local (o mesmo crivo da prévia).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PaginaFoto { png: String, html: String, navegador: String }
pub(crate) fn navegador_sem_janela() -> Option<(String, String)> {
    let cands: [(&str, &str); 5] = [
        ("Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), ("Edge", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        ("Brave", "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"), ("Chromium", "/Applications/Chromium.app/Contents/MacOS/Chromium"), ("Chrome", "/usr/bin/google-chrome"),
    ];
    if let Ok(p) = std::env::var("STARFORK_NAVEGADOR") { if PathBuf::from(&p).is_file() { return Some(("navegador".to_string(), p)); } }
    cands.iter().find(|(_, p)| PathBuf::from(p).is_file()).map(|(n, p)| (n.to_string(), p.to_string()))
}
pub(crate) fn roda_com_teto(mut cmd: Command, secs: u64) -> Result<Vec<u8>, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take();
    let leitor = std::thread::spawn(move || { let mut b = Vec::new(); if let Some(o) = out.as_mut() { use std::io::Read; let _ = o.read_to_end(&mut b); } b });
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() { Ok(Some(_)) => break, Ok(None) => {}, Err(e) => return Err(e.to_string()) }
        if t0.elapsed().as_secs() > secs { let _ = child.kill(); let _ = child.wait(); return Err("o navegador demorou demais pra carregar a página".to_string()); }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    Ok(leitor.join().unwrap_or_default())
}
/// Nome de voz do WebView → nome que o `say` aceita. Igual = usa; senão casa pelo 1º nome ("Luciana (Enhanced)" ↔
/// "Luciana (Aprimorada)"), preferindo a variante melhor quando o pedido era de uma. Sem par: None (o app usa a do sistema).
pub(crate) fn fala_voz_do_say(lista: &str, pedida: &str) -> Option<String> {
    let nomes: Vec<String> = lista.lines().filter_map(|l| {
        // "Luciana             pt_BR    # Olá…"  ·  "Eddy (Português (Brasil)) pt_BR    # …"
        let antes = l.split('#').next().unwrap_or("").trim_end();
        let corte = antes.rfind(char::is_whitespace)?;
        let nome = antes[..corte].trim();
        if nome.is_empty() { None } else { Some(nome.to_string()) }
    }).collect();
    let pedida = pedida.trim();
    let melhor = |n: &str| { let l = n.to_lowercase(); l.contains("premium") || l.contains("enhanced") || l.contains("aprimorad") || l.contains("melhorad") };
    if pedida.is_empty() {
        // sem pedido: a melhor em português do Brasil — variante melhor, depois a natural (sem "(…)" de brincadeira)
        let br: Vec<String> = lista.lines().filter_map(|l| {
            let antes = l.split('#').next().unwrap_or("").trim_end();
            let corte = antes.rfind(char::is_whitespace)?;
            if antes[corte..].trim() != "pt_BR" { return None; }
            let nome = antes[..corte].trim();
            if nome.is_empty() { None } else { Some(nome.to_string()) }
        }).collect();
        return br.iter().find(|n| melhor(n)).or(br.iter().find(|n| !n.contains('('))).or(br.first()).cloned();
    }
    if let Some(n) = nomes.iter().find(|n| n.as_str() == pedida) { return Some(n.clone()); }
    let base = |n: &str| n.split(['(', ' ']).next().unwrap_or("").to_lowercase();
    let b = base(pedida);
    if b.is_empty() { return None; }
    let cand: Vec<&String> = nomes.iter().filter(|n| base(n) == b).collect();
    cand.iter().find(|n| melhor(n) == melhor(pedida)).or(cand.first()).map(|n| (*n).clone())
}

/// A FALA do Comando com tratamento: o `say` do macOS grava a voz num WAV (nada sai da máquina) e o app aplica os
/// filtros antes de tocar. Devolve o WAV em base64. Fora do macOS ou sem a voz: erro → o app fala pelo WebView.
#[tauri::command(async)]
pub(crate) fn comando_fala(texto: String, voz: String, ritmo: u32) -> Result<String, String> {
    if !cfg!(target_os = "macos") { return Err("FALA_SO_MAC".into()); }
    let texto: String = texto.chars().map(|c| if c.is_control() { ' ' } else { c }).take(900).collect();
    let texto = texto.trim().to_string();
    if texto.is_empty() { return Err("sem texto pra falar".into()); }
    let lista = Command::new("/usr/bin/say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let voz = fala_voz_do_say(&lista, &voz).ok_or("FALA_SEM_VOZ")?;
    let arq = std::env::temp_dir().join(format!("starfork-fala-{}-{}.wav", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let mut cmd = Command::new("/usr/bin/say");
    // o texto vai DEPOIS de `--`: nunca é lido como opção
    cmd.arg("-v").arg(&voz).arg("-r").arg(ritmo.clamp(120, 320).to_string()).arg("-o").arg(&arq).args(["--file-format=WAVE", "--data-format=LEI16@22050", "--"]).arg(&texto);
    let r = roda_com_teto(cmd, 25).map_err(|_| "a voz do sistema demorou demais".to_string());
    let bytes = std::fs::read(&arq);
    let _ = std::fs::remove_file(&arq);
    r?;
    let bytes = bytes.map_err(|_| "a voz do sistema não gravou o áudio".to_string())?;
    if bytes.len() < 1000 { return Err("a voz do sistema não gravou o áudio".into()); }
    Ok(base64_encode(&bytes))
}

/// VOZ NEURAL (15/12): o serviço OFICIAL de fala da Microsoft, com a chave da própria pessoa (cofre da conta). O texto da
/// resposta SAI da máquina — por isso só roda quando ela escolhe a voz Ultron e cadastra a chave; sem chave, o app fala local.
/// De propósito não usamos o endereço gratuito do navegador Edge: ele é travado pra outros programas.
pub(crate) const FALA_NEURAL_VOZ: &str = "pt-BR-AntonioNeural";
/// A região vira pedaço do endereço: só letras minúsculas e números, pra chave nunca ir pra outro servidor.
pub(crate) fn fala_neural_url(regiao: &str) -> Option<String> {
    let r = regiao.trim().to_lowercase();
    if r.len() < 3 || r.len() > 30 || !r.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) { return None; }
    Some(format!("https://{r}.tts.speech.microsoft.com/cognitiveservices/v1"))
}
/// Mesma receita de fala do Ultron: um pouco mais lenta e mais grave. O efeito metálico é do app (cmdVozUltron).
pub(crate) fn fala_neural_ssml(texto: &str) -> String {
    let t = texto.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;");
    format!("<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='pt-BR'><voice name='{FALA_NEURAL_VOZ}'><prosody rate='-6%' pitch='-12Hz'>{t}</prosody></voice></speak>")
}
pub(crate) fn fala_neural_em(url: &str, chave: &str, texto: &str) -> Result<Vec<u8>, String> {
    if chave.is_empty() || !chave.chars().all(|c| c.is_ascii_graphic()) { return Err("FALA_CHAVE_RECUSADA".into()); }
    let mut files = ai_once::TmpFiles(vec![]);
    let hdr = ai_once::tmp_private(&mut files, "fh", &format!("Ocp-Apim-Subscription-Key: {chave}\nContent-Type: application/ssml+xml\nX-Microsoft-OutputFormat: riff-24khz-16bit-mono-pcm\nUser-Agent: Starfork\n"))?;
    let body = ai_once::tmp_private(&mut files, "fb", &fala_neural_ssml(texto))?;
    let som = ai_once::tmp_private(&mut files, "fs", "")?;
    let mut c = Command::new("curl");
    c.args(ai_once::gateway_curl_args(url, &hdr, &body, 12)).arg("-o").arg(&som).args(["-w", "%{http_code}"]);
    let out = output_timeout(c, 15).map_err(|_| "FALA_SEM_REDE".to_string())?;
    let bytes = std::fs::read(&som).unwrap_or_default();
    match String::from_utf8_lossy(&out.stdout).trim() {
        "200" if out.status.success() && bytes.len() > 1000 && bytes.starts_with(b"RIFF") => Ok(bytes),
        "200" => Err("FALA_SEM_AUDIO".into()),
        "401" | "403" => Err("FALA_CHAVE_RECUSADA".into()),
        "429" => Err("FALA_COTA".into()),
        "" | "000" => Err("FALA_SEM_REDE".into()),
        n => Err(format!("FALA_HTTP_{n}")),
    }
}
#[tauri::command(async)]
pub(crate) fn comando_fala_neural(texto: String) -> Result<String, String> {
    let texto: String = texto.chars().map(|c| if c.is_control() { ' ' } else { c }).take(900).collect();
    let texto = texto.trim();
    if texto.is_empty() { return Err("sem texto pra falar".into()); }
    let chave = llm_env_get("AZURE_SPEECH_KEY").filter(|k| !k.is_empty()).ok_or("FALA_SEM_CHAVE")?;
    let url = fala_neural_url(&llm_env_get("AZURE_SPEECH_REGION").unwrap_or_default()).ok_or("FALA_SEM_CHAVE")?;
    Ok(base64_encode(&fala_neural_em(&url, &chave, texto)?))
}

#[tauri::command(async)]
pub(crate) fn comando_pagina_foto(state: State<AppState>, task_id: String, url: String) -> Result<PaginaFoto, String> {
    let url = url.trim().to_string();
    preview_host_port(&url).map_err(|_| "só olho páginas do ambiente local da tarefa (localhost)".to_string())?;
    let wt: String = {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&db)?;
        conn.query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get::<_, Option<String>>(0)).map_err(|e| e.to_string())?.unwrap_or_default()
    };
    let wt = PathBuf::from(wt.trim());
    if !wt_viva(&wt) { return Err("a pasta desta tarefa não está mais nesta máquina".to_string()); }
    let (nome, bin) = navegador_sem_janela().ok_or("PAGINA_SEM_NAVEGADOR: não achei Chrome, Edge, Brave nem Chromium instalado pra abrir a página sem janela")?;
    let dir = wt.join(".cardume").join("olhar");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // só as 6 fotos mais novas ficam (cada olhada gera um par png+html)
    if let Ok(rd) = std::fs::read_dir(&dir) { let mut fs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect(); fs.sort(); let n = fs.len(); if n > 12 { for f in &fs[..n - 12] { let _ = std::fs::remove_file(f); } } }
    let stamp = now_ms();
    let png = dir.join(format!("pagina-{stamp}.png")); let html = dir.join(format!("pagina-{stamp}.html"));
    let perfil = comando_agente_dir().join("navegador-perfil");
    let base = |extra: &[String]| { let mut c = Command::new(&bin);
        c.args(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--use-mock-keychain", "--password-store=basic", "--window-size=1440,1000", "--virtual-time-budget=8000"]) // sem chaveiro: não trava nem pede senha
            .arg(format!("--user-data-dir={}", perfil.to_string_lossy())).args(extra).arg(&url); c };
    roda_com_teto(base(&[format!("--screenshot={}", png.to_string_lossy())]), 45)?;
    if !png.is_file() { return Err("o navegador não conseguiu fotografar a página (ela respondeu?)".to_string()); }
    let dom = roda_com_teto(base(&["--dump-dom".to_string()]), 45).unwrap_or_default();
    let dom: String = String::from_utf8_lossy(&dom).chars().take(400_000).collect();
    std::fs::write(&html, dom).map_err(|e| e.to_string())?;
    Ok(PaginaFoto { png: png.to_string_lossy().to_string(), html: html.to_string_lossy().to_string(), navegador: nome })
}
/// Pedidos de ferramenta que o agente fez e o app ainda não pegou. Pegar = renomear pra .run (ninguém pega duas vezes).
#[tauri::command(async)]
pub(crate) fn comando_ponte_ler() -> Result<Vec<serde_json::Value>, String> {
    let ponte = comando_ponte_dir(); let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(&ponte) else { return Ok(out) };
    let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.ends_with(".req.json")).unwrap_or(false)).collect();
    files.sort();
    for f in files {
        let Ok(txt) = std::fs::read_to_string(&f) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { let _ = std::fs::remove_file(&f); continue };
        let run = PathBuf::from(f.to_string_lossy().replace(".req.json", ".run.json"));
        if std::fs::rename(&f, &run).is_ok() { out.push(v); }
    }
    Ok(out)
}
#[tauri::command(async)]
pub(crate) fn comando_ponte_responder(id: String, texto: String) -> Result<(), String> {
    if !ponte_id_ok(&id) { return Err("id inválido".to_string()); }
    let ponte = comando_ponte_dir();
    let tmp = ponte.join(format!("{id}.res.tmp")); let fin = ponte.join(format!("{id}.res.json"));
    std::fs::write(&tmp, serde_json::json!({ "texto": texto }).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &fin).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(ponte.join(format!("{id}.run.json")));
    Ok(())
}
