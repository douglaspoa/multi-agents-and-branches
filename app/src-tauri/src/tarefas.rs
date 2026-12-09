// TAREFAS — criar, iniciar, responder, retrabalhar, reordenar e marcar o estado de uma tarefa.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Baixa um anexo do celular (Storage task-refs) pra .cardume/refs da worktree
/// da tarefa — o agente recebe o caminho e ABRE a imagem.
#[tauri::command(async)]
pub(crate) fn fetch_task_ref(state: State<AppState>, task_id: String, url: String, anon: String, token: String, path: String) -> Result<String, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("sem projeto aberto")?;
    let conn = open(&db)?;
    let wt: String = conn
        .query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let base = path.rsplit('/').next().unwrap_or("anexo.jpg").to_string();
    if base.contains("..") { return Err("nome inválido".into()); }
    let dir = PathBuf::from(&wt).join(".cardume").join("refs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&base);
    let mut c = Command::new("curl");
    c.args(["-fsS", "-o"]).arg(&dest)
        .arg(format!("{url}/storage/v1/object/task-refs/{path}"))
        .args(["-H", &format!("apikey: {anon}"), "-H", &format!("Authorization: Bearer {token}")]);
    let out = output_timeout(c, 60)?;
    if !out.status.success() {
        return Err(format!("download falhou: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(format!(".cardume/refs/{base}"))
}

/// Completa a SPEC da Nova demanda numa tacada só (sem conversa): pega o que o
/// humano já digitou e devolve título/objetivo/entregáveis/requisitos BEM
/// FORMADOS. Substitui o assistente lateral (frágil demais).
#[tauri::command(async)]
pub(crate) fn ai_spec(state: State<AppState>, title: String, objective: String, kind: String, guide: Option<String>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let draft = format!("Título (do humano, pode estar vazio): {title}\nDescrição/objetivo (do humano, pode estar vazio): {objective}\nTipo: {kind}");
    if title.trim().is_empty() && objective.trim().is_empty() {
        return Err("escreva pelo menos o título ou uma descrição — a IA completa o resto".into());
    }
    // guia de spec: .cardume/SPEC.md do repo vence; sem ele, vale o guia passado
    // pelo app (template da ORG ou o padrão do produto) — a IA sempre tem um norte
    let spec_guide = std::fs::read_to_string(PathBuf::from(&repo).join(".cardume").join("SPEC.md"))
        .map(|s| s.chars().take(3000).collect::<String>())
        .ok().filter(|s| !s.trim().is_empty())
        .or_else(|| guide.filter(|s| !s.trim().is_empty()).map(|s| s.chars().take(3000).collect()))
        .unwrap_or_default();
    let guide_block = if spec_guide.trim().is_empty() { String::new() } else {
        format!("\n\nGUIA DE SPEC DESTE REPO (regras do time — siga à risca; requisitos padrão daqui entram SEMPRE que se aplicarem):\n{spec_guide}\n")
    };
    // orientação ESPECÍFICA por categoria de issue — "gerar com IA" adapta ao tipo
    let kind_hint = match kind.as_str() {
        "fix" => "CATEGORIA: CORREÇÃO DE BUG. objective descreve o comportamento errado observado, onde acontece e o esperado. deliverables: a correção em si + prova (teste que falha antes e passa depois, ou print). requirements: critérios de que o bug sumiu (ex.: 'o export com +10k linhas conclui sem erro') e que nada regrediu.",
        "design" => "CATEGORIA: DESIGN/UX. objective descreve a tela/fluxo a desenhar, o público e as restrições. deliverables: o(s) artefato(s) de design (mockup navegável, especificação de estados, tokens). requirements: cobre estados vazio/carregando/erro, responsivo e acessibilidade — cada um verificável no artefato entregue. NÃO gere código.",
        "invest" => "CATEGORIA: INVESTIGAÇÃO. objective descreve o SINTOMA, onde/como reproduzir e desde quando; NÃO proponha solução. deliverables: um documento de investigação (causa-raiz com evidência) — 1 item só. requirements: 2 a 4 perguntas objetivas que a investigação PRECISA responder (ex.: 'qual query dobra a contagem no filtro hoje?').",
        "review" => "CATEGORIA: REVIEW. objective descreve o que revisar e o critério. deliverables: o parecer de review. requirements: os pontos que o review deve cobrir.",
        _ => "CATEGORIA: ENTREGA/FEATURE. deliverables são COISAS entregues (tela X, endpoint Y, doc Z), substantivos. requirements são critérios de aceite verificáveis.",
    };
    let prompt = format!(
        "Você monta a especificação de uma tarefa de engenharia a partir do rascunho do humano. Responda SOMENTE um objeto JSON (sem cerca de código, sem texto fora) com EXATAMENTE estas chaves:\n\
         {{\"title\": string, \"objective\": string, \"deliverables\": [string], \"requirements\": [string]}}\n\n\
         {kind_hint}\n\n\
         REGRAS DE QUALIDADE (obrigatórias):\n\
         - title: máx 70 caracteres, começa com verbo no infinitivo, específico.\n\
         - objective: 2 a 4 frases COMPLETAS em pt-BR — o que fazer, onde e por quê. Não copie o rascunho cru; escreva limpo.\n\
         - deliverables: itens que são COISAS entregues (substantivos), conforme a categoria acima.\n\
         - requirements: critérios VERIFICÁVEIS, cada um uma FRASE COMPLETA e independente (alguém consegue marcar ✓/✗ testando). PROIBIDO: fragmentos soltos, itens duplicando entregáveis, itens vagos tipo 'funcionar bem', itens com mais de uma exigência (quebre em dois).\n\
         - Tudo em pt-BR. NÃO invente escopo que o humano não pediu — complete e organize o que ele quis dizer.{guide_block}\n\
         Rascunho:\n{draft}"
    );
    let raw = ai_once::ai_once_as("nova-tarefa", Some(std::path::Path::new(&repo)), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: Some(&repo), secs: 60 })?;
    // parse robusto: do primeiro '{' ao último '}' (tolera lixo em volta)
    let s = raw.find('{').and_then(|a| raw.rfind('}').map(|b| &raw[a..=b])).ok_or("resposta sem JSON")?;
    let v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("JSON inválido da IA: {e}"))?;
    // sanidade: requisitos têm que ser frases (>= 15 chars), senão descarta o item
    let clean = |arr: &serde_json::Value, min: usize| -> Vec<String> {
        arr.as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| s.len() >= min && s.len() <= 200).collect()).unwrap_or_default()
    };
    Ok(serde_json::json!({
        "title": v["title"].as_str().unwrap_or("").trim(),
        "objective": v["objective"].as_str().unwrap_or("").trim(),
        "deliverables": clean(&v["deliverables"], 6),
        "requirements": clean(&v["requirements"], 15),
    }))
}

