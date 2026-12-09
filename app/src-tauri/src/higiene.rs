// HIGIENE DO ESPAÇO DE TRABALHO — quanto cada tarefa ocupa em disco e a limpeza das pastas (.cardume, worktrees).
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- higiene do .cardume: aprendizados ficam, entregáveis são opcionais, o resto é lixo ----------
// O que mora em <repo>/.cardume/:
//   aprendizados/estado  MEMORY.md HISTORY.md RUNBOOK.md SPEC.md PREFS.md policy.json skills.json
//                        issue.json orchestrations/ state.sqlite      → NUNCA são apagados aqui
//   entregáveis          artifacts/<tarefa>/                          → limpeza opcional (tarefas finalizadas)
//   worktrees            worktrees/<tarefa>/ reviews/<pr>/            → removidas ao mergear; as de
//                        tarefas finalizadas (merged/cancelled/aborted) e as órfãs são lixo
//   temporários          logs/ why/ tmp/                              → lixo
pub(crate) const CARDUME_KEEP: [&str; 11] = ["MEMORY.md", "HISTORY.md", "RUNBOOK.md", "SPEC.md", "PREFS.md", "AMBIENTE.md", "policy.json", "skills.json", "issue.json", "setup.sh", "orchestrations"];
pub(crate) const TASK_FINISHED: [&str; 3] = ["merged", "cancelled", "aborted"];

/// Tamanho de uma pasta (não segue symlinks — node_modules de worktree tem vários).
pub(crate) fn dir_size(p: &Path) -> u64 {
    let md = match std::fs::symlink_metadata(p) { Ok(m) => m, Err(_) => return 0 };
    if md.file_type().is_symlink() { return 0; }
    if md.is_file() { return md.len(); }
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                if m.file_type().is_symlink() { continue; }
                total += if m.is_dir() { dir_size(&e.path()) } else { m.len() };
            }
        }
    }
    total
}

/// Remove a worktree de uma tarefa do disco e do registro do git. Só aceita
/// caminhos DENTRO de <repo>/.cardume/ (worktrees/ ou reviews/) — nunca o repo.
pub(crate) fn remove_worktree_dir(repo: &Path, wt: &Path) -> bool {
    let base = repo.join(".cardume");
    if !(wt.starts_with(base.join("worktrees")) || wt.starts_with(base.join("reviews"))) || wt == repo {
        return false;
    }
    // quem roda DENTRO da pasta (dev server da prévia, agente solto) morre antes — senão vira órfão servindo 404
    orfaos::kill_in_dir(wt);
    let _ = Command::new("git").arg("-C").arg(repo).args(["worktree", "remove", "--force", "--force"]).arg(wt).output();
    if wt.exists() { let _ = std::fs::remove_dir_all(wt); }
    let _ = Command::new("git").arg("-C").arg(repo).args(["worktree", "prune"]).output();
    !wt.exists()
}

