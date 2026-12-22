// PULL REQUESTS — tudo o que o app faz com PR no GitHub via gh: abrir, ler estado, checagens, comentários, integrar.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- integração com Pull Requests (GitHub via gh) ----------
pub(crate) fn task_branch(state: &State<AppState>, task_id: &str) -> Result<String, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    conn.query_row("SELECT branch FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())
}
/// Head que realmente tem PR: a branch atual — ou, se ela foi RENOMEADA depois
/// do push (ex.: agent/... → feat/FND-853-...), o nome remoto antigo, que
/// sobrevive no upstream. (Sem isso, PR aberto "some" da UI após o rename.)
pub(crate) fn pr_head(state: &State<AppState>, task_id: &str) -> Result<(PathBuf, String), String> {
    let repo = repo_of(state)?;
    let branch = task_branch(state, task_id)?;
    let cands = pr_head_cands(&repo, &branch);
    let ra = gh_repo_args(&repo);
    for c in &cands {
        let mut v = gh_contas::gh_in(&repo);
        v.args(["pr", "view", c, "--json", "number"]).args(&ra).current_dir(&repo);
        if let Ok(o) = output_timeout(v, 10) {
            if o.status.success() {
                return Ok((repo, c.clone()));
            }
        }
    }
    Ok((repo, branch))
}
/// Heads possíveis do PR: a branch atual e o nome remoto antigo (upstream), se ela foi renomeada depois do push.
pub(crate) fn pr_head_cands(repo: &PathBuf, branch: &str) -> Vec<String> {
    let mut cands = vec![branch.to_string()];
    if let Ok(o) = Command::new("git")
        .arg("-C").arg(&repo)
        .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{branch}@{{upstream}}")])
        .output()
    {
        if o.status.success() {
            let up = String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("origin/").to_string();
            // upstream = tronco (a branch nasceu de origin/main e nunca subiu): não é nome antigo, é a base
            if !up.is_empty() && up != branch && !pr_real::is_trunk(&up, &[]) {
                cands.push(up);
            }
        }
    }
    cands
}

