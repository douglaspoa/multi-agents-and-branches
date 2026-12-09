// ARTEFATOS DA TAREFA — os documentos e as provas que o agente produz, e tudo o que a tela lê deles.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- artefatos da tarefa (docs/provas produzidos pelo agente) ----------
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Artifact {
    pub(crate) name: String,
    pub(crate) kind: String, // "doc" | "image" | "pdf" | "video" | "file"
    pub(crate) size: u64,
    /// mtime em ms — pra ordenar por data de criação na UI.
    pub(crate) created: i64,
}

pub(crate) fn artifact_kind(name: &str) -> &'static str {
    let l = name.to_lowercase();
    if l.ends_with(".md") || l.ends_with(".markdown") || l.ends_with(".txt") {
        "doc"
    } else if l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg") || l.ends_with(".gif") || l.ends_with(".webp") || l.ends_with(".svg") {
        "image"
    } else if l.ends_with(".pdf") {
        "pdf"
    } else if media_proto::is_video(&l) {
        "video" // servido pelo protocolo sfart:// (sem base64) — ver media_proto.rs
    } else {
        "file"
    }
}

/// Nome de artefato válido: caminho RELATIVO dentro de .cardume/artifacts/
/// (pode ter subpasta — o agente costuma salvar em `entregaveis/x.pdf` ou
/// `<task-id>/x.pdf`), sem `..`, sem barra invertida e sem começar por `/`.
pub(crate) fn artifact_name_ok(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && !n.contains('\\')
        && !n.starts_with('/')
        && n.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Varre `.cardume/artifacts` RECURSIVAMENTE (até 4 níveis). O nome do artefato
/// é o caminho relativo (`entregaveis/relatorio.pdf`). Uma subpasta com o
/// próprio id da tarefa (`<task-id>/x.pdf`, erro comum do agente — e é assim
/// que o coletor copia pro repo) é achatada pra `x.pdf`, igual ao que já era
/// listado antes. Era aqui que o PDF "não ia pra aba Entregas": a varredura
/// só olhava o primeiro nível.
pub(crate) fn scan_artifacts_dir(dir: &std::path::Path, task_id: &str, out: &mut Vec<Artifact>, seen: &mut std::collections::HashSet<String>) {
    fn walk(dir: &std::path::Path, prefix: &str, depth: u8, task_id: &str, out: &mut Vec<Artifact>, seen: &mut std::collections::HashSet<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let fname = e.file_name().to_string_lossy().to_string();
            if fname.starts_with('.') { continue; }
            if p.is_dir() {
                if depth >= 4 { continue; }
                // subpasta com o id da tarefa → achata (mesmos nomes de antes)
                let np = if prefix.is_empty() && fname == task_id { String::new() } else { format!("{prefix}{fname}/") };
                walk(&p, &np, depth + 1, task_id, out, seen);
            } else if p.is_file() {
                let name = format!("{prefix}{fname}");
                if !seen.insert(name.clone()) { continue; } // já visto (worktree tem prioridade)
                let meta = e.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let created = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                out.push(Artifact { kind: artifact_kind(&name).to_string(), name, size, created });
            }
        }
    }
    walk(dir, "", 0, task_id, out, seen);
}

#[tauri::command(async)]
pub(crate) fn list_artifacts(state: State<AppState>, task_id: String) -> Result<Vec<Artifact>, String> {
    let repo = repo_of(&state)?;
    let mut out: Vec<Artifact> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 1) AO VIVO na worktree (aparece antes de a tarefa fechar o turno)
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(db) = db_path_now {
        if let Ok(conn) = open(&db) {
            if let Ok(wt) = conn.query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)) {
                if !wt.is_empty() {
                    scan_artifacts_dir(&PathBuf::from(&wt).join(".cardume").join("artifacts"), &task_id, &mut out, &mut seen);
                }
            }
        }
    }
    // 2) coletados no repo principal (persistem após merge/remoção da worktree)
    scan_artifacts_dir(&repo.join(".cardume").join("artifacts").join(&task_id), &task_id, &mut out, &mut seen);
    // mais recentes primeiro (data de criação/modificação)
    out.sort_by(|a, b| b.created.cmp(&a.created).then(a.name.cmp(&b.name)));
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ArtifactContent {
    pub(crate) kind: String,
    pub(crate) text: Option<String>,
    pub(crate) data_url: Option<String>,
}

