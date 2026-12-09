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
    if wt.as_os_str().is_empty() || !wt.is_dir() { return Err("a pasta desta tarefa não está mais nesta máquina".to_string()); }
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
    if wt.as_os_str().is_empty() || !wt.is_dir() { return Err("a pasta desta tarefa não está mais nesta máquina".to_string()); }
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