pub(crate) fn repo_slug(repo: &PathBuf) -> Result<String, String> {
    // origin via alias de ssh: o slug vem do próprio remote (o gh pode não resolver o alias)
    if let Ok((slug, true)) = github_slug_of(repo) {
        return Ok(slug);
    }
    let mut cmd = gh_contas::gh_in(repo);
    cmd.args(["repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"]).current_dir(repo);
    let out = output_timeout(cmd, 10)?;
    if !out.status.success() {
        return Err("sem repositório GitHub (gh)".to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnvCheck {
    /// "req" = sem isso a tarefa não roda · "rec" = recomendado (gh: só publicar/PR) · "opt" = opcional (túnel)
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) detail: String,
    pub(crate) fix: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ArtifactRaw {
    pub(crate) b64: String,
    pub(crate) mime: String,
    pub(crate) size: u64,
}

/// O NOME do arquivo diz que ele guarda segredo? (`.env`, `.env.homol`, chave SSH, `.p12`…) — espelho de `isSecretFile`
/// em src/git.ts. Modelos (`.env.example` e afins) passam.
pub(crate) fn is_secret_file(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    if name == ".env" { return true; }
    if let Some(suf) = name.strip_prefix(".env.") {
        return !suf.is_empty() && !["example", "sample", "template", "dist", "default", "defaults", "tpl", "schema"].contains(&suf);
    }
    if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(&name.as_str()) { return true; }
    [".p12", ".pfx", ".keystore", ".jks"].iter().any(|e| name.ends_with(e))
}

/// Depois de um `git add -A`: tira do índice todo arquivo de segredo NOVO (o que o projeto já rastreia fica) e devolve
/// a lista. Erro = não deu pra conferir — quem chama NÃO commita.
pub(crate) fn unstage_secret_files(repo: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("git").arg("-C").arg(repo).args(["diff", "--cached", "--name-only", "--diff-filter=A", "-z"]).output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(format!("não consegui conferir o que vai no commit: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    let held: Vec<String> = String::from_utf8_lossy(&out.stdout).split('\0').filter(|f| !f.is_empty() && is_secret_file(f)).map(|f| f.to_string()).collect();
    for lote in held.chunks(100) {
        let r = Command::new("git").arg("-C").arg(repo).args(["rm", "--cached", "-q", "--"]).args(lote).output().map_err(|e| e.to_string())?;
        if !r.status.success() { return Err(format!("não consegui tirar o arquivo de segredo do commit: {}", String::from_utf8_lossy(&r.stderr).trim())); }
    }
    Ok(held)
}

/// Commita o que estiver solto na worktree e faz push da branch (atualiza o PR).
#[tauri::command(async)]
pub(crate) fn push_task(state: State<AppState>, task_id: String) -> Result<String, String> {
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let _ = Command::new("git").arg("-C").arg(&wt).args(["add", "-A"]).output();
    // arquivo de segredo novo (.env e afins) nunca sobe: sai do índice antes do commit e fica só no disco
    let held = unstage_secret_files(Path::new(&wt))?;
    let st = Command::new("git").arg("-C").arg(&wt).args(["status", "--porcelain", "--untracked-files=no"]).output().map_err(|e| e.to_string())?;
    let mut committed = false;
    if !String::from_utf8_lossy(&st.stdout).trim().is_empty() {
        let c = Command::new("git").arg("-C").arg(&wt).args(["commit", "-m", "ajustes via Starfork"]).output().map_err(|e| e.to_string())?;
        if !c.status.success() {
            return Err(format!("commit falhou: {}", String::from_utf8_lossy(&c.stderr)));
        }
        committed = true;
    }
    let br = Command::new("git").arg("-C").arg(&wt).args(["rev-parse", "--abbrev-ref", "HEAD"]).output().map_err(|e| e.to_string())?;
    let branch = String::from_utf8_lossy(&br.stdout).trim().to_string();
    // recusado por credencial (conta errada) → acha a conta logada que enxerga o repo, grava no repo e tenta de novo
    let (p, switched) = gh_contas::git_push_any_account(&wt, &["push", "-u", "origin", &branch])?;
    if !p.status.success() {
        return Err(format!("push falhou: {}", String::from_utf8_lossy(&p.stderr)));
    }
    let note = switched.map(|a| format!(" · {}", gh_contas::push_note(&a))).unwrap_or_default();
    let seg = if held.is_empty() { String::new() } else { format!(" · {} arquivo(s) de segredo ficaram de fora ({})", held.len(), held.iter().take(3).cloned().collect::<Vec<_>>().join(", ")) };
    Ok(format!("{}push da {} feito ✓{note}{seg}", if committed { "commit + " } else { "" }, branch))
}

/// Branches candidatas a BASE do PR (remotas, sem as agent/*).
#[tauri::command(async)]
pub(crate) fn list_branches(state: State<AppState>) -> Result<Vec<String>, String> {
    let repo = repo_of(&state)?;
    let out = Command::new("git")
        .arg("-C").arg(&repo)
        .args(["branch", "-r", "--format", "%(refname:short)"])
        .output()
        .map_err(|e| e.to_string())?;
    let mut set: Vec<String> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let b = line.trim();
        if b.is_empty() || b.contains("HEAD") {
            continue;
        }
        let name = b.strip_prefix("origin/").unwrap_or(b).to_string();
        if !name.starts_with("agent/") && !set.contains(&name) {
            set.push(name);
        }
    }
    if !set.iter().any(|b| b == "main") {
        set.insert(0, "main".to_string());
    }
    Ok(set)
}

/// URL pra criar o PR no NAVEGADOR (a branch já foi empurrada). Fallback quando o
/// `gh` do dev não enxerga o repo (sem convite/SSO) mas o navegador dele SIM.
#[tauri::command(async)]
pub(crate) fn pr_compare_url(state: State<AppState>, task_id: String, base: String) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let (path, _) = github_slug_of(&repo)?;
    let branch = task_branch(&state, &task_id)?;
    let b = if base.trim().is_empty() { "main" } else { base.trim() };
    Ok(format!("https://github.com/{path}/compare/{b}...{branch}?expand=1"))
}
/// JSON da última linha do stdout do motor (o CLI imprime 1 objeto); sem JSON → erro com o stderr.
pub(crate) fn cli_json_line(stdout: &str, stderr: &str) -> Result<serde_json::Value, String> {
    stdout.lines().rev().map(str::trim).filter(|l| l.starts_with('{'))
        .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .ok_or_else(|| { let e = stderr.trim(); if e.is_empty() { "o motor não respondeu".to_string() } else { e.chars().take(300).collect() } })
}

/// PROVAS NO PR (src/pr-provas.ts): sobe as imagens/vídeos de prova da tarefa pro branch órfão `starfork-provas`
/// do repositório e devolve `{ links, note, needConfirm?, visibility?, setting? }`. `decide` (on|off) grava a opção do
/// projeto antes — a resposta do "repositório público: publicar os prints?". Pesado (rede): async, com teto de tempo.
#[tauri::command(async)]
pub(crate) fn pr_attach_proofs(state: State<AppState>, task_id: String, decide: Option<String>) -> Result<serde_json::Value, String> {
    let repo = active_repo(&state)?;
    let mut args = vec!["--disable-warning=ExperimentalWarning".to_string(), cli_path(&repo), "pr-provas".into(), task_id, "--repo".into(), repo.display().to_string()];
    if let Some(d) = decide.filter(|d| d == "on" || d == "off") { args.push("--decide".into()); args.push(d); }
    let mut c = node_cmd();
    c.args(&args).current_dir(&repo).env_remove("CARDUME_ROLE");
    let out = output_timeout(c, 300)?;
    cli_ok(cli_json_line(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))?)
}
/// `{ error }` do motor vira Err (a tela mostra "não consegui anexar as provas (motivo)" e tenta de novo depois).
pub(crate) fn cli_ok(v: serde_json::Value) -> Result<serde_json::Value, String> {
    match v.get("error").and_then(|e| e.as_str()) { Some(e) if !e.is_empty() => Err(e.to_string()), _ => Ok(v) }
}
/// Chave do .git/config com a opção do projeto — a MESMA do motor (src/pr-provas.ts PROVAS_SETTING_KEY).
pub(crate) const PROVAS_SETTING_KEY: &str = "starfork.provasNoPr";

/// Reescreve a seção "## Relatório Starfork" do corpo do PR aberto da tarefa (provas novas depois da abertura).
#[tauri::command(async)]
pub(crate) fn pr_update_report(state: State<AppState>, task_id: String, report: String, url: Option<String>) -> Result<serde_json::Value, String> {
    let repo = active_repo(&state)?;
    if !report.contains("## Relatório Starfork") { return Err("relatório vazio".into()); }
    let f = std::env::temp_dir().join(format!("starfork-relatorio-{}-{}.md", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    std::fs::write(&f, report.as_bytes()).map_err(|e| e.to_string())?;
    let mut c = node_cmd();
    let mut args = vec!["--disable-warning=ExperimentalWarning".to_string(), cli_path(&repo), "pr-relatorio".into(), task_id, "--file".into(), f.display().to_string(), "--repo".into(), repo.display().to_string()];
    if let Some(u) = url.filter(|u| u.starts_with("https://github.com/")) { args.push("--url".into()); args.push(u); }
    c.args(&args).current_dir(&repo).env_remove("CARDUME_ROLE");
    let out = output_timeout(c, 120);
    let _ = std::fs::remove_file(&f);
    let out = out?;
    cli_ok(cli_json_line(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))?)
}

/// Opção do projeto "Mostrar as provas no PR" (`starfork.provasNoPr` no .git/config): `value` on|off grava, "ask" volta
/// ao padrão (apaga a chave); devolve a atual ("" = padrão: liga em repositório privado, pergunta uma vez em público).
#[tauri::command(async)]
pub(crate) fn provas_setting(state: State<AppState>, value: Option<String>) -> Result<String, String> {
    let repo = active_repo(&state)?;
    if let Some(v) = value.filter(|v| !v.is_empty()) {
        let args: Vec<&str> = match v.as_str() {
            "on" | "off" => vec!["config", PROVAS_SETTING_KEY, &v],
            "ask" => vec!["config", "--unset-all", PROVAS_SETTING_KEY],
            _ => return Err("valor inválido (on|off|ask)".into()),
        };
        let o = Command::new("git").arg("-C").arg(&repo).args(&args).output().map_err(|e| e.to_string())?;
        // --unset de chave que não existe sai 5: já está no padrão
        if !o.status.success() && !(v == "ask" && o.status.code() == Some(5)) { return Err(String::from_utf8_lossy(&o.stderr).trim().to_string()); }
    }
    let o = Command::new("git").arg("-C").arg(&repo).args(["config", "--get", PROVAS_SETTING_KEY]).output().map_err(|e| e.to_string())?;
    let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
    Ok(if v == "on" || v == "off" { v } else { String::new() })
}

#[cfg(test)]
mod provas_pr_tests {
    use super::{cli_json_line, cli_ok, PROVAS_SETTING_KEY};
    #[test]
    fn chave_igual_a_do_motor_e_erro_do_motor_vira_err() {
        // src/pr-provas.ts: PROVAS_SETTING_KEY = "starfork.provasNoPr" (app/tests/provas-pr.test.mjs confere os dois lados)
        assert_eq!(PROVAS_SETTING_KEY, "starfork.provasNoPr");
        assert_eq!(cli_ok(serde_json::json!({ "links": {}, "note": "", "error": "boom" })).unwrap_err(), "boom");
        assert!(cli_ok(serde_json::json!({ "links": {}, "note": "" })).is_ok());
        assert_eq!(cli_json_line("{\"a\":1}\n{quebrado\n", "").unwrap()["a"], 1, "linha quebrada não esconde o JSON bom");
    }
    #[test]
    fn json_da_ultima_linha_ou_erro_com_stderr() {
        assert_eq!(cli_json_line("log\n{\"links\":{},\"note\":\"x\"}\n", "").unwrap()["note"], "x");
        assert_eq!(cli_json_line("", "  boom \n").unwrap_err(), "boom");
        assert_eq!(cli_json_line("nada", "").unwrap_err(), "o motor não respondeu");
    }
}

/// Abre um PR: faz push da branch da tarefa e cria o PR (base escolhida).
#[tauri::command(async)]
pub(crate) fn open_pr(state: State<AppState>, task_id: String, base: String, title: String, body: String) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let branch = task_branch(&state, &task_id)?;
    // já existe PR (na branch atual OU no nome antigo pós-rename)? devolve ele
    let ra = gh_repo_args(&repo);
    if let Ok((r2, head)) = pr_head(&state, &task_id) {
        let mut v = gh_contas::gh_in(&r2);
        v.args(["pr", "view", &head, "--json", "url", "-q", ".url"]).args(&ra).current_dir(&r2);
        if let Ok(o) = output_timeout(v, 10) {
            if o.status.success() {
                let u = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !u.is_empty() {
                    return Ok(u);
                }
            }
        }
    }
    let (push, _) = gh_contas::git_push_any_account(&repo, &["push", "-u", "origin", &branch])?;
    if !push.status.success() {
        return Err(format!("git push falhou: {}", String::from_utf8_lossy(&push.stderr)));
    }
    let create = || gh_contas::gh_in(&repo)
        .args(["pr", "create", "--head", &branch, "--base", &base, "--title", &title, "--body", &body])
        .args(&ra)
        .current_dir(&repo)
        .output()
        .map_err(|e| format!("gh indisponível: {e}"));
    let mut out = create()?;
    // a conta usada não enxerga o repo: descobre a conta logada que enxerga (sem `gh auth switch`) e — se o PR já
    // existir com ela (aberto por fora) — devolve ele em vez de abrir outro; senão tenta criar 1× mais
    if !out.status.success() && gh_no_repo_access(&String::from_utf8_lossy(&out.stderr)).is_some() {
        if let Ok((slug, _)) = github_slug_of(&repo) {
            if gh_contas::discover_query_account(&gh_bin(), &repo, &slug, true).is_some() {
                let heads = pr_head_cands(&repo, &branch);
                if let Ok(Some(p)) = pr_real::gh_find(&gh_bin(), &repo, &slug, "", &heads) {
                    if p.state == "OPEN" && !p.url.is_empty() { return Ok(p.url); }
                }
                out = create()?;
            }
        }
    }
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        if err.contains("already exists") {
            let u = gh_contas::gh_in(&repo).args(["pr", "view", &branch, "--json", "url", "-q", ".url"]).args(&ra).current_dir(&repo).output().map_err(|e| e.to_string())?;
            if u.status.success() {
                return Ok(String::from_utf8_lossy(&u.stdout).trim().to_string());
            }
        }
        if let Some(r) = gh_no_repo_access(&err) {
            // GH_NO_ACCESS: → a tela cai sozinha pro PR no navegador (a branch já foi enviada)
            return Err(format!("GH_NO_ACCESS: o gh logado não enxerga {r} — o push funcionou (o git usa outra credencial). Para o app gerenciar o PR, rode `gh auth login` com a conta que tem acesso; se a org usa SSO, `gh auth refresh -h github.com -s repo` e autorize."));
        }
        return Err(format!("gh pr create: {err}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Nome de branch que pode ir pro `git`/`gh` como argumento: nunca começa com '-', sem espaço, sem "..", só [A-Za-z0-9._/-].
pub(crate) fn branch_segura(b: &str) -> bool {
    !b.is_empty() && b.len() <= 200 && !b.starts_with('-') && !b.starts_with('/') && !b.ends_with('/') && !b.contains("..")
        && b.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrDeBranch { pub(crate) url: String, pub(crate) ja_existia: bool, pub(crate) head: String, pub(crate) base: String }
/// PR DE UMA BRANCH QUE JÁ EXISTE pra outra base (26/11, uso real: a tarefa já tinha sido integrada na main e a pessoa
/// queria o MESMO trabalho num PR pra homol — "abrir PR" só valia pra tarefa aberta). Não mexe em tarefa nenhuma: só
/// garante a branch no GitHub e abre (ou devolve, se já existir) o PR head → base. `head` vazio = a branch da tarefa.
#[tauri::command(async)]
pub(crate) fn pr_de_branch(state: State<AppState>, task_id: String, head: String, base: String, title: String, body: String) -> Result<PrDeBranch, String> {
    let repo = repo_of(&state)?;
    let head = if head.trim().is_empty() { task_branch(&state, &task_id)? } else { head.trim().to_string() };
    pr_de_branch_em(&gh_bin(), &repo, head.trim(), base.trim(), title.trim(), &body)
}
pub(crate) fn pr_de_branch_em(gh: &str, repo: &PathBuf, head: &str, base: &str, title: &str, body: &str) -> Result<PrDeBranch, String> {
    if !branch_segura(head) || !branch_segura(base) { return Err("nome de branch inválido".into()); }
    if head == base { return Err(format!("a branch e o destino são a mesma ({base})")); }
    if title.is_empty() { return Err("o PR precisa de um título".into()); }
    let ra = gh_repo_args(repo);
    let feito = |url: String, ja: bool| PrDeBranch { url, ja_existia: ja, head: head.to_string(), base: base.to_string() };
    // já existe PR aberto desta branch pra este destino? devolve ele (nunca abre dois iguais)
    let existente = || -> Option<String> {
        let mut v = gh_contas::gh_in_with(gh, repo);
        v.args(["pr", "list", "--head", head, "--base", base, "--state", "open", "--json", "url", "-q", ".[0].url"]).args(&ra).current_dir(repo);
        let o = output_timeout(v, 20).ok()?;
        let u = String::from_utf8_lossy(&o.stdout).trim().to_string();
        (o.status.success() && u.starts_with("http")).then_some(u)
    };
    if let Some(u) = existente() { return Ok(feito(u, true)); }
    // a branch existe nesta máquina: garante que o GitHub tem ela (sem forçar; se o remoto já está na frente, segue)
    let local = Command::new("git").arg("-C").arg(repo).args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{head}")]).output().map(|o| o.status.success()).unwrap_or(false);
    if local { let _ = gh_contas::git_push_any_account(repo, &["push", "-u", "origin", head]); }
    let mut c = gh_contas::gh_in_with(gh, repo);
    c.args(["pr", "create", "--head", head, "--base", base, "--title", title, "--body", body]).args(&ra).current_dir(repo);
    let out = output_timeout(c, 60).map_err(|e| format!("gh indisponível: {e}"))?;
    if out.status.success() {
        let u = String::from_utf8_lossy(&out.stdout).lines().rev().find(|l| l.trim().starts_with("http")).unwrap_or("").trim().to_string();
        return Ok(feito(u, false));
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if err.contains("already exists") { if let Some(u) = existente() { return Ok(feito(u, true)); } }
    if err.contains("No commits between") { return Err(format!("a {head} não tem nada que a {base} ainda não tenha — não há o que abrir")); }
    if err.to_lowercase().contains("head ref must be a branch") || err.contains("Head sha can't be blank") || err.contains("not found") && err.contains(head) {
        return Err(format!("a branch {head} não existe no GitHub{}", if local { " (o envio dela falhou)" } else { " nem nesta máquina" }));
    }
    if err.contains("Base ref must be a branch") { return Err(format!("a branch de destino {base} não existe no GitHub")); }
    if let Some(r) = gh_no_repo_access(&err) { return Err(format!("GH_NO_ACCESS: o gh logado não enxerga {r}")); }
    Err(format!("gh pr create: {}", err.chars().take(300).collect::<String>()))
}
#[cfg(all(test, unix))]
mod pr_de_branch_tests {
    use super::*;
    /// gh de mentira: `pr list` devolve o que estiver em lista.txt; `pr create` grava os argumentos e devolve o que estiver em cria.txt (ou falha com erro.txt)
    fn cena(nome: &str) -> (PathBuf, String) {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("sf-prbranch-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
        let gh = d.join("gh");
        std::fs::write(&gh, format!("#!/bin/sh\nD='{}'\nif [ \"$1 $2\" = 'pr list' ]; then cat \"$D/lista.txt\" 2>/dev/null; exit 0; fi\nif [ \"$1 $2\" = 'pr create' ]; then echo \"$@\" > \"$D/criou.txt\"; if [ -f \"$D/erro.txt\" ]; then cat \"$D/erro.txt\" >&2; exit 1; fi; cat \"$D/cria.txt\"; exit 0; fi\nexit 0\n", d.display())).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let repo = d.join("repo"); std::fs::create_dir_all(&repo).unwrap();
        assert!(Command::new("git").arg("-C").arg(&repo).args(["init", "-q"]).status().unwrap().success());
        (repo, gh.display().to_string())
    }
    #[test]
    fn branch_segura_barra_opcao_e_refspec() {
        for b in ["homol", "fix/FND-1260-ajuste", "release/1.2.x", "main"] { assert!(branch_segura(b), "{b}"); }
        for b in ["", "-D", "--force", "a b", "a..b", "a:b", "+main", "x;rm", "/x", "x/", "a~1"] { assert!(!branch_segura(b), "{b}"); }
    }
    #[test]
    fn abre_o_pr_da_branch_pro_destino_pedido() {
        let (repo, gh) = cena("abre"); let d = repo.parent().unwrap();
        std::fs::write(d.join("cria.txt"), "Creating pull request\nhttps://github.com/o/r/pull/31\n").unwrap();
        let r = pr_de_branch_em(&gh, &repo, "fix/LW-47-ajuste", "homol", "LW-47: ajuste (homol)", "corpo").unwrap();
        assert_eq!(r.url, "https://github.com/o/r/pull/31"); assert!(!r.ja_existia); assert_eq!(r.base, "homol");
        let args = std::fs::read_to_string(d.join("criou.txt")).unwrap();
        assert!(args.contains("--head fix/LW-47-ajuste --base homol"), "{args}");
    }
    #[test]
    fn pr_que_ja_existe_volta_sem_abrir_outro() {
        let (repo, gh) = cena("existe"); let d = repo.parent().unwrap();
        std::fs::write(d.join("lista.txt"), "https://github.com/o/r/pull/30\n").unwrap();
        let r = pr_de_branch_em(&gh, &repo, "fix/LW-47-ajuste", "homol", "t", "").unwrap();
        assert!(r.ja_existia); assert_eq!(r.url, "https://github.com/o/r/pull/30"); assert!(!d.join("criou.txt").exists(), "não pode criar outro");
    }
    #[test]
    fn erros_viram_frase_e_entrada_ruim_nem_chega_no_gh() {
        let (repo, gh) = cena("erros"); let d = repo.parent().unwrap();
        assert!(pr_de_branch_em(&gh, &repo, "--force", "homol", "t", "").is_err());
        assert!(pr_de_branch_em(&gh, &repo, "homol", "homol", "t", "").unwrap_err().contains("mesma"));
        assert!(pr_de_branch_em(&gh, &repo, "fix/x", "homol", "", "").unwrap_err().contains("título"));
        assert!(!d.join("criou.txt").exists());
        std::fs::write(d.join("erro.txt"), "pull request create failed: GraphQL: No commits between homol and fix/x (createPullRequest)").unwrap();
        assert!(pr_de_branch_em(&gh, &repo, "fix/x", "homol", "t", "").unwrap_err().contains("não tem nada que a homol"));
        std::fs::write(d.join("erro.txt"), "pull request create failed: GraphQL: Head sha can't be blank, Base sha can't be blank, Head ref must be a branch (createPullRequest)").unwrap();
        assert!(pr_de_branch_em(&gh, &repo, "fix/x", "homol", "t", "").unwrap_err().contains("não existe no GitHub"));
    }
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrComment {
    pub(crate) path: Option<String>,
    pub(crate) line: Option<i64>,
    pub(crate) author: String,
    pub(crate) body: String,
    pub(crate) is_bot: bool,
    /// id do comentário (review inline OU conversa — este parseado da url #issuecomment-N)
    pub(crate) id: Option<i64>,
    /// este comentário é uma RESPOSTA a outro (thread)
    pub(crate) in_reply_to: Option<i64>,
    /// endereçado: thread → a última palavra começa com "✔" OU é uma RESPOSTA sua (conta do gh);
    /// conversa → um comentário POSTERIOR "✔ …" (seu/do bot, ou que cita este) fechou o assunto.
    /// Autoria sozinha nunca conta: quem revisa o próprio PR (agente commitando com a sua conta) tem os
    /// próprios comentários como pendência de verdade.
    pub(crate) answered: bool,
    /// thread de review marcada como resolvida no GitHub
    pub(crate) resolved: bool,
    /// o código comentado mudou depois (GitHub marca a thread como desatualizada)
    pub(crate) outdated: bool,
    /// id (node) da thread de review — resolver via GraphQL (resolveReviewThread)
    pub(crate) thread_id: Option<String>,
    /// autor do último comentário da thread
    pub(crate) last_author: String,
    /// link direto do comentário no GitHub
    pub(crate) url: String,
    pub(crate) created_at: String,
}
/// Resumo de review (APPROVED/CHANGES_REQUESTED/COMMENTED) com texto — o corpo do review.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrReview {
    pub(crate) id: String,
    pub(crate) author: String,
    pub(crate) body: String,
    pub(crate) state: String,
    pub(crate) submitted_at: String,
    pub(crate) is_bot: bool,
    pub(crate) url: String,
    /// o mesmo autor deu um review decisivo DEPOIS (aprovou/pediu mudanças de novo/foi dispensado):
    /// este não vale mais — um "pediu mudanças" antigo não volta pro rework
    pub(crate) superseded: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrInfo {
    pub(crate) exists: bool,
    pub(crate) number: i64,
    pub(crate) url: String,
    pub(crate) state: String,
    pub(crate) decision: String,
    pub(crate) mergeable: String,
    pub(crate) body: String,
    pub(crate) comments: Vec<PrComment>,
    pub(crate) reviews: Vec<PrReview>,
    pub(crate) is_draft: bool,
    pub(crate) merge_state_status: String,
    pub(crate) base_ref_name: String,
    pub(crate) checks_total: i64,
    pub(crate) checks_fail: i64,
    pub(crate) checks_pending: i64,
    /// nomes das checagens que falharam (o "pedir pro agente corrigir as checagens" da tela do PR cita quais)
    pub(crate) failing_checks: Vec<String>,
    /// login da conta do gh (quem "respondeu" as threads)
    pub(crate) gh_user: String,
    /// quando o PR foi aberto (ISO 8601 do GitHub; vazio = desconhecido) — linha do tempo e "do pedido ao PR"
    pub(crate) created_at: String,
    /// tamanho do PR segundo o GitHub (+/− e arquivos) — a FONTE do número de uma tarefa integrada (o diff local
    /// contra uma main defasada contava o avanço inteiro da main: "+132189 −3107 · 924 arquivos")
    pub(crate) additions: i64,
    pub(crate) deletions: i64,
    pub(crate) changed_files: i64,
    /// commit da ponta do PR (headRefOid) — o vigia do CI (83-verificacao.js) trata cada falha UMA vez por commit
    pub(crate) head_sha: String,
    /// ids das execuções do GitHub Actions das checagens que falharam (pra `gh run view <id> --log-failed`)
    pub(crate) failing_runs: Vec<String>,
}

pub(crate) fn pr_is_bot(a: &str) -> bool {
    let l = a.to_lowercase();
    l.contains("coderabbit") || l.contains("[bot]")
}

/// "Respondido" (thread de review) = a última palavra começa com ✔ (padrão das respostas do agente) OU é
/// uma RESPOSTA da sua conta. Um comentário sozinho seu NÃO está respondido: quando o agente usa a sua
/// conta e você revisa o PR dele, o seu próprio comentário é pendência (antes nascia "tratado").
pub(crate) fn pr_thread_answered(n_comments: usize, last_author: &str, last_body: &str, me: &str) -> bool {
    last_body.trim_start().starts_with('✔') || (n_comments > 1 && !me.is_empty() && last_author.eq_ignore_ascii_case(me))
}

/// Conversa do PR (issue comments, lista plana e cronológica): um comentário está respondido quando um
/// comentário POSTERIOR começa com "✔" E cita este (link, #id ou @autor) — o agente é instruído a colar o link. O próprio "✔ …" é resposta, não pendência. Autoria sozinha não conta.
pub(crate) fn pr_mark_conv_answered(conv: &mut [PrComment], me: &str) {
    let n = conv.len();
    let mut marks = vec![false; n];
    for i in 0..n {
        let c = &conv[i];
        if c.body.trim_start().starts_with('✔') {
            marks[i] = true;
            continue;
        }
        let later = |j: usize| -> bool {
            let (a, b) = (&conv[i].created_at, &conv[j].created_at);
            if !a.is_empty() && !b.is_empty() && a != b { b > a } else { j > i }
        };
        let id_tx = c.id.map(|x| x.to_string());
        let mention = format!("@{}", c.author).to_lowercase();
        marks[i] = (0..n).any(|j| {
            if j == i || !later(j) {
                return false;
            }
            let r = &conv[j];
            if !r.body.trim_start().starts_with('✔') {
                return false;
            }
            let low = r.body.to_lowercase();
            let cites = (!c.url.is_empty() && r.body.contains(&c.url))
                || id_tx.as_ref().map(|t| r.body.contains(t.as_str())).unwrap_or(false)
                || (!c.author.is_empty() && low.contains(&mention));
            // precisa CITAR este comentário: um "✔" genérico não fecha os comentários de outras pessoas
            cites
        });
    }
    for (c, m) in conv.iter_mut().zip(marks) {
        c.answered = m;
    }
}

/// reviews do `gh pr view --json reviews` → resumos com texto; marca como `superseded` o review que o mesmo
/// autor já substituiu por outro decisivo (APPROVED / CHANGES_REQUESTED / DISMISSED) depois.
pub(crate) fn pr_parse_reviews(arr: &serde_json::Value, url: &str) -> Vec<PrReview> {
    let mut out = vec![];
    let Some(rs) = arr.as_array() else { return out };
    let login = |r: &serde_json::Value| r["author"]["login"].as_str().unwrap_or("").to_string();
    for (i, r) in rs.iter().enumerate() {
        let body = r["body"].as_str().unwrap_or("").to_string();
        if body.trim().is_empty() {
            continue;
        }
        let author = login(r);
        let at = r["submittedAt"].as_str().unwrap_or("").to_string();
        let superseded = rs.iter().enumerate().any(|(j, o)| {
            if j == i || !login(o).eq_ignore_ascii_case(&author) {
                return false;
            }
            let decisive = matches!(o["state"].as_str().unwrap_or(""), "APPROVED" | "CHANGES_REQUESTED" | "DISMISSED");
            let oat = o["submittedAt"].as_str().unwrap_or("");
            let after = if !at.is_empty() && !oat.is_empty() && oat != at { oat > at.as_str() } else { j > i };
            decisive && after
        });
        out.push(PrReview {
            id: r["id"].as_str().unwrap_or("").to_string(),
            is_bot: pr_is_bot(&author),
            author,
            body,
            state: r["state"].as_str().unwrap_or("").to_string(),
            submitted_at: at,
            url: url.to_string(),
            superseded,
        });
    }
    out
}

/// chave do comentário igual à da UI (prCmtKey no 21-pull-request.js): id numérico, senão autor:início do texto
pub(crate) fn pr_cmt_key(c: &PrComment) -> String {
    match c.id {
        Some(id) => id.to_string(),
        None => format!("{}:{}", c.author, c.body.chars().take(40).collect::<String>()),
    }
}

/// gh pr view falhou porque NÃO HÁ PR (ou o repo não tem GitHub) — isso é "sem PR", não erro de rede.
pub(crate) fn gh_says_no_pr(stderr: &str) -> bool {
    let l = stderr.to_lowercase();
    l.contains("no pull requests found")
        || l.contains("no open pull requests")
        || l.contains("could not find pull request")
        || l.contains("none of the git remotes")
        || l.contains("no git remotes")
        || l.contains("not a git repository")
}

/// "GraphQL: Could not resolve to a Repository with the name 'org/repo'" = a conta logada no gh NÃO
/// enxerga o repo (outra conta, sem convite, SSO não autorizado). Não é rede nem "sem PR": devolve o repo.
pub(crate) fn gh_no_repo_access(stderr: &str) -> Option<String> {
    let i = stderr.find("Could not resolve to a Repository")?;
    let rest = &stderr[i..];
    let name = rest.split('\'').nth(1).unwrap_or("").trim();
    Some(if name.is_empty() { "este repositório".to_string() } else { name.to_string() })
}

/// statusCheckRollup → (total, falhando, pendentes). CheckRun usa status/conclusion; StatusContext usa state.
/// nomes das checagens que falharam no statusCheckRollup (CheckRun.name / StatusContext.context)
pub(crate) fn pr_failing_checks(rollup: &serde_json::Value) -> Vec<String> {
    let mut out = vec![];
    if let Some(arr) = rollup.as_array() {
        for c in arr {
            let is_ctx = c["__typename"].as_str() == Some("StatusContext") || (c.get("state").is_some() && c.get("status").is_none());
            let failed = if is_ctx {
                matches!(c["state"].as_str().unwrap_or(""), "FAILURE" | "ERROR")
            } else {
                let status = c["status"].as_str().unwrap_or("");
                (status.is_empty() || status == "COMPLETED")
                    && matches!(c["conclusion"].as_str().unwrap_or(""), "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE")
            };
            if failed {
                let n = c["name"].as_str().or_else(|| c["context"].as_str()).unwrap_or("").trim().to_string();
                if !n.is_empty() && !out.contains(&n) { out.push(n); }
            }
        }
    }
    out
}
pub(crate) fn pr_checks_summary(rollup: &serde_json::Value) -> (i64, i64, i64) {
    let (mut tot, mut fail, mut pend) = (0i64, 0i64, 0i64);
    if let Some(arr) = rollup.as_array() {
        for c in arr {
            tot += 1;
            let is_ctx = c["__typename"].as_str() == Some("StatusContext") || (c.get("state").is_some() && c.get("status").is_none());
            if is_ctx {
                match c["state"].as_str().unwrap_or("") {
                    "FAILURE" | "ERROR" => fail += 1,
                    "PENDING" | "EXPECTED" => pend += 1,
                    _ => {}
                }
            } else {
                let status = c["status"].as_str().unwrap_or("");
                if !status.is_empty() && status != "COMPLETED" {
                    pend += 1;
                } else {
                    match c["conclusion"].as_str().unwrap_or("") {
                        "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => fail += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    (tot, fail, pend)
}

/// Resposta do GraphQL reviewThreads → comentários achatados (raiz + respostas com in_reply_to).
pub(crate) fn pr_parse_review_threads(v: &serde_json::Value, me: &str) -> Vec<PrComment> {
    let mut out = vec![];
    let threads = &v["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"];
    let Some(ths) = threads.as_array() else { return out };
    for th in ths {
        let Some(cs) = th["comments"]["nodes"].as_array() else { continue };
        if cs.is_empty() {
            continue;
        }
        let login = |c: &serde_json::Value| c["author"]["login"].as_str().unwrap_or("").to_string();
        let last = cs.last().unwrap();
        let last_author = login(last);
        let answered = pr_thread_answered(cs.len(), &last_author, last["body"].as_str().unwrap_or(""), me);
        let resolved = th["isResolved"].as_bool().unwrap_or(false);
        let outdated = th["isOutdated"].as_bool().unwrap_or(false);
        let thread_id = th["id"].as_str().map(|s| s.to_string());
        let root_id = cs[0]["databaseId"].as_i64();
        for (i, c) in cs.iter().enumerate() {
            let body = c["body"].as_str().unwrap_or("").to_string();
            if body.trim().is_empty() {
                continue;
            }
            let author = login(c);
            out.push(PrComment {
                path: c["path"].as_str().map(|s| s.to_string()),
                line: c["line"].as_i64().or_else(|| c["originalLine"].as_i64()),
                is_bot: pr_is_bot(&author),
                author,
                body,
                id: c["databaseId"].as_i64(),
                // resposta aponta pra raiz (-1 se a raiz veio sem id: continua sendo "resposta", não vira card)
                in_reply_to: if i == 0 { None } else { Some(root_id.unwrap_or(-1)) },
                answered,
                resolved,
                outdated,
                thread_id: thread_id.clone(),
                last_author: last_author.clone(),
                url: c["url"].as_str().unwrap_or("").to_string(),
                created_at: c["createdAt"].as_str().unwrap_or("").to_string(),
            });
        }
    }
    out
}

/// Login da conta do gh que fala com ESTE repo (a gravada nele ou a ativa) — cache de 10 min por conta.
pub(crate) fn gh_user_login(repo: &PathBuf) -> String {
    static CACHE: Mutex<Option<(String, String, std::time::Instant)>> = Mutex::new(None);
    let key = gh_contas::query_account(repo).unwrap_or_default();
    if let Some((k, u, at)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *k == key && at.elapsed() < std::time::Duration::from_secs(600) {
            return u.clone();
        }
    }
    let mut c = gh_contas::gh_in(repo);
    c.args(["api", "user", "-q", ".login"]).current_dir(repo);
    match output_timeout(c, 10) {
        Ok(o) if o.status.success() => {
            let u = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !u.is_empty() {
                *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, u.clone(), std::time::Instant::now()));
            }
            u
        }
        _ => String::new(),
    }
}

/// Status do PR da tarefa: estado, decisão (aprovado/mudanças), checks, reviews e comentários
/// (conversa + threads inline com resolvido/desatualizado — inclui CodeRabbit e pessoas).
/// Falha de rede/gh vira ERRO (a UI diz "não consegui falar com o GitHub"); só "não há PR" vira exists:false.
#[tauri::command(async)]
pub(crate) fn pr_status(state: State<AppState>, task_id: String) -> Result<PrInfo, String> {
    let (repo, branch) = pr_head(&state, &task_id)?;
    let empty = PrInfo {
        exists: false, number: 0, url: String::new(), state: String::new(), decision: String::new(), mergeable: String::new(), body: String::new(),
        comments: vec![], reviews: vec![], is_draft: false, merge_state_status: String::new(), base_ref_name: String::new(),
        checks_total: 0, checks_fail: 0, checks_pending: 0, failing_checks: vec![], gh_user: String::new(), created_at: String::new(),
        additions: 0, deletions: 0, changed_files: 0, head_sha: String::new(), failing_runs: vec![],
    };
    let run_view = || {
        let mut vcmd = gh_contas::gh_in(&repo);
        vcmd.args(["pr", "view", &branch, "--json", "number,url,state,reviewDecision,mergeable,body,comments,reviews,statusCheckRollup,isDraft,mergeStateStatus,baseRefName,headRefOid,createdAt,additions,deletions,changedFiles"]).args(gh_repo_args(&repo)).current_dir(&repo);
        output_timeout(vcmd, 12).map_err(|e| format!("sem resposta do GitHub (gh): {e}"))
    };
    let mut view = run_view()?;
    // a conta usada não enxerga o repo (org de OUTRA conta logada): descobre a certa (sem `gh auth switch`) e tenta 1× mais
    if !view.status.success() && gh_no_repo_access(&String::from_utf8_lossy(&view.stderr)).is_some() {
        if let Ok((slug, _)) = github_slug_of(&repo) {
            if gh_contas::discover_query_account(&gh_bin(), &repo, &slug, false).is_some() {
                view = run_view()?;
            }
        }
    }
    if !view.status.success() {
        let err = String::from_utf8_lossy(&view.stderr).to_string();
        if gh_says_no_pr(&err) {
            return Ok(empty);
        }
        if let Some(r) = gh_no_repo_access(&err) {
            return Err(format!("GH_NO_ACCESS: nenhuma conta logada no gh enxerga {r} — adicione a conta que enxerga esse repositório (`gh auth login`); se a org usa SSO, `gh auth refresh -h github.com -s repo` e autorize"));
        }
        return Err(format!("gh pr view falhou: {}", err.trim()));
    }
    let v: serde_json::Value = serde_json::from_slice(&view.stdout).map_err(|e| e.to_string())?;
    let number = v["number"].as_i64().unwrap_or(0);
    let is_bot = pr_is_bot;
    let mut me = String::new();
    let mut comments: Vec<PrComment> = vec![];
    // threads inline via GraphQL: traz resolvido/desatualizado (o REST não tem) + o login da conta (viewer)
    let slug = if number > 0 { repo_slug(&repo).ok() } else { None };
    let mut got_threads = false;
    if let Some(slug) = slug.as_ref() {
        if let Some((owner, name)) = slug.split_once('/') {
            let q = "query($owner:String!,$name:String!,$num:Int!){viewer{login} repository(owner:$owner,name:$name){pullRequest(number:$num){reviewThreads(first:100){nodes{id isResolved isOutdated comments(first:50){nodes{databaseId author{login} body path line originalLine createdAt url}}}}}}}";
            let mut gcmd = gh_contas::gh_in(&repo);
            gcmd.args(["api", "graphql", "-f", &format!("query={q}"), "-f", &format!("owner={owner}"), "-f", &format!("name={name}"), "-F", &format!("num={number}")]).current_dir(&repo);
            if let Ok(o) = output_timeout(gcmd, 15) {
                if o.status.success() {
                    if let Ok(gv) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                        if gv["data"]["repository"]["pullRequest"].is_object() {
                            me = gv["data"]["viewer"]["login"].as_str().unwrap_or("").to_string();
                            comments.extend(pr_parse_review_threads(&gv, &me));
                            got_threads = true;
                        }
                    }
                }
            }
        }
    }
    if me.is_empty() {
        me = gh_user_login(&repo);
    }
    // conversa do PR (issue comments)
    let mut conv: Vec<PrComment> = vec![];
    if let Some(arr) = v["comments"].as_array() {
        for c in arr {
            let author = c["author"]["login"].as_str().unwrap_or("").to_string();
            let body = c["body"].as_str().unwrap_or("").to_string();
            if body.trim().is_empty() {
                continue;
            }
            let url = c["url"].as_str().unwrap_or("").to_string();
            // id numérico sai da url (#issuecomment-N) — o "id" do gh aqui é node id
            let id = url.rsplit_once("#issuecomment-").and_then(|(_, n)| n.parse::<i64>().ok());
            let bot = is_bot(&author);
            conv.push(PrComment {
                // "respondido" é decidido abaixo (pr_mark_conv_answered): autoria sozinha não conta
                // minimizado no GitHub (resolvido/desatualizado/spam) não é mais pendência
                resolved: c["isMinimized"].as_bool().unwrap_or(false),
                last_author: author.clone(),
                created_at: c["createdAt"].as_str().unwrap_or("").to_string(),
                author, body, is_bot: bot, id, url,
                ..Default::default()
            });
        }
    }
    pr_mark_conv_answered(&mut conv, &me);
    comments.splice(0..0, conv);
    // fallback: GraphQL falhou → REST antigo (sem resolvido/desatualizado; "respondido" = tem resposta)
    if !got_threads && number > 0 {
        if let Some(slug) = slug.as_ref() {
            let mut acmd = gh_contas::gh_in(&repo);
            acmd.args(["api", &format!("repos/{}/pulls/{}/comments", slug, number), "--paginate"]).current_dir(&repo);
            if let Ok(o) = output_timeout(acmd, 15) {
                if o.status.success() {
                    if let Ok(arr) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                        if let Some(a) = arr.as_array() {
                            let mut rest: Vec<PrComment> = vec![];
                            for c in a {
                                let author = c["user"]["login"].as_str().unwrap_or("").to_string();
                                let body = c["body"].as_str().unwrap_or("").to_string();
                                if body.trim().is_empty() {
                                    continue;
                                }
                                let path = c["path"].as_str().map(|s| s.to_string());
                                let line = c["line"].as_i64().or_else(|| c["original_line"].as_i64());
                                let bot = is_bot(&author);
                                rest.push(PrComment {
                                    path, line, is_bot: bot, id: c["id"].as_i64(), in_reply_to: c["in_reply_to_id"].as_i64(),
                                    last_author: author.clone(), author, body,
                                    url: c["html_url"].as_str().unwrap_or("").to_string(),
                                    created_at: c["created_at"].as_str().unwrap_or("").to_string(),
                                    ..Default::default()
                                });
                            }
                            // marca como RESPONDIDO todo comentário cuja thread tem resposta
                            let replied: std::collections::HashSet<i64> = rest.iter().filter_map(|c| c.in_reply_to).collect();
                            for c in rest.iter_mut() {
                                if let Some(cid) = c.id {
                                    if replied.contains(&cid) {
                                        c.answered = true;
                                    }
                                }
                            }
                            comments.extend(rest);
                        }
                    }
                }
            }
        }
    }
    let url = v["url"].as_str().unwrap_or("").to_string();
    // resumos de review com texto (o "request changes" com explicação não aparecia em lugar nenhum)
    let reviews: Vec<PrReview> = pr_parse_reviews(&v["reviews"], &url);
    let (checks_total, checks_fail, checks_pending) = pr_checks_summary(&v["statusCheckRollup"]);
    let failing_checks = pr_failing_checks(&v["statusCheckRollup"]);
    // PERSISTE o PR na tarefa (spec.prUrl): sem isso o link só existia "ao
    // vivo" via gh — snapshot/sync do time ficavam com pr_url nulo pra sempre.
    if !url.is_empty() {
        // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
        let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = db_path_now {
            if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(4000));
                if let Ok(spec_str) = conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)) {
                    if let Ok(mut spec) = serde_json::from_str::<serde_json::Value>(&spec_str) {
                        if spec["prUrl"].as_str() != Some(url.as_str()) {
                            spec["prUrl"] = serde_json::json!(url);
                            spec["prNumber"] = serde_json::json!(number);
                            let _ = conn.execute("UPDATE task SET spec_json=?1 WHERE id=?2", params![spec.to_string(), task_id]);
                        }
                    }
                }
            }
        }
    }
    let pr_state = v["state"].as_str().unwrap_or("").to_string();
    // Auto-sync: PR MERGEADO (inclusive fechado/mergeado no GitHub, fora do app)
    // → a tarefa vira 'merged'. Sem isto ela fica presa em 'review' pra sempre
    // depois de um merge externo. Não sobrescreve estado já terminal.
    if pr_state == "MERGED" {
        // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
        let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = db_path_now {
            if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(4000));
                // integrada fora do app: o caminho único (status, data de conclusão, claims, worktree)
                task_mark_merged(&state, &task_id, true);
                // o tamanho da tarefa integrada é o do PR (fonte única: diffstat — card, Entrega, celular leem dali)
                diffstat_from_pr(&conn, &task_id, &v);
            }
        }
    }
    Ok(PrInfo {
        exists: true,
        number,
        url,
        state: pr_state,
        decision: v["reviewDecision"].as_str().unwrap_or("").to_string(),
        mergeable: v["mergeable"].as_str().unwrap_or("").to_string(),
        body: v["body"].as_str().unwrap_or("").to_string(),
        comments,
        reviews,
        is_draft: v["isDraft"].as_bool().unwrap_or(false),
        merge_state_status: v["mergeStateStatus"].as_str().unwrap_or("").to_string(),
        base_ref_name: v["baseRefName"].as_str().unwrap_or("").to_string(),
        checks_total,
        checks_fail,
        checks_pending,
        failing_checks,
        gh_user: me,
        created_at: v["createdAt"].as_str().unwrap_or("").to_string(),
        additions: v["additions"].as_i64().unwrap_or(0),
        deletions: v["deletions"].as_i64().unwrap_or(0),
        changed_files: v["changedFiles"].as_i64().unwrap_or(0),
        head_sha: v["headRefOid"].as_str().unwrap_or("").to_string(),
        failing_runs: pr_failing_runs(&v["statusCheckRollup"]),
    })
}

/// Link de PR do GitHub válido → (owner/repo, número). Só `https://github.com/<o>/<r>/pull/<n>` (com ou sem sufixo).
pub(crate) fn parse_pr_link(url: &str) -> Option<(String, u64)> {
    let u = url.trim();
    let rest = u.strip_prefix("https://github.com/").or_else(|| u.strip_prefix("http://github.com/")).or_else(|| u.strip_prefix("github.com/"))?;
    let mut it = rest.split('/');
    let (o, r, kw, n) = (it.next()?, it.next()?, it.next()?, it.next()?);
    let ok = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !ok(o) || !ok(r) || kw != "pull" { return None; }
    let n: u64 = n.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    if n == 0 { None } else { Some((format!("{o}/{r}"), n)) }
}

/// Grava prUrl/prNumber no spec da tarefa (só se mudou).
pub(crate) fn task_set_pr(state: &State<AppState>, task_id: &str, url: &str, number: u64) {
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(path) = db_path_now else { return };
    let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) else { return };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(4000));
    if let Ok(spec_str) = conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)) {
        let mut spec = serde_json::from_str::<serde_json::Value>(&spec_str).unwrap_or_else(|_| serde_json::json!({}));
        if !spec.is_object() { spec = serde_json::json!({}); }
        if spec["prUrl"].as_str() != Some(url) || spec["prNumber"].as_u64() != Some(number) {
            spec["prUrl"] = serde_json::json!(url);
            spec["prNumber"] = serde_json::json!(number);
            let _ = conn.execute("UPDATE task SET spec_json=?1 WHERE id=?2", params![spec.to_string(), task_id]);
        }
    }
}