#[tauri::command(async)]
pub(crate) fn read_artifact(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactContent, String> {
    // evidência que é arquivo do PRÓPRIO repo (ex.: "tests/login.test.ts"): só LEITURA, da worktree
    let path = match artifact_path(&state, &task_id, &name) {
        Ok(p) => p,
        Err(e) => {
            let rel = name.trim().trim_start_matches("./");
            match task_worktree(&state, &task_id) {
                Ok(wt) if artifact_name_ok(rel) && wt.join(rel).is_file() => wt.join(rel),
                _ => return Err(e),
            }
        }
    };
    let kind = artifact_kind(&name);
    if kind == "video" {
        // vídeo NUNCA vira base64: o front toca via sfart://<tarefa>/<nome> (Range, pedaço por pedaço)
        return Ok(ArtifactContent { kind: "video".into(), text: None, data_url: None });
    }
    if kind == "image" {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let l = name.to_lowercase();
        let mime = if l.ends_with(".png") {
            "image/png"
        } else if l.ends_with(".jpg") || l.ends_with(".jpeg") {
            "image/jpeg"
        } else if l.ends_with(".gif") {
            "image/gif"
        } else if l.ends_with(".webp") {
            "image/webp"
        } else if l.ends_with(".svg") {
            "image/svg+xml"
        } else {
            "application/octet-stream"
        };
        Ok(ArtifactContent {
            kind: "image".to_string(),
            text: None,
            data_url: Some(format!("data:{};base64,{}", mime, base64_encode(&bytes))),
        })
    } else if kind == "pdf" {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        Ok(ArtifactContent {
            kind: "pdf".to_string(),
            text: None,
            data_url: Some(format!("data:application/pdf;base64,{}", base64_encode(&bytes))),
        })
    } else {
        // doc/txt são texto; binário desconhecido cai pra data_url (não estoura)
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(ArtifactContent { kind: if kind == "doc" { "doc".into() } else { "file".into() }, text: Some(text), data_url: None }),
            Err(_) => {
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                Ok(ArtifactContent { kind: "file".into(), text: None, data_url: Some(format!("data:application/octet-stream;base64,{}", base64_encode(&bytes))) })
            }
        }
    }
}

