// PROJETOS — a lista de projetos do app (seletor multi-projeto): abrir, trocar, clonar, visão geral.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- lista de projetos (switcher multi-projeto) ----------
pub(crate) fn projects_file() -> PathBuf {
    let home = home_dir_s();
    PathBuf::from(home).join(".cardume").join("projects.json")
}
/// TODOS os caminhos salvos (de todas as contas) — boot e a lista branca do reveal_project.
pub(crate) fn read_project_list() -> Vec<String> {
    projetos_conta::read_from(&projects_file()).items.into_iter().map(|e| e.path).collect()
}
/// Caminhos que a conta ATUAL enxerga (dela + os sem dono) — o que a barra lateral, a Central,
/// as concluídas e os planos mostram. Projeto de outra conta fica oculto, nunca apagado.
pub(crate) fn visible_project_list() -> Vec<String> {
    let user = projetos_conta::current_user();
    projetos_conta::visible_paths(&projetos_conta::read_from(&projects_file()), user.as_deref())
}
/// Projeto aberto/criado: topo da lista e, com sessão, passa a ser da conta logada.
pub(crate) fn register_opened_project(path: &str) {
    let user = projetos_conta::current_user();
    projetos_conta::update(&projects_file(), |f| projetos_conta::register_opened(f, path, user.as_deref()));
}
pub(crate) fn active_repo_of(state: &State<AppState>) -> Option<String> {
    state
        .db
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .and_then(|p| p.parent().and_then(|d| d.parent()).map(|r| r.display().to_string()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Project {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) active: bool,
}

/// Projetos da conta atual (+ os sem dono). `user` (id da nuvem; vazio = sem sessão) atualiza a conta
/// da vez; sem o argumento vale a última que o front informou.
#[tauri::command(async)]
pub(crate) fn list_projects(state: State<AppState>, user: Option<String>) -> Vec<Project> {
    if let Some(u) = &user {
        projetos_conta::set_current_user(Some(u));
    }
    let active = active_repo_of(&state);
    let file = projects_file();
    // garante que o repo ativo (ex.: aberto via CARDUME_REPO no boot) esteja na lista — sem dono
    if let Some(a) = &active {
        projetos_conta::update(&file, |f| {
            if !f.items.iter().any(|e| &e.path == a) {
                f.items.insert(0, projetos_conta::ProjEntry { path: a.clone(), owner: None });
            }
        });
    }
    let list = visible_project_list();
    list.iter()
        .map(|p| Project {
            name: PathBuf::from(p)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| p.clone()),
            active: active.as_deref() == Some(p.as_str()),
            path: p.clone(),
        })
        .collect()
}

/// Conta da vez trocou (login/logout/boot): grava e, se o projeto ATIVO é de outra conta, troca pro
/// primeiro visível (ou fica sem projeto). E o inverso (bug 21/10): SEM projeto ativo e com projetos visíveis pra conta
/// da vez, reabre o primeiro — antes, sair/expirar a sessão fechava o projeto (os dela ficam ocultos sem sessão) e
/// entrar de novo NÃO reabria: a lateral voltava a mostrar os projetos, mas o backend ficava sem nenhum para sempre
/// ("repo não definido" em todo chat e no tick da coordenação). Devolve o resumo pra linha da barra lateral.
#[tauri::command(async)]
pub(crate) fn set_projects_user(state: State<AppState>, user: Option<String>) -> serde_json::Value {
    projetos_conta::set_current_user(user.as_deref());
    let f = projetos_conta::read_from(&projects_file());
    let u = projetos_conta::current_user();
    let vis = projetos_conta::visible_paths(&f, u.as_deref());
    let active = active_repo_of(&state);
    let (mut switched, mut restored) = (false, false);
    if let Some(next) = active_for_user(active.as_deref(), u.as_deref(), &f, &vis) {
        if let Some(db) = &next { ensure_app_schema(db); }
        let to = next.as_ref().and_then(|d| d.parent().and_then(|d| d.parent())).map(|r| r.display().to_string());
        let who = u.as_deref().map(|x| x.chars().take(8).collect::<String>()).unwrap_or_else(|| "sem sessão".into());
        match &active {
            Some(a) => { web_log(format!("[conta] projeto ativo {a} não é da conta da vez ({who}) → {}", to.as_deref().unwrap_or("NENHUM projeto aberto"))); switched = true; }
            None => { web_log(format!("[conta] sem projeto aberto; reabri {} (conta da vez: {who})", to.as_deref().unwrap_or("?"))); restored = true; }
        }
        *state.db.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }
    serde_json::json!({
        "switched": switched,
        "restored": restored,
        "active": active_repo_of(&state),
        "visible": vis.len(),
        "hidden": projetos_conta::hidden_count(&f, u.as_deref()),
        "pending": f.pending,
    })
}
/// O que fazer com o projeto ativo quando a conta da vez muda: `None` = nada muda; `Some(novo)` = troca (o novo pode ser
/// `None` = fica sem projeto). Primeiro visível = primeiro da lista com o workspace acessível (mesma regra do boot).
/// SEM sessão (`user` None: sessão expirou, saiu, Grátis) o projeto ABERTO fica aberto — só OUTRA conta entrando o fecha.
/// Antes, a sessão cair (agora sem tela de login obrigatória, #171) fechava o projeto em uso e o backend ficava sem nenhum.
pub(crate) fn active_for_user(active: Option<&str>, user: Option<&str>, f: &projetos_conta::ProjFile, vis: &[String]) -> Option<Option<PathBuf>> {
    let first = || vis.iter().find_map(|p| repo_acesso::workspace_db(Path::new(p)).ok());
    match active {
        Some(a) if user.is_some() && f.items.iter().any(|e| e.path == a) && !vis.iter().any(|v| v == a) => Some(first()),
        Some(_) => None,
        None => first().map(Some),
    }
}
#[cfg(all(test, unix))]
mod active_for_user_tests {
    use super::*;
    use projetos_conta::{ProjEntry, ProjFile};
    #[test]
    fn sessao_caiu_e_voltou_reabre_o_projeto_da_conta() {
        let d = std::env::temp_dir().join(format!("sf-afu-{}", std::process::id()));
        let (mine, other) = (d.join("loja"), d.join("outra"));
        for r in [&mine, &other] { std::fs::create_dir_all(r.join(".cardume")).unwrap(); std::fs::write(r.join(".cardume/state.sqlite"), b"").unwrap(); }
        let (m, o) = (mine.display().to_string(), other.display().to_string());
        let f = ProjFile { items: vec![ProjEntry { path: m.clone(), owner: Some("u-ana".into()) }, ProjEntry { path: o.clone(), owner: Some("u-beto".into()) }], ..Default::default() };
        let vis = |u: Option<&str>| projetos_conta::visible_paths(&f, u);
        // sessão expirou / user '' transitório: o projeto em uso NÃO fecha (antes: backend sem projeto = "repo não definido")
        assert_eq!(active_for_user(Some(&m), None, &f, &vis(None)), None);
        // versão antiga já tinha fechado (backend sem projeto) e ela entra de novo: reabre o dela (antes: None pra sempre)
        assert_eq!(active_for_user(None, Some("u-ana"), &f, &vis(Some("u-ana"))), Some(Some(mine.join(".cardume/state.sqlite"))));
        // projeto ativo visível: nada muda
        assert_eq!(active_for_user(Some(&m), Some("u-ana"), &f, &vis(Some("u-ana"))), None);
        // projeto do Beto ativo e a Ana entra: troca pro dela (o escopo por conta continua valendo)
        assert_eq!(active_for_user(Some(&o), Some("u-ana"), &f, &vis(Some("u-ana"))), Some(Some(mine.join(".cardume/state.sqlite"))));
        // sem nada visível e sem ativo: nada muda (e nunca abre projeto de outra conta)
        assert_eq!(active_for_user(None, Some("u-carla"), &f, &vis(Some("u-carla"))), None);
        assert_eq!(active_for_user(None, None, &f, &vis(None)), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Resumo da lista pra conta da vez (linha "mostrando os projetos de … · N ocultos").
#[tauri::command(async)]
pub(crate) fn projects_scope() -> serde_json::Value {
    let f = projetos_conta::read_from(&projects_file());
    let u = projetos_conta::current_user();
    serde_json::json!({
        "user": u,
        "visible": projetos_conta::visible_paths(&f, u.as_deref()).len(),
        "hidden": projetos_conta::hidden_count(&f, u.as_deref()),
        "pending": f.pending,
    })
}

/// Evidência local pra migração de donos (front): TODOS os projetos (até os ocultos), com o dono,
/// os ids das tarefas locais (pra cruzar com o mapa tarefa→cartão) e os e-mails de quem commitou.
#[tauri::command(async)]
pub(crate) fn projects_owner_audit() -> serde_json::Value {
    let f = projetos_conta::read_from(&projects_file());
    let items: Vec<serde_json::Value> = f
        .items
        .iter()
        .map(|e| {
            let db = PathBuf::from(&e.path).join(".cardume").join("state.sqlite");
            let mut ids: Vec<String> = vec![];
            if let Ok(conn) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
                if let Ok(mut st) = conn.prepare("SELECT id FROM task ORDER BY rowid DESC LIMIT 400") {
                    if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
                        ids = rows.flatten().collect();
                    }
                }
            }
            let mut emails: Vec<String> = vec![];
            let git = |args: &[&str]| -> String {
                Command::new("git").arg("-C").arg(&e.path).args(args).output().ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                    .unwrap_or_default()
            };
            for l in git(&["config", "user.email"]).lines().chain(git(&["log", "-60", "--format=%ae"]).lines()) {
                let l = l.trim().to_lowercase();
                if !l.is_empty() && !emails.contains(&l) { emails.push(l); }
            }
            serde_json::json!({ "path": e.path, "owner": e.owner, "taskIds": ids, "emails": emails })
        })
        .collect();
    serde_json::json!({ "pending": f.pending, "items": items })
}

#[derive(serde::Deserialize)]
pub(crate) struct ProjAssign {
    pub(crate) path: String,
    pub(crate) owner: Option<String>,
}
/// Grava os donos decididos pela migração (`done` encerra a migração do formato antigo).
#[tauri::command(async)]
pub(crate) fn assign_project_owners(assign: Vec<ProjAssign>, done: bool) -> serde_json::Value {
    let pairs: Vec<(String, Option<String>)> = assign.into_iter().map(|a| (a.path, a.owner)).collect();
    projetos_conta::update(&projects_file(), |f| projetos_conta::assign(f, &pairs, done));
    projects_scope()
}

/// Abre um projeto: valida git, inicializa o workspace do Starfork se preciso,
/// torna-o o projeto ativo e adiciona ao topo da lista.
#[tauri::command(async)]
pub(crate) fn open_project(state: State<AppState>, path: String) -> Result<String, String> {
    open_project_at(&state, &path)
}

/// Cache do "é git?" por pasta (30s): o snapshot perguntava a cada 1s = fork+exec de
/// `git rev-parse` por segundo. git_init_repo limpa; o TTL cobre `git init` feito fora do app.
pub(crate) fn git_cache() -> &'static Mutex<HashMap<String, (bool, std::time::Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
pub(crate) fn repo_is_git_cached(path: &str) -> bool {
    if let Some((v, at)) = git_cache().lock().unwrap_or_else(|e| e.into_inner()).get(path).copied() {
        if at.elapsed() < std::time::Duration::from_secs(30) {
            return v;
        }
    }
    let v = repo_is_git(path);
    git_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_string(), (v, std::time::Instant::now()));
    v
}

/// E4 (bug #5): o repositório tem remote? Projeto criado só local (gitGate / "Começar") não tem — e o push
/// falhava com "Could not read from remote", que a tela lia como "sem internet". Cache de 30s (o snapshot é 1/s);
/// publish_github limpa.
pub(crate) fn remote_cache() -> &'static Mutex<HashMap<String, (bool, std::time::Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
pub(crate) fn repo_has_remote(path: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("remote")
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}
pub(crate) fn repo_has_remote_cached(path: &str) -> bool {
    if let Some((v, at)) = remote_cache().lock().unwrap_or_else(|e| e.into_inner()).get(path).copied() {
        if at.elapsed() < std::time::Duration::from_secs(30) {
            return v;
        }
    }
    let v = repo_has_remote(path);
    remote_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_string(), (v, std::time::Instant::now()));
    v
}