/// Grava a resposta do humano a uma pergunta pendente (write-path do app).
#[tauri::command(async)]
pub(crate) fn resolve_pending(state: State<AppState>, id: i64, answer: String) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    conn.execute(
        "UPDATE pending SET status='answered', answer=?1, resolved_at=?2 WHERE id=?3",
        params![answer, now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Pede um AJUSTE (rework) sobre um commit/etapa de uma tarefa já concluída:
/// enfileira o feedback e dispara `cardume rework <taskId>` (aplica via --resume).
#[tauri::command(async)]
pub(crate) fn rework_task(state: State<AppState>, task_id: String, text: String) -> Result<(), String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("feedback vazio".to_string());
    }
    // enfileira o feedback como instrução (reutiliza o mesmo mecanismo)
    add_instruction(state.clone(), task_id.clone(), text.clone())?;
    if term::is_terminal(&state, &task_id) {
        return term_route_after_takeover(&state, &task_id, "rework", "", false, None); // "pedir ajuste" na mesma sessão
    }
    let repo = repo_of(&state)?;
    let mut cmd = node_cmd();
    cmd.args([
        "--disable-warning=ExperimentalWarning",
        &cli_path(&repo),
        "rework",
        &task_id,
        "--repo",
        &repo.display().to_string(),
    ])
    .current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

/// Re-roda a tarefa do ZERO: mata o processo se estiver rodando, reseta a
/// worktree pro estado da base (descarta o trabalho parcial, preserva .cardume),
/// limpa os registros (eventos/claims/review/pendências/custo/diff) e re-executa
/// o time inteiro. Usado quando uma execução deu ruim (ex.: timeout sem implementar).
#[tauri::command(async)]
pub(crate) fn rerun_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    let repo = repo_of(&state)?;
    term::kill_task(&task_id);
    // 1) encerra o processo atual, se houver
    if let Some(p) = live_task_pid(&state, &task_id) {
        signal_group(p, procsig::CONT);
        signal_group(p, procsig::TERM);
        // espera morrer (o motor novo recusa rodar com o lock busy_pid de um processo vivo)
        for _ in 0..20 { if !pid_alive(p) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
        if pid_alive(p) { signal_group(p, procsig::KILL); std::thread::sleep(std::time::Duration::from_millis(200)); }
        if let Ok(mut m) = state.procs.lock() { m.remove(&task_id); }
    }
    // 2) worktree + base
    let (wt, base) = task_wt_base(&state, &task_id)?;
    // 3) reseta a worktree pro estado da base (clean -fd NÃO remove ignorados → .cardume fica)
    let _ = Command::new("git").arg("-C").arg(&wt).args(["reset", "--hard", &base]).output();
    let _ = Command::new("git").arg("-C").arg(&wt).args(["clean", "-fd"]).output();
    // 4) reseta os registros da tarefa (fresh run, preserva a task e o spec)
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let _ = conn.execute("UPDATE task SET done_roles=0, status='queued', session_id=NULL, busy_pid=NULL WHERE id=?1", params![task_id]);
    for tbl in ["event", "claim", "review", "pending", "cost", "diffstat"] {
        let _ = conn.execute(&format!("DELETE FROM {tbl} WHERE task_id=?1"), params![task_id]);
    }
    // 5) re-executa o time (modo terminal: sessão NOVA no terminal)
    if term::is_terminal(&state, &task_id) {
        term::open_task(&repo, &path, &task_id, 120, 34, false, None)?;
        return Ok(());
    }
    let mut cmd = node_cmd();
    cmd.args([
        "--disable-warning=ExperimentalWarning",
        &cli_path(&repo),
        "start",
        &task_id,
        "--repo",
        &repo.display().to_string(),
    ])
    .current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

/// "Chamar outro agente…" na revisão (src/revisao-alteracao.ts): ETAPA EXTRA com outro agente do time na MESMA branch.
/// Terminal vivo → a instrução entra na mesma sessão (`term-msg --kind stage`, o fim do turno fecha a etapa);
/// senão → `cardume etapa <tarefa> <agente>` (motor da tarefa, persona/skills do agente, teto conferido no motor).
#[tauri::command(async)]
pub(crate) fn extra_stage(state: State<AppState>, task_id: String, agent: String, note: Option<String>) -> Result<(), String> {
    let a = agent.trim().to_string();
    if a.is_empty() { return Err("escolha o agente".to_string()); }
    let n = note.unwrap_or_default().trim().to_string();
    if term::should_talk_in_terminal(&state, &task_id)? {
        return term::route(&state, &task_id, "stage", &n, false, Some(&a));
    }
    let repo = repo_of(&state)?;
    let mut cmd = node_cmd();
    cmd.args(["--disable-warning=ExperimentalWarning", &cli_path(&repo), "etapa", &task_id, &a, "--repo", &repo.display().to_string()]);
    if !n.is_empty() { cmd.arg("--msg"); cmd.arg(&n); }
    cmd.current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

/// Conversa com o agente numa tarefa pronta: retoma a sessão (--resume) por um
/// turno pra corrigir/entregar o que faltou (ex.: "teste na UI real e me dê os prints").
#[tauri::command(async)]
pub(crate) fn talk_task(state: State<AppState>, task_id: String, message: String, as_req: Option<bool>, agent: Option<String>) -> Result<(), String> {
    let repo = repo_of(&state)?;
    let m = message.trim().to_string();
    if m.is_empty() {
        return Err("mensagem vazia".to_string());
    }
    // MODO TERMINAL: conversa, mira/Prévia, "mostrar pro agente" e follow-up do celular vão pra sessão do CLI
    // AUTOMÁTICO→TERMINAL: tarefa Claude parada (inclusive as antigas, headless) retoma a sessão no PTY
    // (`claude --resume <sessão>`) — a aba Terminal substituiu a Conversa
    if term::should_talk_in_terminal(&state, &task_id)? {
        // tarefa de terminal com turno de FUNDO vivo (legado, ou a que estava rodando no deploy): assume e manda
        return term_route_after_takeover(&state, &task_id, "talk", &m, as_req.unwrap_or(false), None);
    }
    let mut cmd = node_cmd();
    cmd.args([
        "--disable-warning=ExperimentalWarning",
        &cli_path(&repo),
        "talk",
        &task_id,
        "--msg",
        &m,
        "--repo",
        &repo.display().to_string(),
    ]);
    if as_req.unwrap_or(false) {
        cmd.arg("--as-req");
    }
    if let Some(a) = agent {
        if !a.is_empty() {
            cmd.arg("--agent");
            cmd.arg(&a);
        }
    }
    cmd.current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

/// Enfileira uma instrução do humano no meio da execução — o orquestrador a
/// aplica (via --resume) ao fim do turno atual do agente.
#[tauri::command(async)]
pub(crate) fn add_instruction(state: State<AppState>, task_id: String, text: String) -> Result<(), String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("instrução vazia".to_string());
    }
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    conn.execute(
        "CREATE TABLE IF NOT EXISTS instruction (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, text TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open', created_at INTEGER NOT NULL, applied_at INTEGER)",
        [],
    )
    .map_err(|e| e.to_string())?;
    let now = now_ms();
    conn.execute(
        "INSERT INTO instruction (task_id, text, status, created_at) VALUES (?1, ?2, 'open', ?3)",
        params![task_id, t, now],
    )
    .map_err(|e| e.to_string())?;
    // registra no log da tarefa
    conn.execute(
        "INSERT INTO event (task_id, agent, role, ts, type, text, ok) VALUES (?1, 'você', NULL, ?2, 'note', ?3, 1)",
        params![task_id, now, format!("instrução enviada: {t}")],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Cria e dispara uma tarefa (detached) — roda o núcleo em background; o SQLite
/// é atualizado ao vivo. Tarefas paralelas se coordenam pelo mesmo state.sqlite.
/// Conselheiro aceito no new_task: só os dois que o app oferece (o motor confere par/versão a cada abertura).
pub(crate) fn advisor_flag(v: Option<&str>) -> Option<&'static str> {
    match v.map(|s| s.trim().to_ascii_lowercase()).as_deref() { Some("opus") => Some("opus"), Some("fable") => Some("fable"), _ => None }
}

/// PURA: o `--term-mode` que a criação grava. terminal → "terminal"; automático só quando foi ESCOLHA (pedido "auto"
/// ou o padrão "auto" de Ajustes); senão nada (ausente = decide no início, pelo padrão).
pub(crate) fn term_mode_arg(terminal: bool, explicit: Option<&str>, default: &str) -> Option<&'static str> {
    if terminal { Some("terminal") } else if explicit == Some("auto") || default == "auto" { Some("auto") } else { None }
}
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn new_task(
    state: State<AppState>,
    title: String,
    workflow: Option<String>,
    agents: Option<String>,
    engine: String,
    approval: String,
    owns: Option<String>,
    off: Option<String>,
    objective: Option<String>,
    deliverables: Option<Vec<String>>,
    requirements: Option<Vec<String>>,
    doc: Option<String>,
    proof: Option<bool>,
    start: Option<bool>,
    plan_approval: Option<String>,
    refs: Option<Vec<String>>,
    branch_type: Option<String>,
    issue: Option<String>,
    issue_url: Option<String>,
    base: Option<String>,
    tests: Option<bool>,
    auto_pr: Option<String>,
    pr_base: Option<String>,
    linked_to: Option<String>,
    model: Option<String>,
    models: Option<String>,
    light: Option<bool>,
    // tarefa SOB ÉPICO (estilo BMAD) — todos opcionais; cartão antigo não manda nenhum.
    // Tipados como Value de propósito: o front espalha `ct.spec` inteiro no payload, e um
    // `wave:"2"` ou `after:[0,1]` de um spec editado à mão NÃO pode derrubar o invoke inteiro.
    epic_id: Option<String>,
    verify: Option<String>,
    covers: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
    wave: Option<serde_json::Value>,
    boundaries: Option<serde_json::Value>,
    risk: Option<String>,
    hitl: Option<serde_json::Value>,
    epic_done_when: Option<serde_json::Value>,
    // ciclo da tarefa (mesa 03/10): tipo de entrega (codigo|pagina|pesquisa|documento) e teto escolhido no intake
    task_kind: Option<String>,
    budget_usd: Option<f64>,
    // "terminal" | "auto" — ausente = o padrão de Configurações ("modo das tarefas"); piloto/ondas/épico mandam "auto"
    term_mode: Option<String>,
    // CONSELHEIRO (advisor do Claude Code): "opus" | "fable"; o resto (null, "off") = desligado — src/advisor.ts
    advisor: Option<String>,
    // F5 · P14: a política da organização (Empresa) lida da nuvem pelo app — o motor aplica (revisor, teto máximo, portão)
    org_policy: Option<serde_json::Value>,
) -> Result<String, String> {
    // tolerante: lista de strings (números viram texto), wave numérica ou "2", hitl true/"true"
    let strs = |v: &Option<serde_json::Value>| -> Vec<String> {
        v.as_ref().and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| match x {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        }).filter(|s| !s.trim().is_empty()).collect()).unwrap_or_default()
    };
    let (covers, after, boundaries, done_when) = (strs(&covers), strs(&after), strs(&boundaries), strs(&epic_done_when));
    let wave: u32 = match &wave { Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) as u32, Some(serde_json::Value::String(s)) => s.trim().parse().unwrap_or(0), _ => 0 };
    let hitl = matches!(&hitl, Some(serde_json::Value::Bool(true))) || matches!(&hitl, Some(serde_json::Value::String(s)) if s == "true");
    let repo = repo_of(&state)?;
    if !repo_is_git(&repo.display().to_string()) {
        return Err("esta pasta não tem repositório git — cada demanda roda numa branch própria. Crie o repositório (botão \"criar repositório\" na barra lateral) e tente de novo.".into());
    }
    // id determinado no Rust (idempotente sob o slugify do CLI) pra já rastrear
    // o processo desta tarefa e permitir pausar/abortar.
    // Se o id já existe (ex.: entrega criada a partir de um design com o MESMO
    // título), sufixa -2, -3… — senão o INSERT do CLI falha silenciosamente.
    // Título que NÃO CABE no slug → a IA REFAZ o nome (decisão do Douglas:
    // nada de nome truncado); sem IA/offline, cai no corte em fronteira.
    let mut id = if slug_raw(&title).len() > 48 {
        ai_branch_name(&title, Some(&repo)).unwrap_or_else(|| slug_id(&title))
    } else {
        slug_id(&title)
    };
    {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = db {
            // READ_WRITE: com WAL, abrir read-only falha (não pode criar o -shm)
            if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(4000));
                let base = id.clone();
                let mut n = 1;
                // ocupado = tarefa com esse id OU pasta de trabalho com esse nome (sobra de tarefa apagada/outro épico):
                // a tarefa nova nunca reaproveita a worktree de outra (a branch livre o motor escolhe — git.freeBranch)
                let wt_dir = repo.join(".cardume").join("worktrees");
                while conn
                    .query_row("SELECT 1 FROM task WHERE id=?1", params![id], |_| Ok(()))
                    .is_ok()
                    || wt_dir.join(&id).exists()
                {
                    n += 1;
                    // o CLI re-slugifica o id e TRUNCA em 48 — o sufixo precisa
                    // caber, senão é cortado e o id volta a ser o duplicado.
                    let sfx = format!("-{n}");
                    let keep = 48usize.saturating_sub(sfx.len());
                    let mut b = base[..base.len().min(keep)].to_string();
                    while b.ends_with('-') {
                        b.pop();
                    }
                    id = format!("{b}{sfx}");
                }
            }
        }
    }
    let mut args = vec![
        "--disable-warning=ExperimentalWarning".to_string(),
        cli_path(&repo),
        "new".to_string(),
        "--id".to_string(),
        id.clone(),
        "--repo".to_string(),
        repo.display().to_string(),
        "--title".to_string(),
        title,
        "--engine".to_string(),
        engine,
        "--approve".to_string(),
        approval,
    ];
    push_opt(&mut args, "--workflow", &workflow);
    push_opt(&mut args, "--agents", &agents);
    push_opt(&mut args, "--owns", &owns);
    push_opt(&mut args, "--off", &off);
    push_opt(&mut args, "--objective", &objective);
    if let Some(ds) = &deliverables {
        for d in ds.iter().filter(|x| !x.is_empty()) {
            args.push("--deliverable".to_string());
            args.push(d.clone());
        }
    }
    if let Some(rs) = &requirements {
        // um flag por requisito: o join por vírgula quebrava "a, b e c" em três requisitos
        for r in rs.iter().filter(|x| !x.trim().is_empty()) {
            args.push("--requirement".to_string());
            args.push(r.clone());
        }
    }
    if let Some(d) = &doc {
        if !d.is_empty() {
            args.push("--artifact-doc".to_string());
            args.push(d.clone());
        }
    }
    if proof.unwrap_or(false) {
        args.push("--artifact-proof".to_string());
    }
    if start == Some(false) {
        args.push("--no-start".to_string());
    }
    if let Some(k) = task_kind.as_deref().filter(|k| ["codigo", "pagina", "pesquisa", "documento"].contains(k)) {
        args.push("--task-kind".to_string());
        args.push(k.to_string());
    }
    if let Some(b) = budget_usd.filter(|b| b.is_finite() && *b > 0.0) {
        args.push("--budget-usd-task".to_string());
        args.push(format!("{b}"));
    }
    // com tipo de entrega o Cadeado 1 (aprovar o plano) é fixo (K1) — o motor liga sozinho; "auto" não desliga
    if plan_approval.as_deref() == Some("review") {
        args.push("--plan-approval".to_string());
        args.push("review".to_string());
    }
    if let Some(rs) = &refs {
        for r in rs.iter().filter(|x| !x.is_empty()) {
            args.push("--ref".to_string());
            args.push(r.clone());
        }
    }
    push_opt(&mut args, "--branch-type", &branch_type);
    push_opt(&mut args, "--issue", &issue);
    push_opt(&mut args, "--issue-url", &issue_url);
    push_opt(&mut args, "--base", &base);
    push_opt(&mut args, "--model", &model);
    push_opt(&mut args, "--models", &models);
    if tests.unwrap_or(false) {
        args.push("--artifact-tests".to_string());
    }
    push_opt(&mut args, "--auto-pr", &auto_pr);
    push_opt(&mut args, "--pr-base", &pr_base);
    push_opt(&mut args, "--linked-to", &linked_to);
    if light.unwrap_or(false) { args.push("--light".to_string()); }
    // campos de épico → flags do CLI (um flag por item nas listas, como --requirement)
    push_opt(&mut args, "--epic-id", &epic_id);
    push_opt(&mut args, "--verify", &verify);
    for (flag, xs) in [("--cover", &covers), ("--after", &after), ("--boundary", &boundaries), ("--done-when", &done_when)] {
        for x in xs { args.push(flag.to_string()); args.push(x.clone()); }
    }
    if wave > 0 { args.push("--wave".to_string()); args.push(wave.to_string()); }
    push_opt(&mut args, "--risk", &risk);
    if hitl { args.push("--hitl".to_string()); }
    if let Some(a) = advisor_flag(advisor.as_deref()) { args.push("--advisor".to_string()); args.push(a.to_string()); }
    if let Some(p) = org_policy.as_ref().filter(|p| p.is_object()) {
        args.push("--org-policy".to_string());
        args.push(p.to_string());
    }
    // MODO DA TAREFA: terminal só pra motor com CLI interativo oficial (claude/codex); o resto segue automático
    let ek = args.iter().position(|a| a == "--engine").and_then(|i| args.get(i + 1)).map(|e| e.to_lowercase()).unwrap_or_default();
    // Codex no terminal = a pessoa ESCOLHEU terminal (beta antiga ou a tela nova) — o padrão novo é só do Claude
    let chosen = setting_get("taskMode").as_deref() == Some("terminal");
    // sem pedido explícito: a MESMA regra do início (term::starts_in_terminal) — rótulo só com o modelo ("opus") é Claude
    let terminal = match term_mode.as_deref() {
        Some("terminal") | Some("auto") => term::wants_terminal(term_mode.as_deref(), term::default_mode(), chosen, &ek),
        _ => term::starts_in_terminal(&serde_json::json!({ "engine": ek }), term::default_mode(), chosen),
    };
    // "auto" só fica GRAVADO quando é escolha (pedido explícito ou Ajustes › Automático) — gravado é respeitado em
    // todo início (term::starts_in_terminal); sem escolha fica AUSENTE e cada início decide pelo padrão daquele momento
    if let Some(m) = term_mode_arg(terminal, term_mode.as_deref(), term::default_mode()) {
        args.push("--term-mode".to_string());
        args.push(m.to_string());
    }
    // terminal: o CLI só CRIA (worktree, TASK.yaml); quem abre o terminal é o app, quando a criação termina
    let open_terminal = terminal && start != Some(false);
    if open_terminal { args.push("--no-start".to_string()); }

    let mut cmd = node_cmd();
    cmd.args(&args).current_dir(&repo);
    // saída do CLI vai pra um log — criação nunca mais falha em SILÊNCIO
    let log_dir = repo.join(".cardume").join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_path = log_dir.join(format!("new-{id}.log"));
    if let (Ok(o), Ok(e)) = (std::fs::File::create(&log_path), std::fs::File::create(log_dir.join(format!("new-{id}.err.log")))) {
        cmd.stdout(Stdio::from(o)).stderr(Stdio::from(e));
    }
    // rastreia só quando a tarefa realmente vai rodar (rascunho não tem processo)
    if open_terminal {
        let mut child = cmd.stdin(Stdio::null()).spawn().map_err(|e| format!("falha ao criar a tarefa: {e}"))?;
        let (repo2, id2) = (repo.clone(), id.clone());
        let db2 = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            if let Some(db) = db2 {
                if let Err(e) = term::open_task(&repo2, &db, &id2, 120, 34, false, None) {
                    web_log(format!("[term] não abri o terminal de {id2}: {e}"));
                    if let Ok(c) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                        let _ = c.execute("INSERT INTO event (task_id, agent, ts, type, text, ok) VALUES (?1, 'Sistema', ?2, 'error', ?3, 0)", params![id2, now_ms(), format!("não consegui abrir o terminal: {e}")]);
                    }
                }
            }
        });
    } else if start == Some(false) {
        cmd.stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("falha ao criar rascunho: {e}"))?;
    } else {
        spawn_tracked(&state, &id, cmd)?;
    }
    // confere que a tarefa NASCEU (o CLI é destacado): sem linha no banco em
    // ~6s, devolve o erro real do log em vez de fingir sucesso.
    {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = db {
            let mut born = false;
            // 6 s bastam num repositório pequeno; num grande, criar a pasta de trabalho passa disso e o app dizia "não foi
            // criada" de uma tarefa que nascia logo depois (09/12, uso real). Enquanto o CLI não escreveu ERRO nenhum, espera até 90 s.
            let t0 = std::time::Instant::now();
            let err_log = log_dir.join(format!("new-{id}.err.log"));
            loop {
                let s = t0.elapsed().as_secs();
                if s >= 90 || (s >= 6 && std::fs::read_to_string(&err_log).map(|e| !e.trim().is_empty()).unwrap_or(false)) { break; }
                std::thread::sleep(std::time::Duration::from_millis(500));
                if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                    let _ = conn.busy_timeout(std::time::Duration::from_millis(2000));
                    if conn.query_row("SELECT 1 FROM task WHERE id=?1", params![id], |_| Ok(())).is_ok() {
                        born = true;
                        break;
                    }
                }
            }
            if !born {
                let err = std::fs::read_to_string(log_dir.join(format!("new-{id}.err.log"))).unwrap_or_default();
                let out = std::fs::read_to_string(&log_path).unwrap_or_default();
                let tail: String = format!("{out}\n{err}").lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                return Err(format!("a tarefa não foi criada — saída do CLI:\n{}", if tail.trim().is_empty() { "(log vazio — veja .cardume/logs)".to_string() } else { tail }));
            }
        }
    }
    Ok(id)
}