/// base64 padrão (sem depender de crate externa).
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Último snapshot BOM por banco. Com o state.sqlite travado (checkpoint/recuperação do WAL depois de
/// um processo morto, CLI fechando…), o snapshot esperava o busy_timeout inteiro (8s) = o mesmo prazo
/// do front → "snapshot demorou >8s" e a tela parava justo depois de enviar mensagem. Agora a leitura
/// desiste em SNAP_BUSY_MS e devolve o último estado bom (até 60s de idade); o próximo poll pega o novo.
pub(crate) const SNAP_BUSY_MS: u64 = 2500;
/// Pede um ENTREGÁVEL sob demanda numa tarefa já pronta: doc de arquitetura,
/// testes comprovando, ou prova (prints). Roda um agente que lê o código e
/// produz o artefato — sem reimplementar. kind: "doc" | "tests" | "proof".
#[tauri::command(async)]
pub(crate) fn deliver_artifact(state: State<AppState>, task_id: String, kind: String) -> Result<(), String> {
    let repo = repo_of(&state)?;
    let k = if kind == "tests" || kind == "proof" || kind == "all" { kind } else { "doc".to_string() };
    if term::is_terminal(&state, &task_id) {
        return term_route_after_takeover(&state, &task_id, "deliver", "", false, Some(&k)); // "pedir prova/doc/testes"
    }
    let mut cmd = node_cmd();
    cmd.args([
        "--disable-warning=ExperimentalWarning",
        &cli_path(&repo),
        "deliver",
        &task_id,
        "--kind",
        &k,
        "--repo",
        &repo.display().to_string(),
    ])
    .current_dir(&repo);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    spawn_tracked(&state, &task_id, cmd)?;
    Ok(())
}

#[cfg(test)]
mod agent_version_cfg_tests {
    use super::*;
    #[test]
    fn persona_editada_vira_versao_e_voltar_restaura_byte_a_byte() {
        let repo = std::env::temp_dir().join(format!("sf-cfgv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join(".cardume")).unwrap();
        let old = serde_json::json!({ "agents": [{ "id": "nyx", "persona": "Você revisa código.\nCom calma — ç", "engine": "claude" }] });
        std::fs::write(repo.join("cardume.config.json"), serde_json::to_string_pretty(&old).unwrap()).unwrap();
        let new = serde_json::json!({ "agents": [{ "id": "nyx", "persona": "Você revisa.", "engine": "claude", "model": "sonnet" }] });
        let ch = config_agent_changes(&old, &new);
        assert_eq!(ch.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), vec!["persona", "modelo"]);
        std::fs::write(repo.join("cardume.config.json"), serde_json::to_string_pretty(&new).unwrap()).unwrap();
        for c in &ch { agent_versions::bump_agent(&repo.join(".cardume"), &c.0, 1, &c.1, &c.2, c.3.as_deref(), Some(&c.4)).unwrap(); }
        // a última versão é a do modelo: voltar tira o "sonnet"
        let r = agent_revert_in(&repo, "nyx", "").unwrap();
        assert_eq!(r["restored"], "model");
        let r = agent_revert_in(&repo, "nyx", "x");
        assert!(r.is_err(), "a última agora é um 'voltar' — não volta em cascata");
        let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join("cardume.config.json")).unwrap()).unwrap();
        assert!(cfg["agents"][0].get("model").is_none());
        // persona: grava versão e volta byte a byte
        let cur = cfg.clone();
        let mut nxt = cfg.clone();
        nxt["agents"][0]["persona"] = serde_json::json!("Outra persona");
        for c in config_agent_changes(&cur, &nxt) { agent_versions::bump_agent(&repo.join(".cardume"), &c.0, 2, &c.1, &c.2, c.3.as_deref(), Some(&c.4)).unwrap(); }
        std::fs::write(repo.join("cardume.config.json"), serde_json::to_string_pretty(&nxt).unwrap()).unwrap();
        agent_revert_in(&repo, "nyx", "a persona curta errava mais").unwrap();
        let back: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join("cardume.config.json")).unwrap()).unwrap();
        assert_eq!(back["agents"][0]["persona"], "Você revisa.");
        assert_eq!(agent_versions::agent_version(&repo.join(".cardume"), "nyx"), 6, "v1 → persona → modelo → voltar → persona → voltar");
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn motor_por_papel_vira_versao_e_persona_do_historico_restaura() {
        let repo = std::env::temp_dir().join(format!("sf-cfgv-p5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join(".cardume")).unwrap();
        let cd = repo.join(".cardume");
        // P5: trocar o motor do revisor no Editar = versão nova, com o motor de antes guardado
        let old = serde_json::json!({ "agents": [{ "id": "nyx", "persona": "A", "engine": "claude" }] });
        let new = serde_json::json!({ "agents": [{ "id": "nyx", "persona": "B", "engine": "codex", "model": "gpt-5" }] });
        let ch = config_agent_changes(&old, &new);
        assert_eq!(ch.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), vec!["persona", "modelo", "motor"]);
        std::fs::write(repo.join("cardume.config.json"), serde_json::to_string_pretty(&new).unwrap()).unwrap();
        for c in &ch { agent_versions::bump_agent(&cd, &c.0, 1, &c.1, &c.2, c.3.as_deref(), Some(&c.4)).unwrap(); }
        assert_eq!(agent_versions::agent_version(&cd, "nyx"), 4);
        // restaurar a persona da v2 (= "B" é a atual → erro em palavra); muda pra "C" e restaura a v2
        assert!(agent_restore_persona_in(&repo, "nyx", 2).is_err());
        let mut c3 = new.clone();
        c3["agents"][0]["persona"] = serde_json::json!("C");
        for c in config_agent_changes(&new, &c3) { agent_versions::bump_agent(&cd, &c.0, 2, &c.1, &c.2, c.3.as_deref(), Some(&c.4)).unwrap(); }
        std::fs::write(repo.join("cardume.config.json"), serde_json::to_string_pretty(&c3).unwrap()).unwrap();
        let r = agent_restore_persona_in(&repo, "nyx", 2).unwrap();
        assert_eq!(r["version"], 6);
        let back: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join("cardume.config.json")).unwrap()).unwrap();
        assert_eq!(back["agents"][0]["persona"], "B");
        assert!(agent_restore_persona_in(&repo, "nyx", 3).is_err(), "versão de modelo não tem persona");
        let _ = std::fs::remove_dir_all(&repo);
    }
}

