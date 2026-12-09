// REPOSITÓRIO REMOTO — de qual repositório do GitHub esta pasta é, e a identidade que disso sai.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Remote origin do repo aberto, normalizado (ex.: github.com/org/repo) —
/// identifica o "projeto" no time da nuvem, independente de https/ssh/alias.
#[tauri::command(async)]
pub(crate) fn repo_remote(state: State<AppState>) -> Result<String, String> {
    remote_of_path(&repo_of(&state)?)
}

/// Mesma identidade, pra QUALQUER projeto da lista local (painel de Issues: conectar vários).
#[tauri::command(async)]
pub(crate) fn repo_remote_of(path: String) -> Result<String, String> {
    remote_of_path(&PathBuf::from(path))
}

/// Identidade atual + a forma ANTIGA desta máquina (antes da normalização do alias de ssh):
/// o front lê a nuvem pelas duas (`in.(remote,legacy)`) e grava sempre na `remote`.
/// `path` vazio = projeto aberto. `legacy` == `remote` quando não houve mudança.
#[tauri::command(async)]
pub(crate) fn repo_remote_ids(state: State<AppState>, path: Option<String>) -> Result<serde_json::Value, String> {
    let repo = match path.filter(|p| !p.trim().is_empty()) { Some(p) => PathBuf::from(p), None => repo_of(&state)? };
    let remote = remote_of_path(&repo)?;
    let legacy = remote_of_path_legacy(&repo).unwrap_or_else(|_| remote.clone());
    Ok(serde_json::json!({ "remote": remote, "legacy": legacy }))
}

/// Identidade do projeto: remote do github.com (direto, com usuário/token, `www.`, alias de ssh)
/// vira SEMPRE `github.com/owner/repo`; outros hosts mantêm a forma antiga.
pub(crate) fn remote_of_path(repo: &PathBuf) -> Result<String, String> {
    match origin_url(repo) {
        Ok(raw) => Ok(remote_identity_from_url(&raw, &ssh_resolve_hostname_cached)),
        Err(_) => Ok(local_identity(repo)),
    }
}

/// A identidade de antes (host do jeito que estava no remote, alias incluso) — só pra achar
/// linhas/chaves gravadas por versões antigas.
pub(crate) fn remote_of_path_legacy(repo: &PathBuf) -> Result<String, String> {
    match origin_url(repo) {
        Ok(raw) => Ok(legacy_identity_from_url(&raw)),
        Err(_) => Ok(local_identity(repo)),
    }
}

pub(crate) fn local_identity(repo: &PathBuf) -> String {
    // sem remote: usa o nome da pasta como identidade local
    format!("local/{}", repo.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

pub(crate) fn remote_identity_from_url(raw: &str, resolve: &dyn Fn(&str) -> Option<String>) -> String {
    if let Some(r) = parse_git_remote(raw) {
        if remote_is_github(&r, resolve) { return format!("github.com/{}/{}", r.owner, r.name); }
    }
    legacy_identity_from_url(raw)
}

pub(crate) fn legacy_identity_from_url(raw: &str) -> String {
    let mut s = raw.trim().trim_end_matches(".git").to_string();
    if let Some(rest) = s.strip_prefix("git@") {
        s = rest.replacen(':', "/", 1);
    } else {
        for p in ["https://", "http://", "ssh://git@", "ssh://"] {
            if let Some(rest) = s.strip_prefix(p) { s = rest.to_string(); break; }
        }
    }
    s
}

/// `ssh -G` custa um processo (até 3s): a identidade é pedida a cada tick, então guarda por host.
pub(crate) fn ssh_resolve_hostname_cached(alias: &str) -> Option<String> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, Option<String>>>> = std::sync::OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = c.lock().unwrap_or_else(|e| e.into_inner()).get(alias) { return v.clone(); }
    let v = ssh_resolve_hostname(alias);
    c.lock().unwrap_or_else(|e| e.into_inner()).insert(alias.to_string(), v.clone());
    v
}

/// Aceita `git@host:owner/repo(.git)`, `host:owner/repo`, `ssh://git@host[:porta]/owner/repo`,
/// `https://[user[:token]@][www.]github.com/owner/repo(.git)`. Caminho local → None.
pub(crate) fn parse_git_remote(raw: &str) -> Option<GitRemote> {
    let s = raw.trim();
    if s.is_empty() { return None; }
    let (authority, path, ssh) = if let Some((scheme, rest)) = s.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if scheme == "file" { return None; }
        let (auth, path) = rest.split_once('/').unwrap_or((rest, ""));
        (auth.to_string(), path.to_string(), scheme.contains("ssh") || scheme == "git")
    } else {
        // forma scp: [user@]host:caminho — o ':' tem que vir antes de qualquer '/'
        let colon = s.find(':')?;
        if s.find('/').is_some_and(|sl| sl < colon) { return None; }
        (s[..colon].to_string(), s[colon + 1..].to_string(), true)
    };
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    if host.is_empty() { return None; }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_end_matches('/');
    let segs: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if segs.len() < 2 { return None; }
    let name = segs[segs.len() - 1].to_string();
    let owner = segs[..segs.len() - 1].join("/");
    Some(GitRemote { host, owner, name, ssh })
}

