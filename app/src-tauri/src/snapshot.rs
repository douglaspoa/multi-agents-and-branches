// SNAPSHOT — a fotografia do estado do projeto que a tela lê a cada atualização.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// "Carimbo" barato do estado: caminho do DB + (mtime, tamanho) do state.sqlite e do -wal.
/// Qualquer escrita do motor muda o -wal (ou o arquivo principal no checkpoint). O poll de 1s
/// do front (33-switcher) só pede o snapshot inteiro (~0,5 MB de JSON) quando o carimbo muda
/// (ou a cada poucos segundos, pelo que não mora no DB: pid vivo, cache multi-projeto).
#[tauri::command(async)]
pub(crate) fn snapshot_stamp(state: State<AppState>) -> String {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(p) = path else { return "none".into() };
    let st = |f: &std::path::Path| -> String {
        std::fs::metadata(f)
            .map(|m| {
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
                format!("{t}:{}", m.len())
            })
            .unwrap_or_else(|_| "-".into())
    };
    let mut wal = p.clone().into_os_string();
    wal.push("-wal");
    format!("{}|{}|{}", p.display(), st(&p), st(std::path::Path::new(&wal)))
}

#[tauri::command(async)]
pub(crate) fn snapshot(state: State<AppState>) -> Result<Snapshot, String> {
    let __t0 = std::time::Instant::now();
    let r = snapshot_inner(state);
    let ms = __t0.elapsed().as_millis();
    if ms > 1000 { web_log(format!("[rust] snapshot interno {ms}ms")); }
    r
}
pub(crate) fn snapshot_inner(state: State<AppState>) -> Result<Snapshot, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    snapshot_or_cached(path)
}
pub(crate) fn snap_cache() -> &'static Mutex<HashMap<PathBuf, (std::time::Instant, Snapshot)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<PathBuf, (std::time::Instant, Snapshot)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
pub(crate) fn snapshot_or_cached(path: Option<PathBuf>) -> Result<Snapshot, String> {
    let Some(p) = path.clone() else { return snapshot_at(None) };
    match snapshot_at(path) {
        Ok(s) => {
            snap_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(p, (std::time::Instant::now(), s.clone()));
            Ok(s)
        }
        Err(e) => {
            let hit = snap_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&p)
                .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(60))
                .map(|(_, s)| s.clone());
            match hit {
                Some(s) => {
                    web_log(format!("[rust] snapshot ocupado ({e}) — devolvi o último estado bom"));
                    Ok(s)
                }
                None => Err(e),
            }
        }
    }
}
/// O snapshot a partir do caminho do state.sqlite (sem State — dá pra medir/testar direto num banco).
pub(crate) fn snapshot_at(path: Option<PathBuf>) -> Result<Snapshot, String> {
    let path = match path {
        Some(p) => p,
        None => {
            return Ok(Snapshot {
                repo: None,
                git: true,
                remote: true,
                tasks: vec![],
                events: vec![],
                claims: vec![],
                diffs: vec![],
                reviews: vec![],
                pending: vec![],
                costs: vec![],
            })
        }
    };
    let conn = open(&path)?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(SNAP_BUSY_MS));

    // busy_pid pode não existir em DB de motor antigo (migração é do motor; aqui é read-only).
    // Coluna não some: "tem" fica em cache pra sempre por DB; "não tem" é reconferido a cada 30s.
    let has_busy: bool = {
        static HB: std::sync::OnceLock<Mutex<HashMap<PathBuf, (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
        let hb = HB.get_or_init(|| Mutex::new(HashMap::new()));
        let hit = hb.lock().unwrap_or_else(|e| e.into_inner()).get(&path).copied();
        match hit {
            Some((true, _)) => true,
            Some((false, at)) if at.elapsed() < std::time::Duration::from_secs(30) => false,
            _ => {
                let v = conn
                    .query_row("SELECT COUNT(*) FROM pragma_table_info('task') WHERE name='busy_pid'", [], |r| r.get::<_, i64>(0))
                    .map(|n| n > 0)
                    .unwrap_or(false);
                hb.lock().unwrap_or_else(|e| e.into_inner()).insert(path.clone(), (v, std::time::Instant::now()));
                v
            }
        }
    };
    // quantas vezes o conselheiro foi consultado (evento do motor headless "Conselheiro consultado") — por tarefa
    let advisor_calls = advisor_calls_by_task(&conn)?;
    // o modo padrão é lido UMA vez por retrato (setting_get abre o arquivo de Ajustes)
    let (term_default, term_chosen) = (term::default_mode(), setting_get("taskMode").as_deref() == Some("terminal"));
    let tasks = conn
        .prepare(&format!(
            "SELECT id,title,objective,status,agent,stage,roles_json,branch,worktree,base,engine,model,created_at,spec_json,sort_order,flag,{}, \
             {} \
             FROM task ORDER BY created_at",
            if has_busy { "busy_pid" } else { "NULL" },
            finished_at_sql(task_has_col(&conn, "closed_at"))
        ))
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            let roles_json: String = r.get(6)?;
            let spec_json: String = r.get(13)?;
            let spec: serde_json::Value = serde_json::from_str(&spec_json).unwrap_or_default();
            let tid: String = r.get(0)?;
            let bpid: Option<i64> = r.get::<_, Option<i64>>(16).unwrap_or(None).filter(|pid| pid_alive(*pid as i32));
            let pty_pid = term::mgr().and_then(|m| m.live(&tid)).map(|s| s.pid as i64);
            Ok(Task {
                id: r.get(0)?,
                title: r.get(1)?,
                objective: r.get(2)?,
                status: r.get(3)?,
                agent: r.get(4)?,
                stage: r.get(5)?,
                // os papéis de VERDADE moram na spec (o motor lê e grava lá, inclusive o modelo automático por etapa); roles_json é a cópia da criação
                roles: spec.get("roles").filter(|r| r.as_array().map_or(false, |a| !a.is_empty())).cloned().unwrap_or_else(|| serde_json::from_str(&roles_json).unwrap_or(serde_json::Value::Array(vec![]))),
                branch: r.get(7)?,
                worktree: r.get(8)?,
                base: r.get(9)?,
                engine: r.get(10)?,
                model: r.get(11)?,
                created_at: r.get(12)?,
                finished_at: r.get::<_, Option<i64>>(17).unwrap_or(None).unwrap_or(0),
                sort_order: r.get(14)?,
                deliverables: spec.get("deliverables").cloned().unwrap_or(serde_json::Value::Array(vec![])),
                requirements: spec.get("requirements").cloned().unwrap_or(serde_json::Value::Array(vec![])),
                refs: spec.get("refs").cloned().unwrap_or(serde_json::Value::Array(vec![])),
                kind: spec.get("kind").and_then(|v| v.as_str()).unwrap_or("build").to_string(),
                pr_url: spec.get("prUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                issue_url: spec.get("issueUrl").and_then(|v| v.as_str()).map(|s| s.to_string()),
                flag: r.get::<_, Option<String>>(15).unwrap_or(None),
                auto_pr: spec.get("autoPr").and_then(|v| v.as_str()).map(|s| s.to_string()),
                linked_to: spec.get("linkedTo").and_then(|v| v.as_str()).map(|s| s.to_string()),
                orchestration: spec.get("orchestration").filter(|v| v.is_object()).cloned(),
                epic: {
                    let mut m = serde_json::Map::new();
                    for k in ["epicId", "verify", "covers", "after", "wave", "risk", "hitl", "boundaries", "epicDoneWhen", "epicChecks"] {
                        if let Some(v) = spec.get(k).filter(|v| !v.is_null()) { m.insert(k.to_string(), v.clone()); }
                    }
                    if m.is_empty() { None } else { Some(serde_json::Value::Object(m)) }
                },
                depends_on: spec.get("dependsOn").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default(),
                spec: with_advisor_calls(task_front_spec(&spec), advisor_calls.get(&tid).copied()),
                term_run: term::starts_in_terminal(&spec, term_default, term_chosen),
                busy: bpid.is_some(),
                queued: 0,
                bg: bpid.is_some() && bpid != pty_pid,
                loop_warn: None,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    // fila do motor por tarefa (índice wq_task). Banco antigo sem work_queue: fica 0.
    let mut tasks = tasks;
    if let Ok(mut st) = conn.prepare("SELECT task_id, COUNT(*) FROM work_queue WHERE status='queued' GROUP BY task_id") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            let q: HashMap<String, i64> = rows.filter_map(|x| x.ok()).collect();
            for t in tasks.iter_mut() {
                if let Some(n) = q.get(&t.id) { t.queued = *n; }
            }
        }
    }

    // aviso do detector de loop (tabela loop_state; banco antigo sem a tabela: nada)
    {
        let w = loop_warns(&conn);
        if !w.is_empty() { for t in tasks.iter_mut() { if let Some(v) = w.get(&t.id) { t.loop_warn = Some(v.clone()); } } }
    }

    // Limita o payload: só os eventos mais recentes (evita serializar todo o
    // histórico a cada poll). 1200 cobre o uso real (com textos agora longos) e limita o
    // crescimento ilimitado do snapshot.
    let events = conn
        .prepare("SELECT id,task_id,agent,ts,\"type\",substr(text,1,500) AS text,ok FROM (SELECT id,task_id,agent,ts,\"type\",text,ok FROM event ORDER BY id DESC LIMIT 1200) ORDER BY id")
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            Ok(Event {
                id: r.get(0)?,
                task_id: r.get(1)?,
                agent: r.get(2)?,
                ts: r.get(3)?,
                kind: r.get(4)?,
                text: r.get(5)?,
                ok: r.get(6)?,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    let claims = conn
        .prepare("SELECT id,task_id,agent,path,mode,yielded_to FROM claim ORDER BY created_at")
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            Ok(Claim {
                id: r.get(0)?,
                task_id: r.get(1)?,
                agent: r.get(2)?,
                path: r.get(3)?,
                mode: r.get(4)?,
                yielded_to: r.get(5)?,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    let diffs = conn
        .prepare("SELECT task_id,files,additions,deletions FROM diffstat")
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            Ok(Diff {
                task_id: r.get(0)?,
                files: r.get(1)?,
                additions: r.get(2)?,
                deletions: r.get(3)?,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    // SÓ o que a tela usa (summary + como testar, cortados). functions_json/files_json chegam a 700 KB por
    // revisão (4.851 funções numa só) e a tela nunca lê — iam INTEIROS a cada 1s: ~3,5 MB de JSON por poll no
    // logcomex-ai-v2, a página parseando isso sem parar = app travando e snapshot > 8s.
    let reviews = conn
        .prepare("SELECT task_id,substr(summary,1,2000),substr(how_to_test,1,4000),by_agent FROM review")
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            Ok(Review {
                task_id: r.get(0)?,
                summary: r.get(1)?,
                functions: serde_json::Value::Array(vec![]),
                files: serde_json::Value::Array(vec![]),
                how_to_test: r.get(2)?,
                by_agent: r.get(3)?,
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    // banco antigo sem a coluna meta (migração é do motor): lê sem ela
    let pending = conn
        .prepare("SELECT id,task_id,agent,kind,prompt,options,created_at,meta FROM pending WHERE status='open' ORDER BY id")
        .or_else(|_| conn.prepare("SELECT id,task_id,agent,kind,prompt,options,created_at,NULL FROM pending WHERE status='open' ORDER BY id"))
        .map_err(|e| e.to_string())?
        .query_map([], |r| {
            let opt: Option<String> = r.get(5)?;
            Ok(Pending {
                id: r.get(0)?,
                task_id: r.get(1)?,
                agent: r.get(2)?,
                kind: r.get(3)?,
                prompt: r.get(4)?,
                options: opt
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or(serde_json::Value::Null),
                created_at: r.get(6)?,
                meta: r.get::<_, Option<String>>(7).unwrap_or(None)
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or(serde_json::Value::Null),
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    // DB sem a coluna ms (migração não rodou) → cai pro 0, nunca derruba o snapshot
    let mut cost_stmt = conn
        .prepare("SELECT task_id, agent, role, SUM(usd), SUM(in_tok), SUM(out_tok), COALESCE(SUM(ms),0), agent_id FROM cost GROUP BY task_id, agent, role, agent_id")
        .or_else(|_| conn.prepare("SELECT task_id, agent, role, SUM(usd), SUM(in_tok), SUM(out_tok), COALESCE(SUM(ms),0), NULL FROM cost GROUP BY task_id, agent, role"))
        .or_else(|_| conn.prepare("SELECT task_id, agent, role, SUM(usd), SUM(in_tok), SUM(out_tok), 0, NULL FROM cost GROUP BY task_id, agent, role"))
        .map_err(|e| e.to_string())?;
    let costs = cost_stmt
        .query_map([], |r| {
            Ok(Cost {
                task_id: r.get(0)?,
                agent: r.get(1)?,
                role: r.get(2)?,
                usd: r.get(3)?,
                in_tok: r.get(4)?,
                out_tok: r.get(5)?,
                ms: r.get(6)?,
                agent_id: r.get::<_, Option<String>>(7).unwrap_or(None),
            })
        })
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;

    let repo = path
        .parent()
        .and_then(|d| d.parent())
        .map(|r| r.display().to_string());

    let git = repo.as_deref().map(repo_is_git_cached).unwrap_or(true);
    let remote = git && repo.as_deref().map(repo_has_remote_cached).unwrap_or(true);
    // pergunta ÓRFÃ: o processo que esperava a resposta já acabou (lock do turno solto/morto). Mostrar como
    // "aguardando sua resposta" mentia — a resposta caía no vazio (29/09). Some da tela; a mensagem vira conversa.
    let mut pending = pending;
    pending.retain(|p| pending_visible(&p.kind, has_busy, tasks.iter().find(|t| t.id == p.task_id).map(|t| t.busy)));
    Ok(Snapshot { repo, git, remote, tasks, events, claims, diffs, reviews, pending, costs })
}