#[cfg(test)]
mod term_mode_arg_tests {
    #[test]
    fn auto_so_gravado_quando_escolhido() {
        assert_eq!(super::term_mode_arg(true, None, "terminal"), Some("terminal"));
        assert_eq!(super::term_mode_arg(false, Some("auto"), "terminal"), Some("auto"), "pedido explícito");
        assert_eq!(super::term_mode_arg(false, None, "auto"), Some("auto"), "Ajustes › Automático");
        assert_eq!(super::term_mode_arg(false, None, "terminal"), None, "codex sem escolher: ausente, decide no início");
    }
}
/// Remote git decomposto. `ssh` = forma scp (`git@host:o/r`) ou `ssh://` — só aí o host pode ser
/// um ALIAS do ~/.ssh/config (ex.: `github.com-work`, `github-market4u`) que aponta pro github.com.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GitRemote { pub(crate) host: String, pub(crate) owner: String, pub(crate) name: String, pub(crate) ssh: bool }

#[cfg(test)]
mod git_remote_tests {
    use super::*;
    fn none(_: &str) -> Option<String> { None }
    fn slug(u: &str) -> Result<(String, bool), String> { github_slug_from_url(u, &none) }
    #[test]
    fn parse_formas_comuns() {
        let r = parse_git_remote("git@github.com:market4u-ti/sap-integration-service.git").unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str(), r.ssh), ("github.com", "market4u-ti", "sap-integration-service", true));
        let r = parse_git_remote("ssh://git@ssh.github.com:443/o/r.git").unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str()), ("ssh.github.com", "o", "r"));
        let r = parse_git_remote("https://paulo:ghp_x@www.GitHub.com/o/r.git/").unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str(), r.ssh), ("github.com", "o", "r", false));
        let r = parse_git_remote("https://gitlab.com/g/sub/proj").unwrap();
        assert_eq!((r.owner.as_str(), r.name.as_str()), ("g/sub", "proj"));
        assert!(parse_git_remote("/Users/x/repo").is_none());
        assert!(parse_git_remote("./x/y:z").is_none());
        assert!(parse_git_remote("file:///tmp/r.git").is_none());
        assert!(parse_git_remote("").is_none());
    }
    #[test]
    fn github_direto_https_e_ssh() {
        assert_eq!(slug("git@github.com:o/r.git").unwrap(), ("o/r".to_string(), false));
        assert_eq!(slug("https://github.com/o/r").unwrap(), ("o/r".to_string(), false));
        assert_eq!(slug("https://u@github.com/o/r.git").unwrap(), ("o/r".to_string(), false));
        assert_eq!(slug("ssh://git@ssh.github.com:443/o/r.git").unwrap(), ("o/r".to_string(), true));
    }
    #[test]
    fn alias_de_ssh_pela_heuristica() {
        assert_eq!(slug("git@github.com-work:market4u-ti/sap-integration-service.git").unwrap(), ("market4u-ti/sap-integration-service".to_string(), true));
        assert_eq!(slug("git@github-market4u:o/r.git").unwrap(), ("o/r".to_string(), true));
        // Enterprise e outros hosts não viram github.com
        assert!(slug("git@github.empresa.com:o/r.git").is_err());
        assert!(slug("https://gitlab.com/o/r").is_err());
        // alias https não existe: host estranho em https não é github
        assert!(slug("https://github-work/o/r").is_err());
    }
    #[test]
    fn alias_resolvido_pelo_ssh_config() {
        let gh = |h: &str| if h == "trabalho" { Some("github.com".to_string()) } else { Some(h.to_string()) };
        assert_eq!(github_slug_from_url("git@trabalho:o/r.git", &gh).unwrap(), ("o/r".to_string(), true));
        // alias "github-x" que o ssh resolve pra OUTRO host (gitlab): não é github
        let gl = |_: &str| Some("gitlab.com".to_string());
        assert!(github_slug_from_url("git@github-x:o/r.git", &gl).is_err());
        // https nunca consulta o ssh
        let panic = |_: &str| -> Option<String> { panic!("não devia chamar ssh") };
        assert!(github_slug_from_url("https://meu-host/o/r", &panic).is_err());
        assert!(github_slug_from_url("https://github.com/o/r", &panic).is_ok());
    }
    #[test]
    fn identidade_normalizada_do_github() {
        let id = |u: &str| remote_identity_from_url(u, &none);
        assert_eq!(id("git@github.com-work:org/repo.git"), "github.com/org/repo");
        assert_eq!(id("git@github-market4u:org/repo.git"), "github.com/org/repo");
        assert_eq!(id("git@github.com:org/repo.git"), "github.com/org/repo");
        assert_eq!(id("https://paulo:ghp_x@github.com/org/repo.git"), "github.com/org/repo");
        assert_eq!(id("https://u@github.com/org/repo"), "github.com/org/repo");
        assert_eq!(id("https://www.GitHub.com/org/repo.git"), "github.com/org/repo");
        assert_eq!(id("ssh://git@ssh.github.com:443/org/repo.git"), "github.com/org/repo");
        assert_eq!(id("https://github.com/org/repo/"), "github.com/org/repo");
        // alias resolvido pelo ~/.ssh/config
        let gh = |h: &str| if h == "trabalho" { Some("github.com".to_string()) } else { None };
        assert_eq!(remote_identity_from_url("git@trabalho:org/repo.git", &gh), "github.com/org/repo");
    }
    #[test]
    fn identidade_fora_do_github_nao_muda() {
        let id = |u: &str| remote_identity_from_url(u, &none);
        for u in ["https://gitlab.com/g/sub/proj.git", "git@gitlab.com:g/proj.git", "git@github.empresa.com:o/r.git",
                  "ssh://git@bitbucket.org/o/r.git", "/Users/x/repo", "https://github-work/o/r"] {
            assert_eq!(id(u), legacy_identity_from_url(u), "{u}");
        }
        assert_eq!(id("https://gitlab.com/g/sub/proj.git"), "gitlab.com/g/sub/proj");
    }
    #[test]
    fn identidade_legada_preservada() {
        assert_eq!(legacy_identity_from_url("git@github.com-work:org/repo.git"), "github.com-work/org/repo");
        assert_eq!(legacy_identity_from_url("https://u@github.com/org/repo.git"), "u@github.com/org/repo");
        assert_eq!(legacy_identity_from_url("git@github.com:org/repo.git"), "github.com/org/repo");
    }
    #[test]
    fn erro_de_host_nao_vaza_credencial() {
        let e = slug("https://user:segredo@gitlab.com/o/r").unwrap_err();
        assert!(!e.contains("segredo") && e.contains("gitlab.com"));
    }
}