/// Reordena as tarefas no Fluxo: grava sort_order = posição na lista recebida.
#[tauri::command(async)]
pub(crate) fn reorder_tasks(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    for (i, id) in ids.iter().enumerate() {
        conn.execute("UPDATE task SET sort_order=?1 WHERE id=?2", params![i as i64, id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Inicia uma tarefa em rascunho (roda a equipe). Detached, como new_task.
#[tauri::command(async)]
pub(crate) fn start_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    // duplo clique em ▶ / "aprovar plano" subia DOIS times na mesma worktree
    // (olha o lock do turno, não o processo: um node terminando de fechar não deve travar o ▶)
    if busy_task_pid(&state, &task_id).is_some() {
        return Err("essa tarefa já está rodando".into());
    }
    let repo = repo_of(&state)?;
    // MODO TERMINAL (a regra única — tarefa do CLI sem termMode inclusive): ▶ abre o CLI oficial num terminal
    if term::is_terminal(&state, &task_id) {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        return term::start_in_terminal(&state, &repo, &db, &task_id);
    }
    let mut cmd = node_cmd();
    cmd.args([
        "--disable-warning=ExperimentalWarning",
        &cli_path(&repo),
        "start",
        &task_id,
        "--repo",
        &repo.display().to_string(),
    ])
    .current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

/// Revisa um PR por link/número — SEM criar branch. Roda `review-pr` (detached,
/// rastreado como as demais tarefas: aparece na trilha/Kanban, com pausar/abortar).
#[tauri::command(async)]
pub(crate) fn review_pr(state: State<AppState>, pr_url: String, agents: Option<String>) -> Result<(), String> {
    let repo = repo_of(&state)?;
    // id amigável: pr-<número> quando dá pra extrair; senão, slug do link.
    let num: Option<String> = pr_url
        .rsplit(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .map(|s| s.to_string());
    let id = match &num {
        Some(n) => format!("pr-{n}"),
        None => slug_id(&format!("pr {pr_url}")),
    };
    let mut args = vec![
        "--disable-warning=ExperimentalWarning".to_string(),
        cli_path(&repo),
        "review-pr".to_string(),
        "--id".to_string(),
        id.clone(),
        "--pr".to_string(),
        pr_url,
        "--repo".to_string(),
        repo.display().to_string(),
    ];
    push_opt(&mut args, "--agents", &agents);
    // terminal sempre vivo: o motor só PREPARA (pasta, diff, tarefa); o revisor abre no TERMINAL — ou, no modo
    // automático (motor sem terminal / Ajustes › Automático), roda de fundo como antes
    args.push("--no-start".to_string());
    let mut cmd = node_cmd();
    cmd.args(&args).current_dir(&repo).stdin(Stdio::null()).env("CARDUME_NOTIFY", "0");
    let out = output_timeout(cmd, 120).map_err(|e| format!("não consegui preparar a revisão do PR: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("não consegui preparar a revisão do PR: {}", err.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ").trim()));
    }
    if term::is_terminal(&state, &id) {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        return term::start_in_terminal(&state, &repo, &db, &id);
    }
    let mut cmd = node_cmd();
    cmd.args(["--disable-warning=ExperimentalWarning", &cli_path(&repo), "review-pr", "--run", &id, "--repo", &repo.display().to_string()]).current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &id, cmd)?;
    Ok(())
}

/// Marca a tarefa como 'blocked' | 'closed' (ou limpa com "" / null). Estado do
/// usuário, ortogonal ao status do agente — usado pra filtrar/arquivar no Fluxo.
// ---- F4 (inventário 01): data de CONCLUSÃO ----
// Encerrar à mão (flag closed, status merged/cancelled) não grava evento — "último evento" não servia de data de
// conclusão. A coluna task.closed_at (idempotente) guarda o momento do encerramento; reabrir zera. finished_at =
// closed_at quando existe; senão o último evento (tarefa concluída pelo motor, sem passar por aqui).
pub(crate) fn task_mark_closed(conn: &Connection, task_id: &str, closed: bool, at: i64) {
    let _ = conn.execute("ALTER TABLE task ADD COLUMN closed_at INTEGER", []); // idempotente
    if task_has_col_raw(conn, "closed_at") { task_col_known(conn, "closed_at"); }
    let v: Option<i64> = if closed { Some(at) } else { None };
    let _ = conn.execute("UPDATE task SET closed_at=?1 WHERE id=?2", params![v, task_id]);
}
/// Acabou de criar a coluna: o cache passa a saber (sem esperar a revisão de 30s).
pub(crate) fn task_col_known(conn: &Connection, col: &str) {
    let key = (conn.path().unwrap_or("").to_string(), col.to_string());
    TASK_COL_CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner()).insert(key, (true, std::time::Instant::now()));
}
pub(crate) fn task_has_col_raw(conn: &Connection, col: &str) -> bool {
    conn.query_row("SELECT COUNT(*) FROM pragma_table_info('task') WHERE name=?1", params![col], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}
pub(crate) fn task_has_col(conn: &Connection, col: &str) -> bool {
    // em CACHE por (banco, coluna), igual ao busy_pid do snapshot: ler o esquema também espera o busy_timeout com o
    // banco travado — sem cache o snapshot ficava preso ~5s (snapshot_perf). "tem" é definitivo; "não tem" revê a cada 30s
    let key = (conn.path().unwrap_or("").to_string(), col.to_string());
    let hc = TASK_COL_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    match hc.lock().unwrap_or_else(|e| e.into_inner()).get(&key).copied() {
        Some((true, _)) => return true,
        Some((false, at)) if at.elapsed() < std::time::Duration::from_secs(30) => return false,
        _ => {}
    }
    let v = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('task') WHERE name=?1", params![col], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false);
    hc.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (v, std::time::Instant::now()));
    v
}
/// expressão SQL da data de conclusão (alias da tabela = `task`)
pub(crate) fn finished_at_sql(has_closed_at: bool) -> &'static str {
    if has_closed_at { "COALESCE(task.closed_at, (SELECT e.ts FROM event e WHERE e.task_id=task.id ORDER BY e.id DESC LIMIT 1))" }
    else { "(SELECT e.ts FROM event e WHERE e.task_id=task.id ORDER BY e.id DESC LIMIT 1)" }
}
#[tauri::command(async)]
pub(crate) fn set_task_flag(state: State<AppState>, task_id: String, flag: Option<String>) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let _ = conn.execute("ALTER TABLE task ADD COLUMN flag TEXT", []); // idempotente
    let f = flag.filter(|s| s == "blocked" || s == "closed");
    conn.execute("UPDATE task SET flag=?1 WHERE id=?2", params![f, task_id]).map_err(|e| e.to_string())?;
    // encerrar grava a data de conclusão; reabrir (flag null) zera — bloquear não mexe
    if f.as_deref() == Some("closed") { task_mark_closed(&conn, &task_id, true, now_ms()); }
    else if f.is_none() { task_mark_closed(&conn, &task_id, false, 0); }
    Ok(())
}