/// Worktree da tarefa → fora. Chamado quando a tarefa vira `merged` por
/// qualquer caminho (merge pelo app, merge externo detectado, marcação manual).
pub(crate) fn remove_task_worktree(repo: &Path, conn: &Connection, task_id: &str) {
    term::kill_task(task_id);
    if let Ok((wt, base)) = conn.query_row("SELECT worktree, base FROM task WHERE id=?1", params![task_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
        if !wt.is_empty() {
            // ANTES de sumir: o código da tarefa vira .cardume/diffs/<tarefa>.patch (aba Código/Revisão depois do merge, offline)
            task_code::salvar_cache(repo, Path::new(&wt), &base, task_id);
            remove_worktree_dir(repo, &PathBuf::from(wt));
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsageItem { pub(crate) id: String, pub(crate) title: String, pub(crate) status: String, pub(crate) path: String, pub(crate) bytes: u64, pub(crate) stale: bool }

pub(crate) fn task_rows(state: &State<AppState>) -> Result<Vec<(String, String, String, String)>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let mut st = conn.prepare("SELECT id, title, status, worktree FROM task").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(|e| e.to_string())?;
    Ok(rows.flatten().collect())
}

/// Raio-x do .cardume do projeto ativo: quanto ocupa cada categoria e o que
/// pode ir embora sem perder nada (worktrees/entregáveis de tarefa finalizada,
/// órfãos, temporários).
#[tauri::command(async)]
pub(crate) fn workspace_usage(state: State<AppState>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let d = repo.join(".cardume");
    let tasks = task_rows(&state)?;
    let by_wt: std::collections::HashMap<String, &(String, String, String, String)> = tasks.iter().map(|t| (t.3.clone(), t)).collect();
    let by_id: std::collections::HashMap<String, &(String, String, String, String)> = tasks.iter().map(|t| (t.0.clone(), t)).collect();
    let finished = |s: &str| TASK_FINISHED.contains(&s);

    // aprendizados + estado (sempre mantidos)
    let mut keep: u64 = CARDUME_KEEP.iter().map(|n| dir_size(&d.join(n))).sum();
    for n in ["state.sqlite", "state.sqlite-wal", "state.sqlite-shm", "cardume.db"] { keep += dir_size(&d.join(n)); }

    // worktrees + reviews
    let mut wts: Vec<UsageItem> = Vec::new();
    for sub in ["worktrees", "reviews"] {
        if let Ok(rd) = std::fs::read_dir(d.join(sub)) {
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_dir() { continue; }
                let key = p.display().to_string();
                let bytes = dir_size(&p);
                match by_wt.get(&key) {
                    Some(t) => wts.push(UsageItem { id: t.0.clone(), title: t.1.clone(), status: t.2.clone(), path: key, bytes, stale: finished(&t.2) }),
                    None => wts.push(UsageItem { id: String::new(), title: p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), status: "órfã".into(), path: key, bytes, stale: true }),
                }
            }
        }
    }
    // entregáveis
    let mut arts: Vec<UsageItem> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(d.join("artifacts")) {
        for e in rd.flatten() {
            let p = e.path();
            let bytes = dir_size(&p);
            let name = p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            match by_id.get(&name) {
                Some(t) => arts.push(UsageItem { id: t.0.clone(), title: t.1.clone(), status: t.2.clone(), path: p.display().to_string(), bytes, stale: finished(&t.2) }),
                None => arts.push(UsageItem { id: String::new(), title: name, status: "órfão".into(), path: p.display().to_string(), bytes, stale: true }),
            }
        }
    }
    // temporários
    let temp: u64 = ["logs", "why", "tmp"].iter().map(|n| dir_size(&d.join(n))).sum();
    let attachments = dir_size(&d.join("attachments"));

    let sum = |v: &Vec<UsageItem>, only_stale: bool| v.iter().filter(|i| !only_stale || i.stale).map(|i| i.bytes).sum::<u64>();
    let cnt = |v: &Vec<UsageItem>, only_stale: bool| v.iter().filter(|i| !only_stale || i.stale).count();
    let total = keep + temp + attachments + sum(&wts, false) + sum(&arts, false);
    Ok(serde_json::json!({
        "dir": d.display().to_string(),
        "total": total,
        "keep": keep,
        "temp": temp,
        "attachments": attachments,
        "worktrees": { "bytes": sum(&wts, false), "count": cnt(&wts, false), "staleBytes": sum(&wts, true), "staleCount": cnt(&wts, true), "items": wts },
        "artifacts": { "bytes": sum(&arts, false), "count": cnt(&arts, false), "staleBytes": sum(&arts, true), "staleCount": cnt(&arts, true), "items": arts },
    }))
}

/// Limpeza do .cardume: `worktrees` = worktrees/reviews de tarefa finalizada ou
/// órfãs; `temp` = logs (com >2h), why/, tmp/; `artifacts` = entregáveis de
/// tarefa finalizada ou órfãos. Aprendizados e estado NUNCA são tocados.
#[tauri::command(async)]
pub(crate) fn workspace_clean(state: State<AppState>, worktrees: bool, temp: bool, artifacts: bool) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let d = repo.join(".cardume");
    let usage = workspace_usage(state.clone())?;
    let mut freed: u64 = 0;
    let mut removed: u64 = 0;
    let mut errors: Vec<String> = Vec::new();
    let items = |k: &str| -> Vec<serde_json::Value> { usage[k]["items"].as_array().cloned().unwrap_or_default() };
    if worktrees {
        for it in items("worktrees") {
            if !it["stale"].as_bool().unwrap_or(false) { continue; }
            let p = PathBuf::from(it["path"].as_str().unwrap_or(""));
            if p.as_os_str().is_empty() { continue; }
            let b = it["bytes"].as_u64().unwrap_or(0);
            // tarefa conhecida: guarda o código dela antes (mesma regra do merge)
            if let Some(id) = it["id"].as_str().filter(|s| !s.is_empty()) {
                if let Ok((_, base)) = task_wt_base(&state, id) { task_code::salvar_cache(&repo, &p, &base, id); }
            }
            if remove_worktree_dir(&repo, &p) { freed += b; removed += 1; } else { errors.push(format!("worktree {}", p.display())); }
        }
    }
    if artifacts {
        for it in items("artifacts") {
            if !it["stale"].as_bool().unwrap_or(false) { continue; }
            let p = PathBuf::from(it["path"].as_str().unwrap_or(""));
            if !p.starts_with(d.join("artifacts")) || p == d.join("artifacts") { continue; }
            let b = it["bytes"].as_u64().unwrap_or(0);
            match std::fs::remove_dir_all(&p) { Ok(_) => { freed += b; removed += 1; } Err(e) => errors.push(format!("{}: {e}", p.display())) }
        }
    }
    if temp {
        for n in ["why", "tmp"] {
            let p = d.join(n);
            if p.is_dir() { let b = dir_size(&p); if std::fs::remove_dir_all(&p).is_ok() { freed += b; removed += 1; } }
        }
        // logs: só os parados há mais de 2h (uma tarefa rodando ainda escreve no dela)
        if let Ok(rd) = std::fs::read_dir(d.join("logs")) {
            let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
            for e in rd.flatten() {
                let p = e.path();
                let old = e.metadata().and_then(|m| m.modified()).map(|t| t < cutoff).unwrap_or(false);
                if !old { continue; }
                let b = dir_size(&p);
                let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
                if ok { freed += b; removed += 1; }
            }
        }
    }
    Ok(serde_json::json!({ "freed": freed, "removed": removed, "errors": errors }))
}