pub(crate) static TASK_COL_CACHE: std::sync::OnceLock<Mutex<HashMap<(String, String), (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
#[cfg(test)]
mod finished_at_tests {
    use super::*;
    #[test]
    fn encerrar_a_mao_grava_a_data_e_evento_depois_nao_muda() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, status TEXT, flag TEXT, created_at INTEGER); CREATE TABLE event (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT, ts INTEGER, type TEXT);
          INSERT INTO task VALUES ('a','review',NULL,1); INSERT INTO event (task_id,ts,type) VALUES ('a',100,'note');").unwrap();
        let q = |c: &Connection| -> i64 { let sql = format!("SELECT {} FROM task WHERE id='a'", finished_at_sql(task_has_col(c, "closed_at"))); c.query_row(&sql, [], |r| r.get::<_, Option<i64>>(0)).unwrap().unwrap_or(0) };
        assert_eq!(q(&c), 100, "sem closed_at: último evento");
        task_mark_closed(&c, "a", true, 500);
        assert_eq!(q(&c), 500, "encerrada à mão: a data do encerramento");
        c.execute("INSERT INTO event (task_id,ts,type) VALUES ('a',900,'note')", []).unwrap();
        assert_eq!(q(&c), 500, "evento depois de encerrar não muda a data de conclusão");
        task_mark_closed(&c, "a", false, 0);
        assert_eq!(q(&c), 900, "reaberta: volta pro último evento");
    }
}