/// E4: publica o projeto ATIVO (repositório só local) no GitHub — `gh repo create --source --push`,
/// o mesmo caminho do "novo projeto". O nome do repositório é o da pasta.
#[tauri::command(async)]
pub(crate) fn publish_github(state: State<AppState>, private: bool, owner: String, account: Option<String>) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let rs = repo.display().to_string();
    if !repo_is_git(&rs) {
        return Err("esta pasta ainda não é um repositório git".into());
    }
    remote_cache().lock().unwrap_or_else(|e| e.into_inner()).remove(&rs);
    if repo_has_remote(&rs) {
        return Ok("o projeto já está no GitHub".into());
    }
    let slug = project_slug(repo.file_name().and_then(|n| n.to_str()).unwrap_or("projeto"));
    let slug = if slug.is_empty() { "projeto".to_string() } else { slug };
    let full = if owner.trim().is_empty() { slug } else { format!("{}/{}", owner.trim(), slug) };
    let mut c = gh_create_cmd(&repo, &owner, account.as_deref());
    c.args(["repo", "create", &full, if private { "--private" } else { "--public" }, "--source", &rs, "--remote", "origin", "--push"]);
    c.current_dir(&repo);
    let out = output_timeout(c, 180)?;
    remote_cache().lock().unwrap_or_else(|e| e.into_inner()).remove(&rs);
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("gh repo create: {}", if err.is_empty() { "sem detalhe do gh".to_string() } else { err }));
    }
    let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if url.is_empty() { format!("publicado como {full}") } else { url })
}