pub(crate) fn task_unset_pr(state: &State<AppState>, task_id: &str) {
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(path) = db_path_now else { return };
    let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) else { return };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(4000));
    if let Ok(spec_str) = conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)) {
        let mut spec = serde_json::from_str::<serde_json::Value>(&spec_str).unwrap_or_else(|_| serde_json::json!({}));
        if let Some(o) = spec.as_object_mut() {
            if o.remove("prUrl").is_some() | o.remove("prNumber").is_some() {
                let _ = conn.execute("UPDATE task SET spec_json=?1 WHERE id=?2", params![spec.to_string(), task_id]);
            }
        }
    }
}
/// Desfaz um "integrada" que veio de PR errado: volta pra revisão (a worktree é recriada ao falar com a tarefa).
pub(crate) fn task_unmerge(state: &State<AppState>, task_id: &str) -> bool {
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(path) = db_path_now else { return false };
    let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) else { return false };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let ok = conn.execute("UPDATE task SET status='review' WHERE id=?1 AND status='merged'", params![task_id]).unwrap_or(0) > 0;
    if ok { task_mark_closed(&conn, task_id, false, 0); }
    ok
}

/// CONFERE o PR da tarefa de verdade (barato: 1 `gh pr list` por head; sem gh/sem acesso → git). Acha o PR pela branch
/// mesmo sem prUrl, com a conta ligada ao projeto; grava prUrl/número; PR MERGED (ou conteúdo já na base, pelo git) →
/// tarefa integrada pelo caminho único (task_mark_merged). Nunca falha calado: o motivo volta em `reason`/`errKind`.
#[tauri::command(async)]
pub(crate) fn pr_sync_task(state: State<AppState>, task_id: String, base: Option<String>, force: Option<bool>) -> Result<pr_real::PrSync, String> {
    let repo = repo_of(&state)?;
    let (branch, spec_str, created, tbase, status, flag): (String, String, i64, String, String, String) = {
        let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&path)?;
        let _ = conn.execute("ALTER TABLE task ADD COLUMN flag TEXT", []);
        conn.query_row(
            "SELECT branch, COALESCE(spec_json,'{}'), COALESCE(created_at,0), COALESCE(base,''), status, COALESCE(flag,'') FROM task WHERE id=?1",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        ).map_err(|e| e.to_string())?
    };
    let spec: serde_json::Value = serde_json::from_str(&spec_str).unwrap_or_default();
    let pr_url = spec["prUrl"].as_str().unwrap_or("").to_string();
    let base = base.filter(|b| !b.trim().is_empty())
        .or_else(|| spec["prBase"].as_str().map(String::from).filter(|b| !b.is_empty()))
        .or_else(|| Some(tbase.clone()).filter(|b| !b.is_empty()))
        .unwrap_or_else(|| "main".into());
    let since = if created > 0 && created < 100_000_000_000 { created * 1000 } else { created };
    let mut ended = ["merged", "done", "cancelled"].contains(&status.as_str()) || flag == "closed";
    let heads = pr_head_cands(&repo, &branch);
    let slug = github_slug_of(&repo).map(|(s, _)| s).unwrap_or_default();
    let gh = gh_bin();
    let mut out = pr_real::PrSync { head: branch.clone(), ..Default::default() };
    let mut gh_err: Option<String> = None;
    if slug.is_empty() && pr_url.is_empty() {
        gh_err = Some("nogithub".into());
    } else {
        let mut found = pr_real::gh_find_any_account(&gh, &repo, &slug, &pr_url, &heads, force.unwrap_or(false));
        // link gravado aponta pro PR de OUTRA branch (ex.: o antigo main→main que a busca pelo upstream achava):
        // desfaz o link e — se ela virou "integrada" por ele e o conteúdo NÃO está na base — volta pra revisão
        if let Ok(Some(p)) = &found {
            if !pr_url.is_empty() && pr_real::link_bogus(&p.head, &branch, &heads) {
                web_log(format!("[pr] {task_id}: PR #{} (head {}) não é da branch {branch} — link desfeito", p.number, p.head));
                task_unset_pr(&state, &task_id);
                if status == "merged" && flag != "closed" {
                    let (gst, _) = pr_real::git_verdict(&repo, &branch, &base, since, false);
                    if gst != "MERGED" && task_unmerge(&state, &task_id) { ended = false; }
                }
                found = pr_real::gh_find_any_account(&gh, &repo, &slug, "", &heads, false);
            }
        }
        match found {
            Ok(Some(p)) => {
                out.source = "gh".into();
                out.account = gh_contas::query_account(&repo).unwrap_or_default();
                if !p.url.is_empty() { task_set_pr(&state, &task_id, &p.url, p.number); }
                out.state = p.state.clone();
                out.number = p.number;
                out.url = p.url;
                if !p.head.is_empty() { out.head = p.head; }
                if out.state == "MERGED" && !ended { out.flipped = task_mark_merged(&state, &task_id, true); }
                return Ok(out);
            }
            Ok(None) => { out.source = "gh".into(); out.state = "NONE".into(); }
            Err(e) => gh_err = Some(e),
        }
    }
    // sem PR no GitHub, ou o gh não serviu: o git diz se o conteúdo já entrou na base (merge local, squash, rebase)
    let (gst, why) = pr_real::git_verdict(&repo, &out.head, &base, since, true);
    if gst == "MERGED" {
        out.source = "git".into();
        out.state = "MERGED".into();
        out.reason = why;
        if !ended { out.flipped = task_mark_merged(&state, &task_id, true); }
        return Ok(out);
    }
    if let Some(e) = gh_err {
        let kind = if e == "nogithub" { "other" } else { pr_real::err_kind(&e) };
        out.source = "none".into();
        out.state = "UNKNOWN".into();
        out.err_kind = kind.into();
        out.reason = if e == "nogithub" { "este projeto não tem remote no GitHub".into() } else { pr_real::err_reason(kind, &slug) };
        if !why.is_empty() { out.reason = format!("{} · {}", out.reason, why); }
    }
    Ok(out)
}