/// INTEGRADA — o caminho único (merge pelo app, merge feito no GitHub e achado na conferência, "marcar como integrada"
/// à mão): status merged, data de conclusão, claims/pendências liberadas, preview morto e worktree removida.
/// `only_open`: não mexe em tarefa já encerrada (merged/done/cancelled ou flag closed) — a conferência automática
/// nunca "ressuscita" nem re-encerra. Devolve se virou integrada agora.
pub(crate) fn task_mark_merged(state: &State<AppState>, task_id: &str, only_open: bool) -> bool {
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(path) = db_path_now else { return false };
    let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) else { return false };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let sql = if only_open {
        "UPDATE task SET status='merged' WHERE id=?1 AND status NOT IN ('merged','done','cancelled') AND COALESCE(flag,'')<>'closed'"
    } else {
        "UPDATE task SET status='merged' WHERE id=?1"
    };
    let _ = conn.execute("ALTER TABLE task ADD COLUMN flag TEXT", []); // idempotente (o filtro acima lê a coluna)
    let flipped = conn.execute(sql, params![task_id]).unwrap_or(0) > 0;
    if !flipped && only_open { return false; }
    let _ = conn.execute("DELETE FROM claim WHERE task_id=?1", params![task_id]);
    let _ = conn.execute("DELETE FROM pending WHERE task_id=?1", params![task_id]);
    task_mark_closed(&conn, task_id, true, now_ms());
    preview_kill(&state.procs, task_id);
    if let Ok(repo) = repo_of(state) { remove_task_worktree(&repo, &conn, task_id); }
    flipped
}