/// gh do `gh repo create` agindo como a conta dona de `owner` (ou a pedida) — sem trocar a ativa —
/// e o repositório local já fica com a credencial dessa conta: o push do create e todos os
/// seguintes (app, motor, terminal) usam ela, qualquer que seja a ativa do gh.
pub(crate) fn gh_create_cmd(repo: &std::path::Path, owner: &str, account: Option<&str>) -> Command {
    let gh = gh_bin();
    match gh_contas::account_for(&gh, owner, account) {
        Some(acc) => {
            let _ = gh_contas::set_repo_account(repo, &gh, &acc);
            gh_contas::gh_as(&gh, &acc)
        }
        None => Command::new(gh),
    }
}

/// A pasta é um repositório git? (pasta simples abre, mas sem branch/PR/worktree)
pub(crate) fn repo_is_git(path: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Cria o repositório git numa pasta aberta sem git: `git init -b main`, garante
/// `.cardume/` no .gitignore e faz o 1º commit (com identidade de fallback se o
/// git local não tiver user.name/email). Depois disso tudo funciona como sempre.
#[tauri::command(async)]
pub(crate) fn git_init_repo(state: State<AppState>) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let rs = repo.display().to_string();
    git_cache().lock().unwrap_or_else(|e| e.into_inner()).remove(&rs);
    if repo_is_git(&rs) { return Ok("já é um repositório git".into()); }
    let out = Command::new("git").args(["init", "-q", "-b", "main"]).arg(&repo).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        // git antigo sem -b: init simples + renomeia
        let o2 = Command::new("git").args(["init", "-q"]).arg(&repo).output().map_err(|e| e.to_string())?;
        if !o2.status.success() { return Err(format!("git init falhou: {}", String::from_utf8_lossy(&o2.stderr))); }
        let _ = Command::new("git").arg("-C").arg(&repo).args(["symbolic-ref", "HEAD", "refs/heads/main"]).output();
    }
    // .gitignore com .cardume/ (workspace do app nunca entra no repo)
    let gi = repo.join(".gitignore");
    let cur = std::fs::read_to_string(&gi).unwrap_or_default();
    if !cur.lines().any(|l| l.trim() == ".cardume/" || l.trim() == ".cardume") {
        let prefix = if cur.is_empty() || cur.ends_with('\n') { cur.clone() } else { format!("{cur}\n") };
        std::fs::write(&gi, format!("{prefix}.cardume/\n")).map_err(|e| e.to_string())?;
    }
    let _ = Command::new("git").arg("-C").arg(&repo).args(["add", "-A"]).output();
    // pasta que já existia pode ter .env: o 1º commit não leva arquivo de segredo (fica no disco, fora do git)
    unstage_secret_files(Path::new(&repo))?;
    // identidade: usa a do git; sem ela, fallback só neste commit (não grava config)
    let has_ident = Command::new("git").arg("-C").arg(&repo).args(["config", "user.email"]).output().map(|o| o.status.success() && !o.stdout.is_empty()).unwrap_or(false);
    let mut c = Command::new("git");
    c.arg("-C").arg(&repo);
    if !has_ident { c.args(["-c", "user.name=Starfork", "-c", "user.email=starfork@local"]); }
    let out = c.args(["commit", "-q", "-m", "chore: início do repositório (Starfork)"]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        if !err.contains("nothing to commit") { return Err(format!("commit inicial falhou: {err}")); }
    }
    Ok("repositório criado na branch main".into())
}