/// Marca o STATUS da tarefa manualmente (ex.: PR mergeado direto no GitHub →
/// "marcar como mergeada"; erro resolvido à mão → "voltar pra review").
/// Whitelist de estados seguros; merged também libera claims/pendências.
#[tauri::command(async)]
pub(crate) fn mark_task_status(state: State<AppState>, task_id: String, status: String) -> Result<(), String> {
    // needs-you: o vigia do CI (83-verificacao) para a tarefa pra pessoa decidir depois das voltas automáticas
    if !["review", "merged", "draft", "running", "cancelled", "needs-you"].contains(&status.as_str()) {
        return Err(format!("status inválido: {status}"));
    }
    // cancelar = parar o agente se estiver rodando (como abortar, mas com rótulo próprio)
    if status == "cancelled" {
        let pid = { state.procs.lock().unwrap_or_else(|e| e.into_inner()).get(&task_id).copied() };
        if let Some(p) = pid {
            signal_group(p, procsig::CONT); // destrava se pausado
            signal_group(p, procsig::TERM);
            let procs = state.procs.clone();
            let tid = task_id.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                signal_group(p, procsig::KILL);
                if let Ok(mut m) = procs.lock() {
                    if m.get(&tid) == Some(&p) { m.remove(&tid); }
                }
            });
        }
    }
    if status == "merged" {
        task_mark_merged(&state, &task_id, false);
        return Ok(());
    }
    set_task_status(&state, &task_id, &status)?;
    if status != "merged" && status != "cancelled" { // voltou pra fila (review/running/draft): não está mais concluída
        let p = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(p) = p { if let Ok(c) = Connection::open_with_flags(&p, OpenFlags::SQLITE_OPEN_READ_WRITE) { let _ = c.busy_timeout(std::time::Duration::from_millis(8000)); task_mark_closed(&c, &task_id, false, 0); } }
    }
    if status == "merged" || status == "cancelled" {
        // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
        let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = db_path_now {
            if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
                let _ = conn.execute("DELETE FROM claim WHERE task_id=?1", params![task_id]);
                let _ = conn.execute("DELETE FROM pending WHERE task_id=?1", params![task_id]);
                task_mark_closed(&conn, &task_id, true, now_ms()); // data de conclusão (cancelada à mão)
                // cancelada: a worktree fica (dá pra retomar/inspecionar; a limpeza manual tira)
            }
        }
    }
    Ok(())
}

/// Bytes de um artefato (base64) — pro upload de provas pro time (Storage).
#[tauri::command(async)]
pub(crate) fn read_artifact_raw(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactRaw, String> {
    if media_proto::is_video(&name) {
        return Err("vídeo não é enviado em base64 — ele fica no computador (toque pela Entrega)".into());
    }
    let path = artifact_path(&state, &task_id, &name)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let l = name.to_lowercase();
    let mime = if l.ends_with(".png") { "image/png" }
        else if l.ends_with(".jpg") || l.ends_with(".jpeg") { "image/jpeg" }
        else if l.ends_with(".webp") { "image/webp" }
        else if l.ends_with(".gif") { "image/gif" }
        else if l.ends_with(".html") || l.ends_with(".htm") { "text/html" }
        else if l.ends_with(".md") { "text/markdown" }
        else if l.ends_with(".json") { "application/json" }
        else if l.ends_with(".pdf") { "application/pdf" }
        else if l.ends_with(".txt") || l.ends_with(".log") { "text/plain" }
        else { "application/octet-stream" };
    let b64 = base64_encode(&bytes);
    Ok(ArtifactRaw { b64, mime: mime.to_string(), size: bytes.len() as u64 })
}

/// Abre um artefato da tarefa no app padrão do sistema (ex.: mockup.html no navegador).
#[tauri::command(async)]
pub(crate) fn open_artifact(state: State<AppState>, task_id: String, name: String) -> Result<(), String> {
    let path = artifact_path(&state, &task_id, &name)?;
    os_open(path.as_os_str()).map_err(|e| e.to_string())?;
    Ok(())
}

/// Revela o artefato no gerenciador de arquivos (Finder no macOS), selecionando-o.
#[tauri::command(async)]
pub(crate) fn reveal_artifact(state: State<AppState>, task_id: String, name: String) -> Result<String, String> {
    let path = artifact_path(&state, &task_id, &name)?;
    os_reveal(&path).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}