/// "Já integrei / colar link do PR": grava o link (validado) na tarefa — o front confere logo em seguida (pr_sync_task).
#[tauri::command(async)]
pub(crate) fn pr_link_task(state: State<AppState>, task_id: String, url: String) -> Result<String, String> {
    let (slug, n) = parse_pr_link(&url).ok_or("isso não parece um link de PR do GitHub (ex.: https://github.com/dono/repo/pull/12)")?;
    let clean = format!("https://github.com/{slug}/pull/{n}");
    task_set_pr(&state, &task_id, &clean, n);
    Ok(clean)
}

/// "Reabrir" o PR fechado sem integrar (a branch ficou). PR já aberto = ok.
#[tauri::command(async)]
pub(crate) fn reopen_pr(state: State<AppState>, task_id: String) -> Result<String, String> {
    let (repo, branch) = pr_head(&state, &task_id)?;
    let spec_url: String = {
        let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&path)?;
        conn.query_row("SELECT COALESCE(spec_json,'{}') FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0))
            .ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).and_then(|v| v["prUrl"].as_str().map(String::from)).unwrap_or_default()
    };
    let target = if spec_url.is_empty() { branch } else { spec_url };
    let mut c = gh_contas::gh_in(&repo);
    c.args(["pr", "reopen", &target]).args(gh_repo_args(&repo)).current_dir(&repo);
    let o = output_timeout(c, 60)?;
    if o.status.success() { return Ok("PR reaberto".into()); }
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    if err.to_lowercase().contains("already open") { return Ok("o PR já estava aberto".into()); }
    if let Some(r) = gh_no_repo_access(&err) { return Err(format!("GH_NO_ACCESS: nenhuma conta logada no gh enxerga {r}")); }
    Err(err)
}