pub(crate) fn open_project_at(state: &AppState, path: &str) -> Result<String, String> {
    let repo = PathBuf::from(path);
    // autor dos commits = a conta do push deste repo (o ~/.gitconfig pode ser de outra conta) — em segundo plano
    { let r = repo.clone(); std::thread::spawn(move || { let _ = gh_contas::ensure_repo_identity(&r, &gh_bin()); }); }
    let is_git = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    // pasta SEM git abre normalmente (só navegar/conversar); as ações que precisam de
    // branch ficam escondidas e o app oferece "criar repositório" (git_init_repo).
    let db = repo.join(".cardume").join("state.sqlite");
    if !db.exists() {
        let mut args: Vec<String> = vec![
            "--disable-warning=ExperimentalWarning".into(),
            cli_path(&repo),
            "init".into(),
            "--repo".into(),
            repo.display().to_string(),
        ];
        if !is_git { args.push("--no-git".into()); } // por último: o parser do CLI consome o próximo arg como valor
        let out = node_cmd()
            .args(&args)
            .current_dir(&repo)
            .output()
            .map_err(|e| format!("falha ao inicializar o workspace: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "cardume init falhou: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    if !db.exists() {
        return Err("workspace do Starfork não pôde ser criado".to_string());
    }
    ensure_app_schema(&db);
    *state.db.lock().unwrap_or_else(|e| e.into_inner()) = Some(db);
    register_opened_project(path); // com sessão: passa a ser da conta logada
    Ok(path.to_string())
}

/// Cria um projeto DO ZERO: pasta nova dentro de `parent`, `git init` na main,
/// README + .gitignore + 1º commit e, se pedido, o repositório no GitHub via
/// `gh repo create` com a conta dona do `owner` escolhido (qualquer conta logada; a ativa não muda).
#[tauri::command(async)]
pub(crate) fn create_project(
    state: State<AppState>,
    parent: String,
    name: String,
    github: bool,
    private: bool,
    owner: String,
    account: Option<String>,
) -> Result<String, String> {
    create_project_in(&state, parent, name, github, private, owner, account)
}

/// Pasta padrão dos projetos criados pelo "Começar" da tela vazia: ~/Documents/Starfork
pub(crate) fn starfork_projects_dir() -> PathBuf {
    PathBuf::from(home_dir_s()).join("Documents").join("Starfork")
}

/// Nome livre dentro de `parent`: `slug`, senão `slug-2`, `slug-3`…
pub(crate) fn unique_child(parent: &std::path::Path, slug: &str) -> String {
    if !parent.join(slug).exists() { return slug.to_string(); }
    let mut n = 2;
    loop {
        let c = format!("{slug}-{n}");
        if !parent.join(&c).exists() { return c; }
        n += 1;
    }
}

/// letra acentuada → letra base (sem crate de Unicode: cobre o português e o espanhol)
pub(crate) fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

pub(crate) fn project_slug(name: &str) -> String {
    let raw: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(fold_accent)
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
        .collect();
    // sem "--" repetido nem hífen nas pontas
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c == '-' && out.ends_with('-') { continue; }
        out.push(c);
    }
    out.trim_matches('-').to_string()
}

/// git instalado e funcionando? (no Mac sem as ferramentas de linha de comando, o /usr/bin/git existe mas falha)
pub(crate) fn git_available() -> bool {
    Command::new("git").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}
pub(crate) const GIT_MISSING_MSG: &str = "O git não está instalado neste computador (o Starfork usa o git por baixo pra guardar cada versão do seu trabalho).\n\nNo Mac: abra o app Terminal, cole  xcode-select --install  e aperte Enter; aceite a instalação. No Windows/Linux: instale pelo site git-scm.com.\n\nDepois clique em Começar de novo.";

/// Onde o "Começar" vai criar a pasta (sem criar nada): ~/Documents/Starfork/<nome livre>
#[tauri::command(async)]
pub(crate) fn quick_project_target(name: String) -> Result<String, String> {
    let slug = project_slug(&name);
    if slug.is_empty() { return Err("dê um nome ao projeto".into()); }
    let dir = starfork_projects_dir();
    Ok(dir.join(unique_child(&dir, &slug)).display().to_string())
}

/// Endereço de clone → (url pro git, nome da pasta). Aceita https://…, git@host:dono/repo(.git) e o atalho
/// "github.com/dono/repo" (vira https). Recusa o resto (nada de file://, ext:: ou caminho local).
pub(crate) fn clone_url_norm(raw: &str) -> Result<(String, String), String> {
    let s = raw.trim().trim_end_matches('/');
    if s.is_empty() { return Err("cole o endereço do repositório".into()); }
    let url = if s.starts_with("https://") || s.starts_with("http://") || s.starts_with("git@") {
        s.to_string()
    } else if s.contains('/') && !s.contains(' ') && !s.starts_with('/') && !s.starts_with('.') && !s.contains("::") {
        format!("https://{s}")
    } else {
        return Err("endereço inválido — use algo como github.com/time/repo".into());
    };
    let last = url.rsplit(|c| c == '/' || c == ':').next().unwrap_or("").trim_end_matches(".git");
    let slug = project_slug(last);
    if slug.is_empty() { return Err("não achei o nome do repositório no endereço".into()); }
    Ok((url, slug))
}

/// Projetos › Adicionar repo › "Clonar do GitHub": clona em ~/Documents/Starfork/<repo> (sufixo -2… se já existir)
/// e abre como projeto ativo. A autenticação é a do git deste computador (credential helper / gh).
#[tauri::command(async)]
pub(crate) fn clone_project(state: State<AppState>, url: String) -> Result<String, String> {
    if !git_available() { return Err(GIT_MISSING_MSG.into()); }
    let (url, slug) = clone_url_norm(&url)?;
    let dir = starfork_projects_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("não consegui criar a pasta {}: {e}", dir.display()))?;
    let dest = dir.join(unique_child(&dir, &slug));
    let mut c = Command::new("git");
    c.args(["clone", "--", &url]).arg(&dest).env("GIT_TERMINAL_PROMPT", "0");
    let out = output_timeout(c, 600)?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(format!("git clone falhou: {}", String::from_utf8_lossy(&out.stderr).chars().take(240).collect::<String>()));
    }
    open_project_at(&state, &dest.display().to_string())
}