/// normaliza o que veio do SQL: sem kind = 'build' (o padrão do snapshot); prUrl vazio = None
pub(crate) fn all_task_spec_norm(kind: Option<String>, pr: Option<String>) -> (String, Option<String>) {
    (kind.filter(|k| !k.is_empty()).unwrap_or_else(|| "build".to_string()), pr.filter(|s| !s.is_empty()))
}
/// kind / prUrl de um spec_json — a MESMA regra, pela mesma consulta (usada nos testes e onde não há conexão aberta)
#[cfg(test)]
pub(crate) fn all_task_spec(spec_json: &str) -> (String, Option<String>) {
    let c = Connection::open_in_memory().expect("sqlite em memória");
    c.query_row(&format!("SELECT {} FROM (SELECT ?1 AS spec_json)", ALL_TASK_SPEC_SQL), params![spec_json], |r| {
        Ok(all_task_spec_norm(r.get::<_, Option<String>>(0).unwrap_or(None), r.get::<_, Option<String>>(1).unwrap_or(None)))
    }).expect("consulta do spec")
}
/// Tarefas de TODOS os projetos salvos (board integrado). Lê o state.sqlite de
/// cada repo em read-only, best-effort — um projeto ilegível é só pulado.
#[tauri::command(async)]
pub(crate) fn list_all_tasks() -> Vec<AllTask> {
    let mut out: Vec<AllTask> = Vec::new();
    for p in visible_project_list() {
        let name = PathBuf::from(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
        let db = PathBuf::from(&p).join(".cardume").join("state.sqlite");
        let conn = match Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
        let mut st = match conn.prepare(&format!("SELECT id,title,status,stage,agent,flag,engine,created_at,sort_order,{},branch,{} FROM task ORDER BY created_at", finished_at_sql(task_has_col(&conn, "closed_at")), ALL_TASK_SPEC_SQL)) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let rows = st.query_map([], |r| {
            let (kind, pr_url) = all_task_spec_norm(r.get::<_, Option<String>>(11).unwrap_or(None), r.get::<_, Option<String>>(12).unwrap_or(None));
            Ok(AllTask {
                branch: r.get::<_, Option<String>>(10).unwrap_or(None).unwrap_or_default(),
                kind,
                pr_url,
                id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                stage: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                agent: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                flag: r.get::<_, Option<String>>(5)?.filter(|s| !s.is_empty()),
                engine: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                created_at: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
                finished_at: r.get::<_, Option<i64>>(9).unwrap_or(None).unwrap_or(0),
                sort_order: r.get::<_, Option<i64>>(8)?,
                repo: p.clone(),
                proj: name.clone(),
            })
        });
        if let Ok(rows) = rows {
            for t in rows.flatten() { out.push(t); }
        }
    }
    out
}

/// Tarefas JÁ FEITAS de todos os projetos (entregues/mergeadas/finalizadas) — alimenta o
/// "/" da Nova demanda pra referenciar trabalho anterior. `finished_at` = último evento.
/// Best-effort como o list_all_tasks: projeto ilegível é pulado.
#[tauri::command(async)]
pub(crate) fn list_done_tasks() -> Vec<DoneTask> {
    let clip = |s: String, n: usize| if s.chars().count() > n { s.chars().take(n).collect::<String>() + "…" } else { s };
    let mut out: Vec<DoneTask> = Vec::new();
    for p in visible_project_list() {
        let name = PathBuf::from(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
        let db = PathBuf::from(&p).join(".cardume").join("state.sqlite");
        let conn = match Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
        let sql = "SELECT t.id,t.title,t.objective,t.status,t.flag,t.branch,t.spec_json,t.created_at, \
                   (SELECT MAX(e.ts) FROM event e WHERE e.task_id=t.id), \
                   (SELECT r.summary FROM review r WHERE r.task_id=t.id) \
                   FROM task t WHERE (t.status IN ('merged','done','review') OR t.flag='closed') \
                   AND t.status NOT IN ('cancelled','aborted')";
        let mut st = match conn.prepare(sql) { Ok(s) => s, Err(_) => continue };
        let rows = st.query_map([], |r| {
            let spec: serde_json::Value = serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default();
            let created: i64 = r.get::<_, Option<i64>>(7)?.unwrap_or(0);
            Ok(DoneTask {
                id: r.get(0)?,
                title: r.get(1)?,
                objective: clip(r.get::<_, Option<String>>(2)?.unwrap_or_default(), 1200),
                status: r.get(3)?,
                flag: r.get::<_, Option<String>>(4)?.filter(|s| !s.is_empty()),
                branch: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                kind: spec.get("kind").and_then(|v| v.as_str()).unwrap_or("build").to_string(),
                pr_url: spec.get("prUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                summary: r.get::<_, Option<String>>(9)?.map(|s| clip(s, 800)),
                docs: vec![],
                created_at: created,
                finished_at: r.get::<_, Option<i64>>(8)?.unwrap_or(created),
                repo: p.clone(),
                proj: name.clone(),
            })
        });
        if let Ok(rows) = rows {
            for mut t in rows.flatten() {
                // docs da entrega (ARCHITECTURE/DESIGN/INVESTIGATION…) viram anexo da tarefa nova
                let dir = PathBuf::from(&p).join(".cardume").join("artifacts").join(&t.id);
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    let mut md: Vec<String> = rd.flatten().map(|e| e.path())
                        .filter(|x| x.extension().map(|e| e.eq_ignore_ascii_case("md")).unwrap_or(false))
                        .map(|x| x.to_string_lossy().to_string()).collect();
                    md.sort();
                    md.truncate(4);
                    t.docs = md;
                }
                out.push(t);
            }
        }
    }
    out.sort_by(|a, b| b.finished_at.cmp(&a.finished_at));
    out
}

#[tauri::command(async)]
pub(crate) fn remove_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    let repo = repo_of(&state)?;
    term::kill_task(&task_id);
    preview_kill(&state.procs, &task_id); // o preview que o app subiu não fica órfão
    node_cmd()
        .args([
            "--disable-warning=ExperimentalWarning",
            &cli_path(&repo),
            "rm",
            &task_id,
            "--repo",
            &repo.display().to_string(),
        ])
        .current_dir(&repo)
        .output()
        .map_err(|e| e.to_string())?;
    Ok(())
}