#[cfg(test)]
mod pr_head_tests {
    use super::pr_head_cands;
    use std::process::Command;
    fn g(d: &std::path::Path, a: &[&str]) { assert!(Command::new("git").arg("-C").arg(d).args(a).status().unwrap().success(), "git {a:?}"); }
    #[test]
    fn upstream_main_nao_vira_head_do_pr() {
        let d = std::env::temp_dir().join(format!("sf-prhead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (o, r) = (d.join("origem"), d.join("loja"));
        std::fs::create_dir_all(&o).unwrap();
        g(&o, &["init", "-q", "-b", "main"]);
        g(&o, &["-c", "user.email=a@b.c", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "base"]);
        assert!(Command::new("git").args(["clone", "-q"]).arg(&o).arg(&r).status().unwrap().success());
        // o caso real: a branch da tarefa nasce de origin/main → upstream = origin/main
        g(&r, &["branch", "-q", "--track", "feat/LW-1-cupom", "origin/main"]);
        assert_eq!(pr_head_cands(&r, "feat/LW-1-cupom"), vec!["feat/LW-1-cupom".to_string()]);
        // renomeada depois do push: o nome remoto antigo continua valendo
        g(&r, &["push", "-q", "origin", "main:agent/cupom"]);
        g(&r, &["fetch", "-q"]);
        g(&r, &["branch", "-q", "--set-upstream-to", "origin/agent/cupom", "feat/LW-1-cupom"]);
        assert_eq!(pr_head_cands(&r, "feat/LW-1-cupom"), vec!["feat/LW-1-cupom".to_string(), "agent/cupom".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod pr_link_tests {
    use super::parse_pr_link;
    #[test]
    fn link_de_pr() {
        assert_eq!(parse_pr_link("https://github.com/loja/web/pull/12"), Some(("loja/web".into(), 12)));
        assert_eq!(parse_pr_link(" https://github.com/loja/web-app/pull/7/files "), Some(("loja/web-app".into(), 7)));
        assert_eq!(parse_pr_link("https://github.com/loja/web/pull/12#issuecomment-1"), Some(("loja/web".into(), 12)));
        assert_eq!(parse_pr_link("https://github.com/loja/web/issues/12"), None);
        assert_eq!(parse_pr_link("https://evil.example/loja/web/pull/12"), None);
        assert_eq!(parse_pr_link("https://github.com/lo ja/web/pull/1"), None);
        assert_eq!(parse_pr_link("https://github.com/loja/web/pull/0"), None);
    }
}

/// Ids das execuções do Actions (detailsUrl …/actions/runs/<id>/…) das checagens que FALHARAM — sem repetir.
pub(crate) fn pr_failing_runs(rollup: &serde_json::Value) -> Vec<String> {
    let failing = pr_failing_checks(rollup);
    let mut out: Vec<String> = vec![];
    if let Some(arr) = rollup.as_array() {
        for c in arr {
            let name = c["name"].as_str().or_else(|| c["context"].as_str()).unwrap_or("").trim();
            if name.is_empty() || !failing.iter().any(|f| f == name) { continue; }
            let url = c["detailsUrl"].as_str().or_else(|| c["targetUrl"].as_str()).unwrap_or("");
            if let Some(id) = url.split("/actions/runs/").nth(1).map(|r| r.chars().take_while(|ch| ch.is_ascii_digit()).collect::<String>()) {
                if !id.is_empty() && !out.contains(&id) { out.push(id); }
            }
        }
    }
    out
}

/// As últimas `n` linhas de um texto (o log de CI que volta pro agente).
pub(crate) fn tail_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.trim_end().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// "[[dd-]hh:]mm:ss" do `ps -o etime=` → segundos.
pub(crate) fn parse_etime(e: &str) -> Option<i64> {
    let e = e.trim();
    let (days, rest) = match e.split_once('-') { Some((d, r)) => (d.parse::<i64>().ok()?, r), None => (0, e) };
    let parts: Vec<i64> = rest.split(':').map(|p| p.parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
    let (h, m, s) = match parts.as_slice() { [m, s] => (0, *m, *s), [h, m, s] => (*h, *m, *s), _ => return None };
    Some(days * 86400 + h * 3600 + m * 60 + s)
}
/// O processo `pid` ainda é o que começou em `start_ms`? (pid reaproveitado pelo sistema não conta; tolerância 5 s)
pub(crate) fn same_process(pid: i32, start_ms: i64) -> bool {
    if start_ms <= 0 || cfg!(windows) { return false; }
    let Ok(o) = Command::new("ps").args(["-o", "etime=", "-p", &pid.to_string()]).output() else { return false };
    match parse_etime(&String::from_utf8_lossy(&o.stdout)) { Some(secs) => ((now_ms() - secs * 1000) - start_ms).abs() < 5_000, None => false }
}
/// Pid da verificação de SEGUNDO PLANO desta worktree (`.cardume/verify.lock` com bg:true), se o dono confere (pid +
/// horário de início). Lock morto ou pid reaproveitado → None (ninguém leva sinal).
pub(crate) fn verify_bg_pid(wt: &Path) -> Option<i32> {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(wt.join(".cardume").join("verify.lock")).ok()?).ok()?;
    if j["bg"].as_bool() != Some(true) { return None; }
    let pid = j["pid"].as_i64().filter(|p| *p > 0)? as i32;
    if !same_process(pid, j["start"].as_i64().unwrap_or(0)) { return None; }
    Some(pid)
}
/// Motivo do "entregar sem esperar os testes" (aparado; curto demais não vale).
pub(crate) fn tests_skip_reason(reason: &str) -> Result<String, String> {
    let r: String = reason.trim().chars().take(500).collect();
    if r.chars().filter(|c| c.is_alphanumeric()).count() < 3 { return Err("escreva o motivo de entregar sem esperar os testes".into()); }
    Ok(r)
}
/// Grava o "sem esperar" em TRANSAÇÃO (lê → funde → grava, como o patchSpec do motor: o motor grava no mesmo spec).
pub(crate) fn tests_skip_write(conn: &Connection, task_id: &str, reason: &str, head: &str) -> Result<(), String> {
    conn.execute_batch("BEGIN IMMEDIATE").map_err(|e| e.to_string())?;
    let res = (|| -> Result<(), String> {
        let spec_json: String = conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |row| row.get(0)).map_err(|e| e.to_string())?;
        let mut spec: serde_json::Value = serde_json::from_str(&spec_json).unwrap_or(serde_json::json!({}));
        spec["testsSkip"] = serde_json::json!({ "reason": reason, "at": now_ms(), "sha": head });
        if spec["verification"].is_object() { spec["verification"]["running"] = serde_json::Value::Null; }
        conn.execute("UPDATE task SET spec_json=?1 WHERE id=?2", params![spec.to_string(), task_id]).map_err(|e| e.to_string())?;
        conn.execute("INSERT INTO event (task_id, agent, ts, type, text, ok) VALUES (?1, 'Sistema', ?2, 'note', ?3, 0)", params![task_id, now_ms(), format!("entregue sem esperar os testes: {reason}")]).map_err(|e| e.to_string())?;
        Ok(())
    })();
    match res {
        Ok(()) => conn.execute_batch("COMMIT").map_err(|e| e.to_string()),
        Err(e) => { let _ = conn.execute_batch("ROLLBACK"); Err(e) }
    }
}
/// "Entregar sem esperar os testes" (onda 1.1): grava o motivo na spec (testsSkip, com o HEAD da hora — vale pra esta
/// versão), registra o evento e cancela a verificação de segundo plano. O portão do motor não roda nem espera a suíte.
#[tauri::command(async)]
pub(crate) fn tests_skip(state: State<AppState>, task_id: String, reason: String) -> Result<(), String> {
    let r = tests_skip_reason(&reason)?;
    let wt = task_worktree(&state, &task_id)?;
    let head = wt_fingerprint(&wt).map(|f| f.head).unwrap_or_default();
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open(&db).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(5000));
    tests_skip_write(&conn, &task_id, &r, &head)?;
    // a verificação em segundo plano para (o exit dela mata a suíte filha com a árvore)
    if let Some(pid) = verify_bg_pid(&wt) { signal_group(pid, procsig::TERM); }
    Ok(())
}

/// Últimas 60 linhas do log das etapas que falharam numa execução do GitHub Actions (`gh run view <id> --log-failed`),
/// com a conta do gh deste repo (gh_contas). O vigia do CI (83-verificacao.js) devolve isso pro agente.
#[tauri::command(async)]
pub(crate) fn pr_ci_log(state: State<AppState>, run_id: String) -> Result<String, String> {
    let id = run_id.trim();
    if id.is_empty() || id.len() > 20 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("id de execução inválido".to_string());
    }
    let repo = repo_of(&state)?;
    let mut c = gh_contas::gh_in(&repo);
    c.args(["run", "view", id, "--log-failed"]).args(gh_repo_args(&repo)).current_dir(&repo);
    let o = output_timeout(c, 30).map_err(|e| format!("sem resposta do GitHub (gh): {e}"))?;
    if !o.status.success() {
        return Err(format!("gh run view falhou: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(tail_lines(&String::from_utf8_lossy(&o.stdout), 60))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepoCheck {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) detail: String,
}

// ---------- integrar e fechar: merge do PR, fechar, pedir retrabalho, resolver conflito ----------
/// O merge do PR aconteceu? Sucesso do `gh pr merge`, OU falha com o PR já MERGED no GitHub
/// (a falha foi só na limpeza da branch local).
pub(crate) fn pr_merge_landed(gh_ok: bool, state_after: Option<&str>) -> bool {
    gh_ok || state_after.map(|s| s.trim().eq_ignore_ascii_case("MERGED")).unwrap_or(false)
}

/// Mergeia o PR (gh) e marca a tarefa como merged localmente.
#[tauri::command(async)]
pub(crate) fn merge_pr(state: State<AppState>, task_id: String, method: String) -> Result<String, String> {
    let (repo, branch) = pr_head(&state, &task_id)?;
    let m = match method.as_str() { "squash" => "--squash", "rebase" => "--rebase", _ => "--merge" };
    let mut c = gh_contas::gh_in(&repo);
    c.args(["pr", "merge", &branch, m, "--delete-branch"]).args(gh_repo_args(&repo)).current_dir(&repo);
    // teto: sem ele uma rede pendurada deixava o botão "mergeando…" pra sempre
    let res = output_timeout(c, 120);
    let gh_ok = matches!(&res, Ok(o) if o.status.success());
    let mut cleanup_branch = false;
    if !gh_ok {
        // o `--delete-branch` tenta apagar a branch LOCAL — presa na worktree da tarefa, o gh falha DEPOIS
        // de mergear no GitHub; e um teto estourado pode ter chegado ao GitHub também. Confere o estado real.
        let mut v = gh_contas::gh_in(&repo);
        v.args(["pr", "view", &branch, "--json", "state", "--jq", ".state"]).args(gh_repo_args(&repo)).current_dir(&repo);
        let state_after = output_timeout(v, 20).ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string());
        if !pr_merge_landed(false, state_after.as_deref()) {
            return Err(match res { Ok(o) => String::from_utf8_lossy(&o.stderr).to_string(), Err(e) => e });
        }
        cleanup_branch = true; // o gh não terminou a limpeza: fazemos depois de tirar a worktree
    }
    // integrada: o MESMO caminho do "marcar como integrada" e da conferência (status, data, claims, worktree)
    task_mark_merged(&state, &task_id, false);
    if cleanup_branch {
        // best-effort: branch local (liberada agora que a worktree saiu) e a remota, se ainda existir
        let _ = Command::new("git").arg("-C").arg(&repo).args(["worktree", "prune"]).output();
        let _ = Command::new("git").arg("-C").arg(&repo).args(["branch", "-D", &branch]).output();
        let mut ls = Command::new("git");
        ls.arg("-C").arg(&repo).args(["ls-remote", "--heads", "origin", &branch]).env("GIT_TERMINAL_PROMPT", "0");
        if output_timeout(ls, 20).map(|o| !o.stdout.is_empty()).unwrap_or(false) {
            let mut del = Command::new("git");
            del.arg("-C").arg(&repo).args(["push", "origin", "--delete", &branch]).env("GIT_TERMINAL_PROMPT", "0");
            let _ = output_timeout(del, 30);
        }
    }
    Ok("PR mergeado".to_string())
}

/// O `gh pr close` falhou só porque o PR já estava fechado/integrado? (encerrar duas vezes não é erro)
pub(crate) fn pr_close_already(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("already closed") || s.contains("already merged") || s.contains("can't be closed because it was already merged")
}

/// "Encerrar sem entregar" (80-aprovar): fecha o PR da tarefa no GitHub com o motivo como comentário.
/// A branch FICA (sem --delete-branch): dá pra retomar depois. PR já fechado = ok.
#[tauri::command(async)]
pub(crate) fn close_pr(state: State<AppState>, task_id: String, comment: Option<String>) -> Result<String, String> {
    let (repo, branch) = pr_head(&state, &task_id)?;
    let mut c = gh_contas::gh_in(&repo);
    c.args(["pr", "close", &branch]);
    if let Some(m) = comment.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        c.args(["--comment", m]);
    }
    c.args(gh_repo_args(&repo)).current_dir(&repo);
    let o = output_timeout(c, 60)?;
    if o.status.success() {
        return Ok("PR fechado".to_string());
    }
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    if pr_close_already(&err) {
        return Ok("o PR já estava fechado".to_string());
    }
    Err(err)
}

/// "Pediu mudanças" que ainda vale: o review mais recente do autor (não substituído), não ignorado na UI,
/// e só enquanto a decisão do PR continua CHANGES_REQUESTED (aprovado depois → nada a reenviar).
pub(crate) fn pr_open_review_asks<'a>(info: &'a PrInfo, ign: &std::collections::HashSet<String>) -> Vec<&'a PrReview> {
    if info.decision != "CHANGES_REQUESTED" {
        return vec![];
    }
    info.reviews
        .iter()
        .enumerate()
        .filter(|(i, r)| r.state == "CHANGES_REQUESTED" && !r.superseded && !ign.contains(&if r.id.is_empty() { format!("idx:{i}") } else { r.id.clone() }))
        .map(|(_, r)| r)
        .collect()
}

/// Coleta os comentários do PR e manda o agente endereçá-los (rework via --resume).
#[tauri::command(async)]
pub(crate) fn rework_from_pr(state: State<AppState>, task_id: String, ignored: Option<Vec<String>>) -> Result<(), String> {
    let info = pr_status(state.clone(), task_id.clone())?;
    // o que a UI ignorou (localStorage prIgn:*) NÃO vai pro agente — mesma conta do botão "corrigir N em aberto"
    let ign: std::collections::HashSet<String> = ignored.unwrap_or_default().into_iter().collect();
    let asks = pr_open_review_asks(&info, &ign);
    if !info.exists || (info.comments.is_empty() && asks.is_empty()) {
        return Err("nenhum comentário de review pra endereçar".to_string());
    }
    let repo = repo_of(&state)?;
    let slug = repo_slug(&repo).unwrap_or_default();
    // só o que ainda NÃO foi endereçado: nem resposta de thread, nem respondido, resolvido, desatualizado ou ignorado
    let open: Vec<&PrComment> = info.comments.iter().filter(|c| !c.answered && !c.resolved && !c.outdated && c.in_reply_to.is_none() && !ign.contains(&pr_cmt_key(c))).collect();
    if open.is_empty() && asks.is_empty() {
        return Err("todos os comentários já têm resposta — nada a endereçar".to_string());
    }
    let mut text = format!("Endereça os comentários de review do PR #{} (aplique as correções pedidas):\n", info.number);
    for c in &open {
        let loc = match (&c.path, c.line) {
            (Some(p), Some(l)) => format!("{p}:{l}"),
            (Some(p), None) => p.clone(),
            _ => "(conversa)".to_string(),
        };
        let snippet: String = c.body.replace('\n', " ").chars().take(300).collect();
        // comentário inline (tem path) responde via …/replies; conversa do PR responde com gh pr comment
        match (c.id, c.path.is_some()) {
            (Some(id), true) => text.push_str(&format!("- [comment_id={id}] [{}] {loc}: {snippet}\n", c.author)),
            _ => text.push_str(&format!("- [conversa] [{}] {}: {snippet}\n", c.author, c.url)),
        }
    }
    for r in &asks {
        let snippet: String = r.body.replace('\n', " ").chars().take(500).collect();
        text.push_str(&format!("- [review · pediu mudanças] [{}]: {snippet}\n", r.author));
    }
    text.push_str(&format!(
        "\nDEPOIS de aplicar TODAS as correções, FECHE O CICLO (obrigatório):\n\
         1. Commit: git add -A && git commit -m \"fix: endereça comentários do PR #{num}\"\n\
         2. Push: git push (o PR atualiza sozinho)\n\
         3. RESPONDA cada comentário inline no GitHub, um a um, dizendo O QUE mudou (ou por que não mudou):\n\
            gh api repos/{slug}/pulls/{num}/comments/<comment_id>/replies -f body=\"✔ <o que foi feito>\"\n\
         4. Pros itens de (conversa), responda UM comentário por item, citando o link dele: gh pr comment {num} --body \"✔ <link do comentário> <o que foi feito>\"\n\
         Sem commit + push + respostas o rework NÃO está completo.\n",
        num = info.number,
        slug = slug,
    ));
    // enfileira como instrução e dispara o rework
    add_instruction(state, task_id.clone(), text)?;
    node_cmd()
        .args(["--disable-warning=ExperimentalWarning", &cli_path(&repo), "rework", &task_id, "--repo", &repo.display().to_string()])
        .current_dir(&repo)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("falha ao iniciar rework: {e}"))?;
    Ok(())
}

/// Marca uma thread de review como RESOLVIDA no GitHub (GraphQL resolveReviewThread).
#[tauri::command(async)]
pub(crate) fn pr_resolve_thread(state: State<AppState>, thread_id: String) -> Result<(), String> {
    let tid = thread_id.trim();
    if tid.is_empty() || tid.len() > 200 || !tid.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '=') {
        return Err("id de thread inválido".to_string());
    }
    let repo = repo_of(&state)?;
    let q = "mutation($id:ID!){resolveReviewThread(input:{threadId:$id}){thread{id isResolved}}}";
    let mut c = gh_contas::gh_in(&repo);
    c.args(["api", "graphql", "-f", &format!("query={q}"), "-f", &format!("id={tid}")]).current_dir(&repo);
    let o = output_timeout(c, 15).map_err(|e| format!("sem resposta do GitHub (gh): {e}"))?;
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(if err.is_empty() { "gh api graphql falhou".to_string() } else { err });
    }
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or(serde_json::Value::Null);
    if let Some(errs) = v["errors"].as_array() {
        if !errs.is_empty() {
            return Err(errs.iter().filter_map(|e| e["message"].as_str()).collect::<Vec<_>>().join("; "));
        }
    }
    if v["data"]["resolveReviewThread"]["thread"]["isResolved"].as_bool() != Some(true) {
        return Err("o GitHub não confirmou a resolução da thread".to_string());
    }
    Ok(())
}