#[cfg(test)]
mod clone_url_tests {
    use super::clone_url_norm;
    #[test]
    fn normaliza_enderecos() {
        assert_eq!(clone_url_norm("github.com/exemplo/loja-web").unwrap(), ("https://github.com/exemplo/loja-web".into(), "loja-web".into()));
        assert_eq!(clone_url_norm("https://github.com/exemplo/Loja.Web.git/").unwrap().1, "loja.web");
        assert_eq!(clone_url_norm("git@github.com:exemplo/api.git").unwrap(), ("git@github.com:exemplo/api.git".into(), "api".into()));
        assert!(clone_url_norm("").is_err());
        assert!(clone_url_norm("/tmp/x").is_err());
        assert!(clone_url_norm("ext::sh -c x").is_err());
        assert!(clone_url_norm("loja").is_err());
    }
}

/// "Começar sem portões": cria ~/Documents/Starfork/<nome> (com sufixo -2… se já existir),
/// git init + 1º commit, SEM GitHub e sem gh — e abre como projeto ativo.
#[tauri::command(async)]
pub(crate) fn quick_create_project(state: State<AppState>, name: String) -> Result<String, String> {
    if !git_available() { return Err(GIT_MISSING_MSG.into()); }
    let slug = project_slug(&name);
    if slug.is_empty() { return Err("dê um nome ao projeto".into()); }
    let dir = starfork_projects_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("não consegui criar a pasta {}: {e}", dir.display()))?;
    let free = unique_child(&dir, &slug);
    create_project_in(&state, dir.display().to_string(), free, false, true, String::new(), None)
}