/// `ssh -G <alias>` só IMPRIME a config resolvida (não conecta): devolve o `hostname` real.
pub(crate) fn ssh_resolve_hostname(alias: &str) -> Option<String> {
    if alias.starts_with('-') { return None; }
    let mut c = Command::new("ssh");
    c.args(["-G", alias]);
    let o = output_timeout(c, 3).ok()?;
    if !o.status.success() { return None; }
    String::from_utf8_lossy(&o.stdout).lines()
        .find_map(|l| l.strip_prefix("hostname ").map(|h| h.trim().to_ascii_lowercase()))
}

pub(crate) fn is_github_dot_com(h: &str) -> bool { h == "github.com" || h == "ssh.github.com" }

/// O host do remote é o github.com? Direto, via alias do ssh (resolver injetável nos testes) ou,
/// sem ssh disponível, pela heurística de alias (`github.com-work`, `github-market4u`, `github`).
/// `github.empresa.com` (Enterprise) NÃO conta: tem ponto e não é github.com.
pub(crate) fn remote_is_github(r: &GitRemote, resolve: &dyn Fn(&str) -> Option<String>) -> bool {
    if is_github_dot_com(&r.host) { return true; }
    if !r.ssh { return false; }
    if let Some(real) = resolve(&r.host) {
        if is_github_dot_com(&real) { return true; }
        if real != r.host { return false; } // alias que aponta pra OUTRO host
    }
    r.host.starts_with("github.com") || (r.host.starts_with("github") && !r.host.contains('.'))
}

/// `owner/repo` do github.com a partir da URL do remote + se o host é alias (≠ "github.com"),
/// caso em que os comandos do gh devem receber `--repo owner/repo` explícito.
pub(crate) fn github_slug_from_url(raw: &str, resolve: &dyn Fn(&str) -> Option<String>) -> Result<(String, bool), String> {
    let r = parse_git_remote(raw).ok_or("não reconheci a URL do remote origin")?;
    if !remote_is_github(&r, resolve) {
        return Err(format!("criar PR pelo navegador só vale pra repos do github.com (o remote aponta pra {})", r.host));
    }
    Ok((format!("{}/{}", r.owner, r.name), r.host != "github.com"))
}

pub(crate) fn origin_url(repo: &PathBuf) -> Result<String, String> {
    let out = Command::new("git").arg("-C").arg(repo)
        .args(["config", "--get", "remote.origin.url"]).output().map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if raw.is_empty() { return Err("sem remote origin".into()); }
    Ok(raw)
}

pub(crate) fn github_slug_of(repo: &PathBuf) -> Result<(String, bool), String> {
    github_slug_from_url(&origin_url(repo)?, &ssh_resolve_hostname)
}

/// `--repo owner/repo` quando o origin usa alias de ssh (o gh pode não mapear o alias pro github.com).
pub(crate) fn gh_repo_args(repo: &PathBuf) -> Vec<String> {
    match github_slug_of(repo) {
        Ok((slug, true)) => vec!["--repo".into(), slug],
        _ => vec![],
    }
}