/// E4 — resolução de conflito assistida por IA: dispara o agente pra mergear a
/// base e resolver os conflitos na worktree (turno longo → spawn sem bloquear a UI).
#[tauri::command(async)]
pub(crate) fn resolve_conflict(state: State<AppState>, task_id: String) -> Result<(), String> {
    let repo = repo_of(&state)?;
    node_cmd()
        .args(["--disable-warning=ExperimentalWarning", &cli_path(&repo), "resolve-conflict", &task_id, "--repo", &repo.display().to_string()])
        .current_dir(&repo)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("falha ao iniciar a resolução de conflito: {e}"))?;
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn merge_task(state: State<AppState>, task_id: String) -> Result<String, String> {
    let repo = repo_of(&state)?;
    term::kill_task(&task_id); // fim da tarefa: o terminal (e o que ele subiu) morre
    let out = node_cmd()
        .args([
            "--disable-warning=ExperimentalWarning",
            &cli_path(&repo),
            "merge",
            &task_id,
            "--repo",
            &repo.display().to_string(),
        ])
        .current_dir(&repo)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok("merge concluído".to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    }
}

/// Abre o seletor de pasta nativo do macOS e devolve o caminho escolhido.
/// async: roda fora da thread principal (senão o diálogo bloqueante congela a UI).
#[tauri::command]
pub(crate) async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog().file().pick_folder(move |p| {
        let _ = tx.send(p);
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .ok()
        .flatten()
        .and_then(|p| p.into_path().ok())
        .map(|pb| pb.display().to_string())
}

/// Abre um seletor de arquivos .md e devolve [{filename, content}] pra criar agentes.
/// Seletor nativo de múltiplos arquivos de referência (PDF, md, imagens…).
#[tauri::command]
pub(crate) async fn pick_ref_files(app: tauri::AppHandle) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        // 11/12: planilha e dados também (xls ficava cinza no seletor — não dava pra anexar); "Todos" pra qualquer outro
        .add_filter("Documentos, planilhas e imagens", &["pdf", "md", "markdown", "txt", "csv", "xls", "xlsx", "xlsm", "xlsb", "ods", "json", "xml", "log", "png", "jpg", "jpeg", "gif", "webp", "svg"])
        .add_filter("Todos os arquivos", &["*"])
        .pick_files(move |p| {
            let _ = tx.send(p);
        });
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .ok()
        .flatten();
    let mut out = Vec::new();
    if let Some(paths) = picked {
        for p in paths {
            if let Ok(pb) = p.into_path() {
                out.push(pb.display().to_string());
            }
        }
    }
    out
}