pub(crate) fn create_project_in(
    state: &AppState,
    parent: String,
    name: String,
    github: bool,
    private: bool,
    owner: String,
    account: Option<String>,
) -> Result<String, String> {
    // BUG-22: acentos viram a letra base ("Painel Finanças" → painel-financas, não painel-finan-as)
    let slug = project_slug(&name);
    if slug.is_empty() {
        return Err("dê um nome ao projeto".into());
    }
    let parent_p = PathBuf::from(&parent);
    if !parent_p.is_dir() {
        return Err(format!("pasta não existe: {parent}"));
    }
    let repo = parent_p.join(&slug);
    let run = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .output()
            .map_err(|e| format!("git: {e}"))?;
        if !out.status.success() {
            return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    };
    // BUG-10: a pasta já existe? Se é um repositório git (ex.: tentativa anterior em que só o GitHub falhou),
    // REAPROVEITA em vez de travar em "já existe"; pasta com outras coisas e sem git continua recusada.
    let reuse = repo.exists() && repo_is_git(&repo.display().to_string());
    if repo.exists() && !reuse {
        let empty = std::fs::read_dir(&repo).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !empty {
            return Err(format!("já existe uma pasta {} em {} (e ela não é um projeto git). Escolha outro nome ou use \"abrir existente…\".", slug, parent));
        }
    }
    if !reuse {
        std::fs::create_dir_all(&repo).map_err(|e| format!("não consegui criar a pasta: {e}"))?;
        run(&["init", "-b", "main"])?;
        std::fs::write(repo.join("README.md"), format!("# {}\n\nProjeto criado pelo Starfork.\n", name.trim()))
            .map_err(|e| e.to_string())?;
        std::fs::write(repo.join(".gitignore"), ".DS_Store\nnode_modules/\n.env\n.cardume/\n").map_err(|e| e.to_string())?;
        run(&["add", "-A"])?;
        // BUG-22: autor do 1º commit = a identidade do git do usuário; o "Starfork <starfork@local>" só quando não há nenhuma
        let has_ident = run(&["config", "user.email"]).map(|o| !o.trim().is_empty()).unwrap_or(false);
        if has_ident {
            run(&["commit", "-q", "-m", "chore: projeto criado pelo Starfork"])?;
        } else {
            run(&["-c", "user.name=Starfork", "-c", "user.email=starfork@local", "commit", "-q", "-m", "chore: projeto criado pelo Starfork"])?;
        }
    }
    let has_origin = run(&["remote", "get-url", "origin"]).is_ok();
    if github && !has_origin {
        let full = if owner.trim().is_empty() { slug.clone() } else { format!("{}/{}", owner.trim(), slug) };
        let mut c = gh_create_cmd(&repo, &owner, account.as_deref());
        c.args(["repo", "create", &full, if private { "--private" } else { "--public" }, "--source", &repo.display().to_string(), "--remote", "origin", "--push"]);
        c.current_dir(&repo);
        let fail = match output_timeout(c, 120) {
            Ok(out) if out.status.success() => None,
            Ok(out) => Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => Some(e),
        };
        if let Some(err) = fail {
            // prefixo GH_FAIL::<pasta>:: → a tela oferece "abrir mesmo assim sem GitHub" (a pasta e o git já existem)
            return Err(format!(
                "GH_FAIL::{}::A pasta e o git foram criados em {}, mas o GitHub recusou criar o repositório.\n\nMotivo: {}\n\nConfira a conta do GitHub em Ajustes › GitHub e tente de novo (a pasta é reaproveitada), ou abra o projeto agora só no seu computador.",
                repo.display(),
                repo.display(),
                if err.is_empty() { "sem detalhe do gh".to_string() } else { err }
            ));
        }
    }
    open_project_at(state, &repo.display().to_string())
}

/// remote configurado no .git/config da pasta (sem rodar git; pasta sem git = false)
pub(crate) fn repo_has_remote_cfg(p: &str) -> bool {
    std::fs::read_to_string(PathBuf::from(p).join(".git").join("config")).map(|c| c.contains("[remote \"")).unwrap_or(false)
}

/// Visão de TODOS os projetos salvos (sidebar por projeto do redesign):
/// conta sessões ativas/review lendo o state.sqlite de cada repo. Best-effort.
#[tauri::command(async)]
pub(crate) fn projects_overview() -> Vec<ProjOverview> {
    visible_project_list()
        .iter()
        .map(|p| {
            let name = PathBuf::from(p)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| p.clone());
            let db = PathBuf::from(p).join(".cardume").join("state.sqlite");
            let mut active = 0i64;
            let mut review = 0i64;
            let mut tasks: Vec<ProjTaskLite> = vec![];
            if let Ok(conn) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI) {
                let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
                if let Ok(mut st) = conn.prepare(
                    "SELECT id,title,status FROM task WHERE (flag IS NULL OR flag!='closed') AND status IN ('running','thinking','queued','plan-review','needs-you','error','conflict','review','delivered') ORDER BY rowid DESC LIMIT 8",
                ) {
                    if let Ok(rows) = st.query_map([], |r| {
                        Ok(ProjTaskLite { id: r.get(0)?, title: r.get(1)?, status: r.get(2)? })
                    }) {
                        for t in rows.flatten() {
                            if t.status == "review" || t.status == "delivered" { review += 1 } else { active += 1 }
                            tasks.push(t);
                        }
                    }
                }
            }
            ProjOverview { path: p.clone(), name, active, review, tasks, has_remote: repo_has_remote_cfg(p) }
        })
        .collect()
}