/// Corpo do PR escrito pela IA (Haiku) a partir do que REALMENTE aconteceu na
/// tarefa: spec + diário do agente + diff real. Best-effort — falhou/offline →
/// Err e o front usa o corpo padrão.
#[tauri::command(async)]
pub(crate) fn pr_body_ai(state: State<AppState>, task_id: String) -> Result<String, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("sem projeto aberto")?;
    let conn = open(&db)?;
    let spec_str: String = conn
        .query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let spec: serde_json::Value = serde_json::from_str(&spec_str).map_err(|e| e.to_string())?;
    let (wtp, base_branch) = task_wt_base(&state, &task_id)?;
    let join = |k: &str| spec[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    // diário: últimas falas RELEVANTES do agente (o que foi feito de verdade)
    let mut notes: Vec<String> = vec![];
    if let Ok(mut st) = conn.prepare(
        "SELECT substr(text,1,400) FROM event WHERE task_id=?1 AND type IN ('note','done') AND length(text)>40 AND text NOT LIKE '💬%' AND text NOT LIKE 'Você:%' AND text NOT LIKE '❓%' AND text NOT LIKE 'perguntou%' AND text NOT LIKE 'humano%' AND text NOT LIKE 'requisito adicionado%' ORDER BY id DESC LIMIT 12",
    ) {
        if let Ok(rows) = st.query_map(params![task_id], |r| r.get::<_, String>(0)) {
            notes = rows.flatten().collect();
            notes.reverse();
        }
    }
    // diff real (stat) contra a base da worktree
    let base = task_diff_base(&wtp, &base_branch);
    let stat = Command::new("git").arg("-C").arg(&wtp).args(["diff", "--stat", &base])
        .output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().rev().take(25).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    let prompt = format!(
        "Escreva o corpo de um Pull Request em MARKDOWN pt-BR, e SÓ o markdown (sem cercas, sem preâmbulo). Seções exatas:\n\
         ## O quê — 2 a 4 frases sobre o que esta entrega FAZ para o usuário/sistema (NÃO copie o pedido cru; escreva como release note).\n\
         ## O que foi feito — 3 a 7 bullets concretos do trabalho realizado (baseie no diário e no diff).\n\
         ## Como testar — 3 a 5 passos PRÁTICOS e específicos (comando de rodar a suíte UMA vez + passos manuais na UI/API com o caminho da tela). NUNCA liste arquivos de teste um a um.\n\n\
         Título: {}\nPedido original: {}\nEntregáveis:\n{}\nRequisitos:\n{}\n\nDiário do agente (mais antigo → mais novo):\n{}\n\nDiff (git --stat, fim):\n{}",
        spec["title"].as_str().unwrap_or(""),
        spec["objective"].as_str().unwrap_or("").chars().take(700).collect::<String>(),
        join("deliverables"),
        join("requirements"),
        notes.join("\n---\n").chars().take(4000).collect::<String>(),
        stat.chars().take(1500).collect::<String>(),
    );
    let body = ai_once::ai_once_as("commit-pr", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: None, secs: 75 })?;
    if body.len() < 80 || !body.contains("## ") {
        return Err("corpo gerado inválido".to_string());
    }
    Ok(format!("{body}\n\n_Aberto pelo Starfork._"))
}
