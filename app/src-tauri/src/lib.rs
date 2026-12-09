use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Sinais usados pra controlar a árvore de processos do agente (pausar/retomar/
/// matar). No Unix são os SIGxxx reais entregues ao GRUPO. No Windows não existe
/// grupo de processo POSIX nem pause/resume nativo pra árvore arbitrária — CONT/
/// STOP viram no-op e TERM/KILL derrubam a árvore inteira via `taskkill /T /F`.
mod docker_mem;
mod agent_edits;
mod agent_versions;
mod agent_stats;
mod amostra;
mod curador;
mod ambiente;
mod orfaos;
mod padroes;
mod prototipos;
mod quadros;
mod device;
mod ai_once;
mod bin_resolve;
mod autopilot;
mod epic_context;
mod epic_requests;
mod gh_contas;
mod pr_real;
mod guard_sign;
mod repo_acesso;
mod learn;
mod media_proto;
mod navegador;
mod navexterno;
mod memoria;
mod quem;
mod estilo;
mod mesa;
mod ideia;
mod fabrica;
mod plan_usage;
mod projetos_conta;
mod release;
pub mod relatorio;
mod pty;
mod term;
mod term_hist;
#[cfg(test)]
mod pty_e2e;
mod usage_ledger;
mod vigia;
mod task_code;
mod prototipo_ia;
mod quadro_ia;
#[cfg(target_os = "macos")]
mod notif_mac;
#[cfg(test)]
mod snapshot_perf;

mod procsig {
    #[cfg(unix)]
    pub const KILL: i32 = libc::SIGKILL;
    #[cfg(unix)]
    pub const TERM: i32 = libc::SIGTERM;
    #[cfg(unix)]
    pub const CONT: i32 = libc::SIGCONT;
    #[cfg(unix)]
    pub const STOP: i32 = libc::SIGSTOP;
    #[cfg(unix)]
    pub const INT: i32 = libc::SIGINT;
    #[cfg(windows)]
    pub const INT: i32 = 2;
    #[cfg(windows)]
    pub const KILL: i32 = 9;
    #[cfg(windows)]
    pub const TERM: i32 = 15;
    #[cfg(windows)]
    pub const CONT: i32 = 18;
    #[cfg(windows)]
    pub const STOP: i32 = 19;
}

/// Mata UM processo pelo pid (não o grupo — usado quando o processo não foi
/// spawnado como líder de grupo próprio).
#[cfg(unix)]
fn kill_pid(pid: i32, sig: i32) {
    unsafe { libc::kill(pid, sig); }
}
#[cfg(windows)]
fn kill_pid(pid: i32, _sig: i32) {
    let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// PID ainda vivo? (Unix: kill(pid, 0); Windows: procura o PID na tasklist.)
#[cfg(unix)]
fn pid_alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}
#[cfg(windows)]
fn pid_alive(pid: i32) -> bool {
    Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
        .unwrap_or(false)
}

/// Deixa o processo pronto pra virar líder de um grupo próprio, ANTES do spawn
/// (Unix: setsid via pre_exec; Windows: flag de criação equivalente).
#[cfg(unix)]
fn detach_new_group(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}
#[cfg(windows)]
fn detach_new_group(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

/// Repo explícito (quando a tela está PRESA a um projeto — ex.: plano do orquestrador
/// criado num repo enquanto o usuário troca o projeto ativo na barra lateral) ou o ativo.
fn repo_or(state: &State<AppState>, repo: Option<String>) -> Result<PathBuf, String> {
    if let Some(r) = repo {
        let r = r.trim().to_string();
        if !r.is_empty() {
            let p = PathBuf::from(&r);
            if p.is_dir() { return Ok(p); }
        }
    }
    repo_of(state)
}
fn repo_of(state: &State<AppState>) -> Result<PathBuf, String> {
    state
        .db
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .and_then(|p| p.parent().and_then(|d| d.parent()).map(|r| r.to_path_buf()))
        .ok_or_else(|| "repo não definido".to_string())
}

/// Caminho do motor bundlado (engine/cli.mjs), resolvido UMA vez no setup do
/// Tauri via `resource_dir()` — funciona no .app do macOS e no .deb/.AppImage do
/// Linux, onde o layout de recursos é diferente e não dá pra deduzir do exe.
static ENGINE_RESOURCE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// Motor: CARDUME_CLI (dev — TS ao vivo) → recurso bundlado (resource_dir) →
/// heurística pelo exe (.app do macOS) → src/cli.ts do repo aberto (último recurso).
fn cli_path(repo: &PathBuf) -> String {
    engine_cli_path().unwrap_or_else(|| repo.join("src").join("cli.ts").display().to_string())
}
/// O motor SEM depender do repo aberto: CARDUME_CLI → recurso bundlado → heurística pelo exe. None = só o do repo.
fn engine_cli_path() -> Option<String> {
    if let Ok(p) = std::env::var("CARDUME_CLI") {
        if !p.is_empty() && std::path::Path::new(&p).is_file() {
            return Some(p);
        }
    }
    if let Some(Some(p)) = ENGINE_RESOURCE.get() {
        if p.is_file() {
            return Some(p.display().to_string());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        // Contents/MacOS/Starfork → Contents/Resources/engine/cli.mjs
        if let Some(contents) = exe.parent().and_then(|p| p.parent()) {
            let bundled = contents.join("Resources").join("engine").join("cli.mjs");
            if bundled.is_file() {
                return Some(bundled.display().to_string());
            }
        }
    }
    None
}

/// Node: o MAIS NOVO de todos os instalados (CARDUME_NODE manda se existir). Antes era "o primeiro que
/// existe" com /usr/bin/node antes do nvm: no Linux o node do sistema (v18) ganhava do nvm (v22) e o
/// preflight travava o app (30/09, Carlos/Ubuntu). E o nvm era ordenado como texto ("v9" > "v22").
fn node_bin() -> String {
    if let Ok(n) = std::env::var("CARDUME_NODE") {
        if !n.is_empty() && std::path::Path::new(&n).is_file() {
            return n;
        }
    }
    node_pick().0
}
/// (node, precisa de --experimental-sqlite?). O motor usa `node:sqlite`: sem flag só existe a partir do
/// 22.13 / 23.4; no 22.5–22.12 e 23.0–23.3 só com a flag. "O mais novo" não basta — no Mac do Roberto o
/// mais novo era o 23.2 e o `cardume init` quebrava com ERR_UNKNOWN_BUILTIN_MODULE (30/09). Então TESTA
/// cada candidato (do mais novo pro mais velho): primeiro um que carrega sem flag; senão um que carrega
/// com a flag; senão o mais novo (o preflight mostra o problema). Cache de 30s.
fn node_pick() -> (String, bool) {
    static CACHE: std::sync::OnceLock<Mutex<Option<((String, bool), std::time::Instant)>>> = std::sync::OnceLock::new();
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((b, at)) = cell.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        if at.elapsed() < std::time::Duration::from_secs(30) { return b; }
    }
    let mut vers: Vec<((u32, u32, u32), String)> = node_candidates().into_iter().filter_map(|b| node_version(&b).map(|v| (v, b))).collect();
    vers.sort_by(|a, b| b.0.cmp(&a.0));
    let pick = vers.iter().find(|(_, b)| node_sqlite_ok(b, false)).map(|(_, b)| (b.clone(), false))
        .or_else(|| vers.iter().find(|(_, b)| node_sqlite_ok(b, true)).map(|(_, b)| (b.clone(), true)))
        .or_else(|| vers.first().map(|(_, b)| (b.clone(), false)))
        .unwrap_or_else(|| ("node".to_string(), false));
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some((pick.clone(), std::time::Instant::now()));
    pick
}
/// O node carrega `node:sqlite` (com ou sem a flag)?
fn node_sqlite_ok(bin: &str, flag: bool) -> bool {
    let mut c = Command::new(bin);
    if flag { c.arg("--experimental-sqlite"); }
    c.args(["--disable-warning=ExperimentalWarning", "-e", "require('node:sqlite')"]);
    output_timeout(c, 8).map(|o| o.status.success()).unwrap_or(false)
}
/// Command do node pronto pro motor: já leva --experimental-sqlite quando o node escolhido precisa.
fn node_cmd() -> Command {
    let forced = std::env::var("CARDUME_NODE").ok().filter(|n| !n.is_empty() && std::path::Path::new(n).is_file());
    let (bin, flag) = match forced {
        Some(n) => { let f = !node_sqlite_ok(&n, false) && node_sqlite_ok(&n, true); (n, f) }
        None => node_pick(),
    };
    let mut c = Command::new(bin);
    if flag { c.arg("--experimental-sqlite"); }
    // o motor (TS) usa o MESMO codex que o Ambiente mostra: o resolvedor é o mesmo dos dois lados, e o caminho já
    // resolvido aqui vai junto (só o cache — node_cmd roda muito e nunca pode esperar o shell de login)
    if std::env::var_os("CARDUME_CODEX").is_none() {
        if let Some(b) = bin_resolve::peek("codex") { c.env("CARDUME_CODEX", b); }
    }
    c
}
/// Como instalar o node certo EM CADA SISTEMA (antes: "brew install node" até no Linux)
fn node_fix_hint() -> String {
    if cfg!(target_os = "macos") { "brew install node".into() }
    else if cfg!(windows) { "winget install OpenJS.NodeJS.LTS".into() }
    else { "curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.40.3/install.sh | bash && nvm install 22".into() }
}
/// Todos os lugares onde um node costuma morar (app aberto pelo menu NÃO herda o PATH do shell,
/// então nvm/fnm/volta/asdf/mise precisam ser procurados à mão).
fn node_candidates() -> Vec<String> {
    let exe = if cfg!(windows) { "node.exe" } else { "node" };
    let mut v: Vec<PathBuf> = ["/opt/homebrew/bin/node", "/usr/local/bin/node", "/usr/bin/node", "/snap/bin/node"]
        .iter().map(PathBuf::from).collect();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
        // gerenciadores com UMA pasta por versão
        for (base, tail) in [
            (".nvm/versions/node", "bin"),
            (".local/share/fnm/node-versions", "installation/bin"),
            (".fnm/node-versions", "installation/bin"),
            (".asdf/installs/nodejs", "bin"),
            (".local/share/mise/installs/node", "bin"),
            (".volta/tools/image/node", "bin"),
        ] {
            if let Ok(rd) = std::fs::read_dir(home.join(base)) {
                for e in rd.flatten() { v.push(e.path().join(tail).join(exe)); }
            }
        }
        v.push(home.join(".volta/bin").join(exe));
        v.push(home.join(".local/bin").join(exe));
    }
    if let Ok(o) = Command::new(if cfg!(windows) { "where" } else { "which" }).arg("node").output() {
        if o.status.success() {
            for l in String::from_utf8_lossy(&o.stdout).lines() { v.push(PathBuf::from(l.trim())); }
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.into_iter().filter(|p| p.is_file()).map(|p| p.display().to_string()).filter(|p| seen.insert(p.clone())).collect()
}
/// Versão REAL do binário (roda `--version`) como tupla comparável (22,6,0).
fn node_version(bin: &str) -> Option<(u32, u32, u32)> {
    let mut c = Command::new(bin);
    c.arg("--version");
    let o = output_timeout(c, 5).ok().filter(|o| o.status.success())?;
    let t = String::from_utf8_lossy(&o.stdout);
    let mut it = t.trim().trim_start_matches('v').split('.').map(|x| x.parse::<u32>().unwrap_or(0));
    Some((it.next()?, it.next().unwrap_or(0), it.next().unwrap_or(0)))
}

/// Acha o `gh` sem depender do PATH (LaunchServices pode lançar com PATH mínimo).
/// E8 (bug #16): abre URL/arquivo/pasta no app padrão DO SISTEMA. Antes era `xdg-open` fora do Mac —
/// no Windows todo link externo, artefato e o login pelo Google falhavam.
/// macOS `open` · Windows `rundll32 url.dll,FileProtocolHandler` (aceita URL com `&`, que o `cmd /c start`
/// quebraria) · Linux `xdg-open`.
fn os_open(target: &std::ffi::OsStr) -> std::io::Result<std::process::Child> {
    if cfg!(target_os = "macos") {
        Command::new("open").arg(target).spawn()
    } else if cfg!(target_os = "windows") {
        Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(target).spawn()
    } else {
        Command::new("xdg-open").arg(target).spawn()
    }
}
/// Mostra o arquivo selecionado no gerenciador de arquivos (Finder `open -R` · Explorer `/select,`);
/// no Linux abre a pasta que o contém.
fn os_reveal(path: &std::path::Path) -> std::io::Result<std::process::Child> {
    if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn()
    } else if cfg!(target_os = "windows") {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        Command::new("explorer").arg(arg).spawn()
    } else {
        Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    }
}

fn gh_bin() -> String {
    if let Ok(g) = std::env::var("CARDUME_GH") {
        if !g.is_empty() {
            return g;
        }
    }
    for cand in ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"] {
        if std::path::Path::new(cand).exists() {
            return cand.to_string();
        }
    }
    "gh".to_string()
}

/// Command do claude SEM a API key do ambiente: aqui quem paga e SEMPRE a
/// assinatura (login claude.ai) - key setada cobraria por token e desliga connectors.
fn claude_cmd(bin: &str) -> Command {
    let mut c = Command::new(bin);
    c.env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
    c
}
/// Dá pra EXECUTAR este claude? Existir não basta (21/10, usuário real): o `claude` do npm novo aponta pra
/// `bin/claude.exe`, que só vira executável se o postinstall rodou — sem ele o arquivo existe mas dá EACCES e
/// todo chat quebrava, mesmo com outro claude bom em ~/.local/bin. Arquivo regular (segue o link), não vazio e
/// com bit de execução (no Windows basta ser arquivo não vazio).
fn claude_runnable(p: &std::path::Path) -> bool {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() && m.len() > 0 => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        _ => false,
    }
}
#[cfg(all(test, unix))]
mod claude_runnable_tests {
    use super::claude_runnable;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn so_serve_o_que_executa() {
        let d = std::env::temp_dir().join(format!("sf-claude-rs-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let ok = d.join("ok"); std::fs::write(&ok, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&ok, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sem_x = d.join("claude.exe"); std::fs::write(&sem_x, "x").unwrap();
        std::fs::set_permissions(&sem_x, std::fs::Permissions::from_mode(0o644)).unwrap();
        let link = d.join("claude"); let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&sem_x, &link).unwrap();
        assert!(claude_runnable(&ok));
        assert!(!claude_runnable(&sem_x));
        assert!(!claude_runnable(&link), "link do npm pra claude.exe sem +x não serve");
        assert!(!claude_runnable(&d.join("nao-existe")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
fn claude_bin() -> String {
    if let Ok(c) = std::env::var("CARDUME_CLAUDE") {
        if !c.is_empty() {
            return c;
        }
    }
    // Windows: instalador nativo põe o claude.exe em %USERPROFILE%\.local\bin (não há HOME);
    // senão "claude" — o Command do Rust acha o claude.exe pelo PATH.
    #[cfg(windows)]
    {
        if let Some(up) = std::env::var_os("USERPROFILE") {
            let up = std::path::PathBuf::from(up);
            for rel in [[".local", "bin"], [".claude", "local"]] {
                let cand = up.join(rel[0]).join(rel[1]).join("claude.exe");
                if claude_runnable(&cand) {
                    return cand.display().to_string();
                }
            }
        }
        return "claude".to_string();
    }
    // Ao lado do node configurado PRIMEIRO (instalação dev/nvm — é o claude
    // que o dono realmente usa e atualiza); depois os locais padrão pra apps
    // lançados pelo Finder com PATH mínimo (instalador nativo → homebrew).
    if let Ok(node) = std::env::var("CARDUME_NODE") {
        if let Some(dir) = std::path::Path::new(&node).parent() {
            let cand = dir.join("claude");
            if claude_runnable(&cand) {
                return cand.display().to_string();
            }
        }
    }
    // ao lado do node que o app RESOLVEU (nvm incluso): com nvm, `npm i -g`
    // instala o claude exatamente nessa pasta — era o furo que deixava o
    // Ambiente dizendo "não encontrado" com o claude instalado
    {
        let nb = node_bin();
        if nb != "node" {
            if let Some(dir) = std::path::Path::new(&nb).parent() {
                let cand = dir.join("claude");
                if claude_runnable(&cand) {
                    return cand.display().to_string();
                }
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        for rel in [".local/bin/claude", ".claude/local/claude"] {
            let cand = home.join(rel);
            if claude_runnable(&cand) {
                return cand.display().to_string();
            }
        }
        // qualquer versão do nvm (o claude pode estar numa versão mais antiga
        // de node do que a que o app escolheu) — mais novas primeiro
        let nvm = home.join(".nvm").join("versions").join("node");
        if let Ok(rd) = std::fs::read_dir(&nvm) {
            let mut vs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            vs.sort();
            for v in vs.iter().rev() {
                let cand = v.join("bin").join("claude");
                if claude_runnable(&cand) {
                    return cand.display().to_string();
                }
            }
        }
    }
    for p in ["/opt/homebrew/bin/claude", "/usr/local/bin/claude"] {
        if claude_runnable(std::path::Path::new(p)) {
            return p.to_string();
        }
    }
    "claude".to_string()
}

/// `--model <id>` pros chats no claude — só id seguro (mesma regra do set_task_model); vazio/inválido = padrão da assinatura.
fn push_model(args: &mut Vec<String>, model: &Option<String>) {
    if let Some(m) = model.as_deref().map(str::trim) {
        if !m.is_empty() && m.len() <= 80 && m.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/[]".contains(c)) {
            args.push("--model".to_string());
            args.push(m.to_string());
        }
    }
}

fn push_opt(args: &mut Vec<String>, flag: &str, val: &Option<String>) {
    if let Some(v) = val {
        if !v.is_empty() {
            args.push(flag.to_string());
            args.push(v.clone());
        }
    }
}

use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use tauri::State;

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Caminho do state.sqlite atual (um repo por vez, por enquanto).
#[derive(Default)]
struct AppState {
    db: Mutex<Option<PathBuf>>,
    /// PID (= líder do grupo de processos) de cada tarefa em execução, por id.
    /// Permite pausar/retomar/abortar a árvore inteira do agente (node + claude).
    procs: Arc<Mutex<HashMap<String, i32>>>,
}

impl AppState {
    fn from_env() -> Self {
        // Restaura o ÚLTIMO projeto ativo (topo da lista persistida); só cai no
        // CARDUME_REPO quando ainda não há projetos abertos. Assim reiniciar o
        // app não joga o usuário de volta pro projeto do env.
        let db = read_project_list()
            .iter()
            .find_map(|p| match repo_acesso::workspace_db(Path::new(p)) {
                Ok(db) => Some(db),
                Err(e) => {
                    // bug 21/10: projeto pulado no boot sem deixar rastro (pasta bloqueada pelo macOS virava "sem projeto")
                    web_log(format!("[repo] boot: pulei {p} — {e}"));
                    None
                }
            })
            .or_else(|| {
                std::env::var("CARDUME_REPO")
                    .ok()
                    .map(|r| PathBuf::from(r).join(".cardume").join("state.sqlite"))
            });
        if let Some(d) = &db {
            ensure_app_schema(d);
        }
        AppState { db: Mutex::new(db), procs: Arc::new(Mutex::new(HashMap::new())) }
    }
}

/// Slug ascii SEM limite (idempotente sob o slugify() do TS): minúsculas,
/// acentos PT→ascii, runs não-alfanuméricos viram '-', apara pontas.
fn slug_raw(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        let c = ch.to_ascii_lowercase();
        let mapped: Option<char> = match c {
            'a'..='z' | '0'..='9' => Some(c),
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => Some('a'),
            'ç' => Some('c'),
            'è' | 'é' | 'ê' | 'ë' => Some('e'),
            'ì' | 'í' | 'î' | 'ï' => Some('i'),
            'ñ' => Some('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => Some('o'),
            'ù' | 'ú' | 'û' | 'ü' => Some('u'),
            _ => None,
        };
        match mapped {
            Some(m) => {
                out.push(m);
                prev_dash = false;
            }
            None => {
                if !prev_dash && !out.is_empty() {
                    out.push('-');
                    prev_dash = true;
                }
            }
        }
    }
    out.trim_matches('-').to_string()
}

/// Slug limitado pra id/branch. Se o título não couber, quem chama deve
/// preferir REFAZER o nome via IA (ai_branch_name) — este corte em fronteira
/// de palavra é o fallback offline.
fn slug_id(input: &str) -> String {
    let full = slug_raw(input);
    let mut s = if full.len() > 48 {
        let mut cut = full[..48].to_string();
        if let Some(i) = cut.rfind('-') {
            if i > 0 {
                cut.truncate(i);
            }
        }
        cut
    } else {
        full
    };
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() { "tarefa".to_string() } else { s }
}

/// Nome de branch REFEITO pela IA quando o título não cabe no slug (48).
/// Haiku resume o título num kebab-case curto; timeout curto e best-effort —
/// falhou/offline → None e o chamador usa o corte em fronteira de palavra.
fn ai_branch_name(title: &str, project: Option<&Path>) -> Option<String> {
    let prompt = format!(
        "Resuma este título de tarefa num NOME DE BRANCH curto: kebab-case, só ascii minúsculo e hifens, 3 a 5 palavras, máximo 40 caracteres, capturando a essência. Responda SOMENTE o nome, sem aspas.\n\nTítulo: {title}"
    );
    let s = ai_once::ai_once_as("titulo-branch", project, ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: None, secs: 20 }).ok()?;
    let name = slug_id(s.trim().trim_matches('"'));
    // sanidade: nome curto real, não eco do título nem vazio
    if name.len() >= 8 && name.len() <= 48 && name != "tarefa" { Some(name) } else { None }
}

#[cfg(all(test, unix))]
mod stoppable_tests {
    use super::*;
    static TEST_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    #[test]
    fn output_stoppable_para_e_devolve_marcador() {
        let h = std::thread::spawn(|| {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 20"]);
            output_stoppable(c, 30, &TEST_PID, "TEST_STOPPED")
        });
        let t0 = std::time::Instant::now();
        while TEST_PID.load(std::sync::atomic::Ordering::SeqCst) == 0 && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!(stop_slot(&TEST_PID));
        let r = h.join().unwrap();
        assert_eq!(r.err().as_deref(), Some("TEST_STOPPED"));
        assert!(t0.elapsed().as_secs() < 10);
        assert!(!stop_slot(&TEST_PID)); // nada rodando → false
    }
    #[test]
    fn stoppable_por_chave_so_derruba_o_proprio_pedido() {
        let spawn = |k: &'static str| std::thread::spawn(move || { let mut c = Command::new("sh"); c.args(["-c", "sleep 20"]); output_stoppable_keyed(c, 30, k, "K_STOPPED") });
        let (a, b) = (spawn("t-a"), spawn("t-b"));
        let has = |k: &str| KEYED_PIDS.lock().unwrap().as_ref().map_or(false, |m| m.contains_key(k));
        let t0 = std::time::Instant::now();
        while !(has("t-a") && has("t-b")) && t0.elapsed().as_secs() < 20 { std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!(has("t-a") && has("t-b"), "os dois pedidos registrados em {:?}", t0.elapsed());
        assert!(stop_keyed("t-a"));
        assert_eq!(a.join().unwrap().err().as_deref(), Some("K_STOPPED"));
        if !has("t-b") { panic!("o outro pedido continua rodando — t-b saiu: {:?}", b.join().unwrap().map(|o| o.status)); }
        assert!(!stop_keyed("t-a"));
        assert!(stop_keyed("t-b"));
        assert_eq!(b.join().unwrap().err().as_deref(), Some("K_STOPPED"));
        assert!(!has("t-b"));
    }
    #[test]
    fn output_stoppable_ok_quando_termina() {
        static P2: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
        let mut c = Command::new("sh");
        c.args(["-c", "echo oi"]);
        let o = output_stoppable(c, 10, &P2, "X").unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "oi");
        assert_eq!(P2.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}

/// Pergunta do agente aparece na tela? Só a de tarefa com turno VIVO (quem espera a resposta é o processo do turno).
/// Banco antigo sem busy_pid: não dá pra saber → mostra. Desempate de posse (tiebreak) não espera processo → mostra.
fn pending_visible(kind: &str, has_busy: bool, task_busy: Option<bool>) -> bool {
    if kind != "question" || !has_busy { return true; }
    task_busy == Some(true)
}

#[cfg(test)]
mod advisor_front_tests {
    use super::*;
    #[test]
    fn front_recebe_o_conselheiro_e_as_consultas() {
        let b = task_front_spec(&serde_json::json!({"advisor":"opus","objective":"x"})).expect("tem conselheiro");
        assert_eq!(b["advisor"], "opus");
        assert!(task_front_spec(&serde_json::json!({"advisor":null})).is_none(), "desligado não vai");
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE event (id INTEGER PRIMARY KEY, task_id TEXT, text TEXT); INSERT INTO event (task_id,text) VALUES ('t1','Conselheiro consultado'),('t1','Conselheiro consultado'),('t1','outra coisa'),('t2','Conselheiro indisponível');").unwrap();
        let c = advisor_calls_by_task(&conn).unwrap();
        assert_eq!(c.get("t1"), Some(&2));
        assert_eq!(c.get("t2"), None);
        let s = with_advisor_calls(task_front_spec(&serde_json::json!({"advisor":"opus"})), c.get("t1").copied()).unwrap();
        assert_eq!(s["advisor"], "opus"); assert_eq!(s["advisorCalls"], 2);
        assert_eq!(with_advisor_calls(None, Some(3)).unwrap()["advisorCalls"], 3);
        assert!(with_advisor_calls(None, None).is_none());
    }
}

#[cfg(test)]
mod advisor_flag_tests {
    use super::advisor_flag;
    #[test]
    fn so_opus_ou_fable_viram_flag() {
        assert_eq!(advisor_flag(Some("opus")), Some("opus"));
        assert_eq!(advisor_flag(Some(" Fable ")), Some("fable"));
        assert_eq!(advisor_flag(Some("off")), None);
        assert_eq!(advisor_flag(Some("sonnet")), None, "o app só oferece Opus e Fable");
        assert_eq!(advisor_flag(None), None);
    }
}

#[cfg(test)]
mod pending_visible_tests {
    use super::pending_visible;
    #[test]
    fn pergunta_orfa_some() {
        assert!(pending_visible("question", true, Some(true)));
        assert!(!pending_visible("question", true, Some(false)), "turno acabou: ninguém espera a resposta");
        assert!(!pending_visible("question", true, None), "tarefa apagada");
        assert!(pending_visible("question", false, Some(false)), "banco antigo sem busy_pid");
        assert!(pending_visible("tiebreak", true, Some(false)));
    }
}

#[cfg(test)]
mod quick_project_tests {
    use super::{project_slug, unique_child};
    #[test]
    fn nome_livre_com_sufixo() {
        let tmp = std::env::temp_dir().join(format!("starfork-quick-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        assert_eq!(unique_child(&tmp, "app"), "app");
        std::fs::create_dir_all(tmp.join("app")).unwrap();
        assert_eq!(unique_child(&tmp, "app"), "app-2");
        std::fs::create_dir_all(tmp.join("app-2")).unwrap();
        assert_eq!(unique_child(&tmp, "app"), "app-3");
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(project_slug("  App de Aulas "), "app-de-aulas");
        assert_eq!(project_slug("Painel Finanças — Ação"), "painel-financas-acao");
    }
}

#[cfg(test)]
mod push_model_tests {
    use super::push_model;
    #[test]
    fn modelo_escolhido_vira_flag_so_quando_valido() {
        let mut a = vec![];
        push_model(&mut a, &Some(" claude-opus-5-5 ".into()));
        assert_eq!(a, vec!["--model".to_string(), "claude-opus-5-5".to_string()]);
        for bad in [None, Some(String::new()), Some("  ".into()), Some("opus; rm -rf /".into())] {
            let mut b: Vec<String> = vec![];
            push_model(&mut b, &bad);
            assert!(b.is_empty(), "{bad:?}");
        }
    }
}

#[cfg(test)]
mod slug_tests {
    use super::slug_id;
    #[test]
    fn corta_em_fronteira_de_palavra() {
        assert_eq!(slug_id("Campos bloqueados seguem aparecendo na conversa"), "campos-bloqueados-seguem-aparecendo-na-conversa");
        assert_eq!(slug_id("Erro na tela de admin de cadastro de usuários"), "erro-na-tela-de-admin-de-cadastro-de-usuarios");
        assert_eq!(slug_id("Refatoração do cockpit — do atual à visão por papel"), "refatoracao-do-cockpit-do-atual-a-visao-por");
        // palavra única maior que o limite: corta duro em 48
        assert_eq!(slug_id("supercalifragilisticexpialidocioussupercalifragilistic").len(), 48);
        // idempotente: slug do slug é ele mesmo
        let s = slug_id("Corrigir quebra de layout nos chips de filtros");
        assert_eq!(slug_id(&s), s);
    }
}

/// Roda um comando com TETO de tempo; mata o processo se estourar. Evita que a
/// UI trave quando a rede cai (gh/claude podem pendurar) ou que processos se
/// acumulem. Best-effort — em caso de timeout retorna Err e o processo é morto.
/// Lê a saída de `claude -p --output-format json`. O claude devolve erro de
/// duas formas: exit≠0 com mensagem no stderr, OU exit 1 com stderr VAZIO e o
/// erro dentro do JSON do stdout (`is_error:true`, texto em `result`) — é o
/// caso de login expirado (401 OAuth), rate limit, etc. Só ler o stderr
/// deixava o chat com um "⚠" sem texto nenhum.
fn claude_json(out: &std::process::Output) -> Result<serde_json::Value, String> {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let parsed: Option<serde_json::Value> = serde_json::from_str(stdout.trim()).ok();
    if let Some(v) = &parsed {
        if v["is_error"].as_bool().unwrap_or(false) {
            let msg = v["result"].as_str().unwrap_or("").trim().to_string();
            return Err(claude_friendly_error(&msg));
        }
    }
    if !out.status.success() {
        if !stderr.is_empty() {
            return Err(claude_friendly_error(&stderr));
        }
        let snippet: String = stdout.trim().chars().take(200).collect();
        return Err(format!(
            "claude saiu com código {} sem mensagem{}",
            out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into()),
            if snippet.is_empty() { String::new() } else { format!(": {snippet}") }
        ));
    }
    parsed.ok_or_else(|| {
        let snippet: String = stdout.trim().chars().take(200).collect();
        format!("resposta inesperada do claude (não é JSON): {snippet}")
    })
}

/// Traduz os erros mais comuns do claude headless pra uma ação concreta.
fn claude_friendly_error(msg: &str) -> String {
    let l = msg.to_lowercase();
    if l.contains("oauth") || l.contains("authenticate") || l.contains("401") || l.contains("not logged in") || l.contains("invalid api key") {
        return format!("Login do Claude Code expirou — abra um terminal, rode `claude` e digite /login (ou `claude auth login`), depois tente de novo aqui.\n\n({msg})");
    }
    if l.contains("rate limit") || l.contains("429") || l.contains("usage limit") || l.contains("overloaded") {
        return format!("O Claude está sem cota/limite no momento — espere um pouco e tente de novo.\n\n({msg})");
    }
    if l.contains("no conversation found") || (l.contains("session") && l.contains("not found")) {
        return format!("A sessão da conversa expirou no Claude — clique em '+ novo' pra recomeçar.\n\n({msg})");
    }
    msg.to_string()
}

#[cfg(test)]
mod budget_spec_tests {
    use super::*;
    #[test]
    fn snapshot_carries_budget_keys_only() {
        let sp = serde_json::json!({"kind":"build","budgetUsd":7.5,"budgetHit":{"cap":5,"mode":"paused"},"deliverables":[]});
        let b = task_front_spec(&sp).expect("tem teto");
        assert_eq!(b["budgetUsd"], 7.5);
        assert_eq!(b["budgetHit"]["mode"], "paused");
        assert!(b.get("kind").is_none());
        assert!(task_front_spec(&serde_json::json!({"kind":"build"})).is_none());
        assert!(task_front_spec(&serde_json::json!({"budgetHit":null})).is_none());
        // rastro das edições de agente vai RESUMIDO pro front (t.spec.agentEdits) + propostas
        let e = task_front_spec(&serde_json::json!({"agentEdits":[{"id":"e1","changes":[{"field":"objective","before":"a","after":"b"}]}],"agentProposals":[{"id":"p1","status":"open"}],"objective":"x"})).expect("tem rastro");
        assert_eq!(e["agentEdits"][0]["id"], "e1");
        assert_eq!(e["agentEdits"][0]["fields"][0], "objective");
        assert!(e["agentEdits"][0].get("changes").is_none());
        assert_eq!(e["agentProposals"][0]["id"], "p1");
        assert!(e.get("objective").is_none());
    }
    #[test]
    fn snapshot_leva_o_ciclo_da_tarefa() {
        let sp = serde_json::json!({"needsYou":{"kind":"teto","text":"x"},"budgetReleases":[{"usd":1,"reason":"falta o teste"}],"taskKind":"codigo","reviewRounds":[],"roleRuns":[{"role":"reviewer"}],"autonomy":{"planApproval":"review"},"objective":"y"});
        let b = task_front_spec(&sp).expect("tem ciclo");
        assert_eq!(b["needsYou"]["kind"], "teto");
        assert_eq!(b["budgetReleases"][0]["reason"], "falta o teste");
        assert_eq!(b["taskKind"], "codigo");
        assert_eq!(b["planApproval"], "review");
        assert!(b.get("objective").is_none());
        assert!(task_front_spec(&serde_json::json!({"loop":{"n":3}})).is_none(), "o aviso de loop NÃO mora no spec (tabela loop_state)");
    }
}

#[cfg(test)]
mod claude_json_tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    fn out(code: i32, stdout: &str, stderr: &str) -> std::process::Output {
        #[cfg(unix)]
        let status = std::process::ExitStatus::from_raw(code << 8);
        #[cfg(windows)]
        let status = std::process::ExitStatus::from_raw(code as u32);
        std::process::Output { status, stdout: stdout.as_bytes().to_vec(), stderr: stderr.as_bytes().to_vec() }
    }
    #[test]
    fn login_expirado_vira_mensagem_clara() {
        // saída REAL do `claude -p --output-format json` com o OAuth vencido: exit 1, stderr vazio
        let o = out(1, r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"result":"Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.","session_id":"x"}"#, "");
        let e = claude_json(&o).unwrap_err();
        assert!(e.starts_with("Login do Claude Code expirou"), "{e}");
        assert!(e.contains("401 OAuth"), "{e}");
    }
    #[test]
    fn stderr_continua_valendo() {
        let e = claude_json(&out(1, "", "boom")).unwrap_err();
        assert_eq!(e, "boom");
    }
    #[test]
    fn exit_sem_nada_nao_fica_vazio() {
        let e = claude_json(&out(1, "", "")).unwrap_err();
        assert!(e.contains("código 1"), "{e}");
    }
    #[test]
    fn sucesso_passa_o_json() {
        let v = claude_json(&out(0, r#"{"result":"oi","session_id":"s1"}"#, "")).unwrap();
        assert_eq!(v["result"], "oi");
    }
}

#[cfg(test)]
mod commit_info_tests {
    use super::*;
    fn git(d: &Path, a: &[&str]) { let o = Command::new("git").arg("-C").arg(d).args(a).output().unwrap(); assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr)); }
    /// Repo real com worktree: commits contados a partir do HEAD da worktree (mesmo que a branch gravada não exista),
    /// alteração não commitada detectada, .cardume/ ignorada.
    #[test]
    fn conta_a_frente_da_base_pela_worktree_e_ve_nao_commitado() {
        let d = std::env::temp_dir().join(format!("sf-commits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let repo = d.join("repo"); std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["-c", "user.email=a@b", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "base"]);
        let wt = d.join("wt");
        git(&repo, &["worktree", "add", "-q", "-b", "homol", wt.to_str().unwrap()]);
        for i in 0..2 {
            std::fs::write(wt.join(format!("f{i}.txt")), "x").unwrap();
            git(&wt, &["add", "."]);
            git(&wt, &["-c", "user.email=a@b", "-c", "user.name=a", "commit", "-q", "-m", &format!("c{i}")]);
        }
        // a branch gravada na tarefa NÃO existe (antes: 0 commits)
        let i = commit_info_in(&repo, "main", "feat/nome-antigo", Some(&wt));
        assert_eq!(i.commits.len(), 2);
        assert_eq!(i.commits[0]["subject"], "c1", "mais novo primeiro");
        assert!(!i.uncommitted);
        std::fs::create_dir_all(wt.join(".cardume/artifacts")).unwrap();
        std::fs::write(wt.join(".cardume/artifacts/p.png"), "x").unwrap();
        assert!(!commit_info_in(&repo, "main", "homol", Some(&wt)).uncommitted, ".cardume não conta");
        std::fs::write(wt.join("f0.txt"), "mudou").unwrap();
        assert!(commit_info_in(&repo, "main", "homol", Some(&wt)).uncommitted);
        // sem worktree: pela branch no repo; branch que não existe → vazio
        assert_eq!(commit_info_in(&repo, "main", "homol", None).commits.len(), 2);
        assert!(commit_info_in(&repo, "main", "sumiu", None).commits.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn diffstat_do_pr_grava_e_resposta_vazia_nao_zera() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE diffstat (task_id TEXT PRIMARY KEY, files INTEGER NOT NULL, additions INTEGER NOT NULL, deletions INTEGER NOT NULL, updated_at INTEGER NOT NULL); INSERT INTO diffstat VALUES ('t',924,132189,3107,1);").unwrap();
        let get = |c: &Connection| c.query_row("SELECT files,additions,deletions FROM diffstat WHERE task_id='t'", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).unwrap();
        diffstat_from_pr(&c, "t", &serde_json::json!({ "additions": 412, "deletions": 57, "changedFiles": 9 }));
        assert_eq!(get(&c), (9, 412, 57), "o número do PR substitui o inflado");
        diffstat_from_pr(&c, "t", &serde_json::json!({ "additions": 0, "deletions": 0, "changedFiles": 0 }));
        assert_eq!(get(&c), (9, 412, 57), "resposta sem arquivos não zera");
    }
    /// Ponto de bifurcação: o merge-base MAIS NOVO entre origin/main e main local. Main local defasada (caso real:
    /// 171 commits atrás) não pode arrastar o avanço da main pro número da tarefa.
    #[test]
    fn merge_base_fica_o_mais_novo() {
        let d = std::env::temp_dir().join(format!("sf-mb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let up = d.join("up"); std::fs::create_dir_all(&up).unwrap();
        let c = |dir: &Path, m: &str| git(dir, &["-c", "user.email=a@b", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", m]);
        git(&up, &["init", "-q", "-b", "main"]); c(&up, "base");
        let repo = d.join("repo");
        let o = Command::new("git").args(["clone", "-q", up.to_str().unwrap(), repo.to_str().unwrap()]).output().unwrap(); assert!(o.status.success());
        for i in 0..5 { c(&up, &format!("avanço {i}")); }
        git(&repo, &["fetch", "-q", "origin"]);
        let wt = d.join("wt");
        git(&repo, &["worktree", "add", "-q", "-b", "feat/x", wt.to_str().unwrap(), "origin/main"]);
        c(&wt, "tarefa");
        let head_origin = String::from_utf8_lossy(&Command::new("git").arg("-C").arg(&repo).args(["rev-parse", "origin/main"]).output().unwrap().stdout).trim().to_string();
        assert_eq!(merge_base_ref(&wt, "main", "HEAD"), head_origin, "main local 5 commits atrás: vale o fork na origin/main");
        assert_eq!(merge_base_ref(&wt, "origin/main", "HEAD"), head_origin);
        // o contrário: merge feito na main LOCAL (sem push) e trazido pra branch — vale o fork na main local
        git(&repo, &["checkout", "-q", "main"]); git(&repo, &["merge", "-q", "--ff-only", "origin/main"]);
        c(&repo, "só local");
        git(&wt, &["-c", "user.email=a@b", "-c", "user.name=a", "merge", "-q", "--no-edit", "main"]);
        let head_local = String::from_utf8_lossy(&Command::new("git").arg("-C").arg(&repo).args(["rev-parse", "main"]).output().unwrap().stdout).trim().to_string();
        assert_eq!(merge_base_ref(&wt, "main", "HEAD"), head_local, "origin não buscado não esconde o merge local");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod artifact_tests {
    use super::*;
    #[test]
    fn nome_citado_pelo_agente_normaliza() {
        assert_eq!(artifact_norm_name("./.cardume/artifacts/print.png", "t1"), "print.png");
        assert_eq!(artifact_norm_name(".cardume/artifacts/t1/entregaveis/r.pdf", "t1"), "entregaveis/r.pdf");
        assert_eq!(artifact_norm_name("t1/x.md", "t1"), "x.md");
        assert_eq!(artifact_norm_name("entregaveis/r.pdf", "t1"), "entregaveis/r.pdf");
        assert_eq!(artifact_norm_name("t10/x.md", "t1"), "t10/x.md");
        // caminho inteiro da worktree / do repo citado como evidência
        assert_eq!(artifact_norm_name("/Users/a/pou/.cardume/worktrees/t1/.cardume/artifacts/mobile-ios-1.png", "t1"), "mobile-ios-1.png");
        assert_eq!(artifact_norm_name("/Users/a/pou/.cardume/artifacts/t1/mobile-ios-1.png", "t1"), "mobile-ios-1.png");
        assert_eq!(artifact_norm_name("././x.png", "t1"), "x.png");
        // escapar pela evidência continua barrado
        assert!(!artifact_name_ok(&artifact_norm_name("/x/.cardume/artifacts/../../etc/passwd", "t1")));
    }
    /// Miniatura da prova (sfart://) com o layout REAL do Pou (cópia coletada em .cardume/artifacts/<tarefa>/,
    /// worktree já removida): cada forma de citar a evidência chega no arquivo; arquivo ausente = 404 (o front mostra
    /// "arquivo da prova não encontrado").
    #[test]
    fn miniatura_da_prova_pelo_sfart_com_caminhos_reais() {
        let repo = std::env::temp_dir().join(format!("sf-sfart-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        let task = "salvar-o-progresso-do-pou-e-retomar-ao-reabrir";
        let col = repo.join(".cardume").join("artifacts").join(task);
        std::fs::create_dir_all(col.join(task)).unwrap();
        let png = b"\x89PNG\r\n\x1a\nfake";
        std::fs::write(col.join("mobile-ios-1.png"), png).unwrap();
        std::fs::write(col.join(task).join("aninhado.png"), png).unwrap();
        let get = |cited: &str| {
            // o front manda "<tarefa>/<nome normalizado>" (artRelName ≡ artifact_norm_name), codificado
            let rel = format!("{task}/{}", artifact_norm_name(cited, task));
            let url = format!("/{}", rel.replace('/', "%2F"));
            media_proto::serve(&url, None, |t, n| {
                let f = artifact_in_repo(&repo, t, &artifact_norm_name(n, t))?;
                Some((f, vec![repo.join(".cardume").join("artifacts").join(t)]))
            })
        };
        for cited in ["mobile-ios-1.png", ".cardume/artifacts/mobile-ios-1.png", &format!(".cardume/artifacts/{task}/mobile-ios-1.png"),
            &format!("/Users/x/pou/.cardume/worktrees/{task}/.cardume/artifacts/mobile-ios-1.png"), "aninhado.png"] {
            let (st, h, body) = get(cited);
            assert_eq!(st, 200, "{cited}");
            assert_eq!(body, png.to_vec(), "{cited}");
            assert!(h.iter().any(|(k, v)| *k == "Content-Type" && v == "image/png"), "{cited}");
        }
        assert_eq!(get("nao-existe.png").0, 404);
        let _ = std::fs::remove_dir_all(&repo);
    }
    #[test]
    fn nome_com_subpasta_vale_mas_escape_nao() {
        assert!(artifact_name_ok("relatorio.pdf"));
        assert!(artifact_name_ok("entregaveis/relatorio.pdf"));
        assert!(!artifact_name_ok("../x.pdf"));
        assert!(!artifact_name_ok("a/../x.pdf"));
        assert!(!artifact_name_ok("/etc/passwd"));
        assert!(!artifact_name_ok("a\\b.pdf"));
        assert!(!artifact_name_ok(""));
    }
    #[test]
    fn varredura_acha_pdf_em_subpasta_e_achata_pasta_da_tarefa() {
        let tmp = std::env::temp_dir().join(format!("cardume-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("entregaveis")).unwrap();
        std::fs::create_dir_all(tmp.join("minha-tarefa")).unwrap();
        std::fs::write(tmp.join("proof.md"), "x").unwrap();
        std::fs::write(tmp.join("entregaveis/relatorio.pdf"), "%PDF").unwrap();
        std::fs::write(tmp.join("minha-tarefa/diagnostico.pdf"), "%PDF").unwrap();
        std::fs::write(tmp.join(".DS_Store"), "").unwrap();
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        scan_artifacts_dir(&tmp, "minha-tarefa", &mut out, &mut seen);
        let mut names: Vec<String> = out.iter().map(|a| a.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["diagnostico.pdf", "entregaveis/relatorio.pdf", "proof.md"]);
        assert_eq!(out.iter().find(|a| a.name == "entregaveis/relatorio.pdf").unwrap().kind, "pdf");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

fn output_timeout(mut cmd: Command, secs: u64) -> Result<std::process::Output, String> {
    use std::sync::mpsc;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let pid = child.id() as i32;
    let (tx, rx) = mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        // se o processo não avisar que terminou dentro do tempo, mata.
        if rx.recv_timeout(std::time::Duration::from_secs(secs)).is_err() {
            kill_pid(pid, procsig::KILL);
        }
    });
    let out = child.wait_with_output();
    let _ = tx.send(()); // terminou a tempo → cancela o watchdog
    let _ = watch.join();
    match out {
        Ok(o) if o.status.success() || o.status.code().is_some() => Ok(o),
        Ok(_) => Err(format!("comando expirou após {secs}s (rede indisponível?)")),
        Err(e) => Err(e.to_string()),
    }
}

/// Igual ao output_timeout, mas PARÁVEL: o processo nasce num grupo próprio
/// (detach_new_group) e o pid fica em `slot` pra um comando *_stop derrubar o grupo
/// inteiro (signal_group). Parado pelo usuário → Err(`stopped`); estourou o tempo →
/// Err("comando expirou…"). Mesmo padrão do issue_chat/ISSUE_CHAT_PID.
fn output_stoppable(cmd: Command, secs: u64, slot: &'static std::sync::atomic::AtomicI32, stopped: &str) -> Result<std::process::Output, String> {
    use std::sync::atomic::Ordering;
    // só zera se ainda for o MEU pid (outra chamada pode ter começado)
    output_stoppable_with(cmd, secs, stopped, &|pid| slot.store(pid, Ordering::SeqCst), &|pid| { let _ = slot.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst); })
}
/// Pids PARÁVEIS por pedido (chave vinda do front): duas abas fazendo a mesma coisa não se derrubam.
static KEYED_PIDS: std::sync::Mutex<Option<std::collections::HashMap<String, i32>>> = std::sync::Mutex::new(None);
fn keyed_set(key: &str, pid: i32) { if let Ok(mut g) = KEYED_PIDS.lock() { g.get_or_insert_with(Default::default).insert(key.to_string(), pid); } }
fn keyed_clear(key: &str, pid: i32) { if let Ok(mut g) = KEYED_PIDS.lock() { if let Some(m) = g.as_mut() { if m.get(key) == Some(&pid) { m.remove(key); } } } }
/// Quando cada "parar" foi pedido (por chave de pedido ou slot de tela) — os chats fora do Claude consultam antes
/// de abrir um processo novo (ex.: a 2ª tentativa do Codex depois de o modelo ser recusado).
static STOP_AT: std::sync::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> = std::sync::Mutex::new(None);
fn stop_mark(id: &str) {
    let mut g = STOP_AT.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(Default::default);
    m.retain(|_, t| t.elapsed() < std::time::Duration::from_secs(3600)); // não cresce pra sempre
    m.insert(id.to_string(), std::time::Instant::now());
}
fn stop_requested_since(id: &str, since: std::time::Instant) -> bool {
    STOP_AT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(id).copied()).is_some_and(|t| t >= since)
}
fn slot_stop_id(slot: &std::sync::atomic::AtomicI32) -> String { format!("slot:{:p}", slot as *const _) }
fn stop_keyed(key: &str) -> bool {
    stop_mark(key);
    let pid = KEYED_PIDS.lock().ok().and_then(|mut g| g.as_mut().and_then(|m| m.remove(key)));
    match pid { Some(p) if p > 0 => { signal_group(p, procsig::KILL); true } _ => false }
}
fn output_stoppable_keyed(cmd: Command, secs: u64, key: &str, stopped: &str) -> Result<std::process::Output, String> {
    output_stoppable_with(cmd, secs, stopped, &|pid| keyed_set(key, pid), &|pid| keyed_clear(key, pid))
}
fn output_stoppable_with(mut cmd: Command, secs: u64, stopped: &str, on_start: &dyn Fn(i32), on_end: &dyn Fn(i32)) -> Result<std::process::Output, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    detach_new_group(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("falha ao rodar claude: {e}"))?;
    let pid = child.id() as i32;
    on_start(pid);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let timed_out = std::sync::Arc::new(AtomicBool::new(false));
    let timed_out2 = timed_out.clone();
    let watch = std::thread::spawn(move || {
        if rx.recv_timeout(std::time::Duration::from_secs(secs)).is_err() { timed_out2.store(true, Ordering::SeqCst); signal_group(pid, procsig::KILL); }
    });
    let out = child.wait_with_output();
    let _ = tx.send(());
    let _ = watch.join();
    on_end(pid);
    let out = out.map_err(|e| e.to_string())?;
    if out.status.code().is_none() {
        return Err(if timed_out.load(Ordering::SeqCst) { format!("comando expirou após {secs}s (rede indisponível?)") } else { stopped.to_string() });
    }
    Ok(out)
}
fn stop_slot(slot: &std::sync::atomic::AtomicI32) -> bool {
    stop_mark(&slot_stop_id(slot));
    let pid = slot.swap(0, std::sync::atomic::Ordering::SeqCst);
    if pid > 0 { signal_group(pid, procsig::KILL); true } else { false }
}

/// Envia um sinal ao GRUPO de processos — atinge node + claude.
/// Unix: pid negativo (grupo criado via setsid em detach_new_group).
/// Windows: sem grupo POSIX — CONT/STOP não têm equivalente (no-op); TERM/KILL
/// derrubam a árvore inteira via `taskkill /T /F`.
#[cfg(unix)]
fn signal_group(pid: i32, sig: i32) {
    unsafe {
        libc::kill(-pid, sig);
    }
}
#[cfg(windows)]
fn signal_group(pid: i32, sig: i32) {
    if sig == procsig::TERM || sig == procsig::KILL {
        let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

/// MODO PROTEGIDO — regras de NEGAÇÃO do Claude Code (`--disallowedTools`), que valem
/// MESMO em `--permission-mode bypassPermissions` (as regras de deny são avaliadas antes
/// do modo). ESPELHO de src/engine/protect.ts (denyRules) — o teste TS confere a lista.
const PROTECT_DENY: [&str; 52] = [
    "Read(**/.env)",
    "Edit(**/.env)",
    "Read(**/.env.local)",
    "Edit(**/.env.local)",
    "Read(**/.env.*.local)",
    "Edit(**/.env.*.local)",
    "Read(**/.env.development*)",
    "Edit(**/.env.development*)",
    "Read(**/.env.production*)",
    "Edit(**/.env.production*)",
    "Read(**/.env.staging*)",
    "Edit(**/.env.staging*)",
    "Read(**/.env.test*)",
    "Edit(**/.env.test*)",
    "Read(**/*.pem)",
    "Edit(**/*.pem)",
    "Read(**/*.key)",
    "Edit(**/*.key)",
    "Read(**/id_rsa*)",
    "Edit(**/id_rsa*)",
    "Read(**/id_ed25519*)",
    "Edit(**/id_ed25519*)",
    "Read(~/.ssh/**)",
    "Edit(~/.ssh/**)",
    "Read(~/.aws/**)",
    "Edit(~/.aws/**)",
    "Read(**/.ssh/**)",
    "Edit(**/.ssh/**)",
    "Read(**/.aws/**)",
    "Edit(**/.aws/**)",
    "Read(~/.cardume/guard.key)",
    "Edit(~/.cardume/guard.key)",
    "Bash(rm -rf /)",
    "Bash(rm -rf / *)",
    "Bash(rm -rf ~)",
    "Bash(rm -rf ~/)",
    "Bash(rm -rf ~/*)",
    "Bash(rm -rf $HOME*)",
    "Bash(git push --force*)",
    "Bash(git push -f*)",
    "Bash(git push * --force*)",
    "Bash(git push * -f)",
    "Bash(git push * -f *)",
    "Bash(curl * | sh*)",
    "Bash(curl * | bash*)",
    "Bash(wget * | sh*)",
    "Bash(wget * | bash*)",
    "Bash(sudo *)",
    "Bash(cat *.env)",
    "Bash(cat *.env.local)",
    "Bash(cat *.pem)",
    "Bash(cat *id_rsa*)",
];
/// Projeto "Protegido" (padrão) ou "Livre" — Preferências do projeto grava
/// `protect:<caminho do repo>` = "0" em ~/.constellation/settings.json pra desligar.
fn protect_on(repo: &std::path::Path) -> bool {
    setting_get(&format!("protect:{}", repo.display())).map(|v| v.trim() != "0").unwrap_or(true)
}
/// "Pode ler o .env" deste projeto (Projeto › Regras, ou o botão na conversa): `envread:<repo>` = "1".
/// Só LEITURA: editar .env, chaves, ~/.ssh, ~/.aws e os destrutivos seguem bloqueados. Padrão: não.
fn env_read_on(repo: &std::path::Path) -> bool {
    setting_get(&format!("envread:{}", repo.display())).map(|v| v.trim() == "1").unwrap_or(false)
}
/// Regra que some quando a leitura do .env foi liberada — ESPELHO de isEnvReadRule (src/engine/protect.ts).
fn is_env_read_rule(r: &str) -> bool {
    r.starts_with("Read(**/.env") || r == "Read(**/*.key)" || r == "Read(**/*.pem)" || r.starts_with("Bash(cat *.env") || r == "Bash(cat *.pem)"
}
/// Args a pôr ANTES de `--permission-mode` (a flag é variádica: outra flag encerra a lista).
fn protect_args(on: bool) -> Vec<String> { protect_args_env(on, false) }
fn protect_args_env(on: bool, env_read: bool) -> Vec<String> {
    if !on { return vec![]; }
    let mut v = vec!["--disallowedTools".to_string()];
    v.extend(PROTECT_DENY.iter().filter(|s| !(env_read && is_env_read_rule(s))).map(|s| s.to_string()));
    v
}
/// As regras do PROJETO: protegido/livre + "pode ler o .env".
fn protect_args_repo(repo: &std::path::Path) -> Vec<String> { protect_args_env(protect_on(repo), env_read_on(repo)) }
#[cfg(test)]
mod protect_tests {
    use super::*;
    #[test]
    fn livre_nao_passa_nada() { assert!(protect_args(false).is_empty()); }
    #[test]
    fn protegido_bloqueia_segredos_e_destrutivos() {
        let a = protect_args(true);
        assert_eq!(a[0], "--disallowedTools");
        assert_eq!(a.len(), 1 + PROTECT_DENY.len());
        for must in ["Read(**/.env)", "Edit(**/.env)", "Read(**/*.pem)", "Bash(rm -rf /)", "Bash(git push --force*)", "Bash(sudo *)"] {
            assert!(a.iter().any(|x| x == must), "{must}");
        }
        assert!(a[1..].iter().all(|r| !r.starts_with('-') && !r.contains(',')));
    }
    #[test]
    fn ler_env_liberado_so_tira_a_leitura_do_env() {
        let a = protect_args_env(true, true);
        for gone in ["Read(**/.env)", "Read(**/.env.local)", "Read(**/.env.production*)", "Read(**/*.key)", "Read(**/*.pem)", "Bash(cat *.env)", "Bash(cat *.pem)"] { assert!(!a.iter().any(|x| x == gone), "{gone}"); }
        for must in ["Edit(**/.env)", "Edit(**/*.key)", "Read(**/id_rsa*)", "Read(~/.ssh/**)", "Read(~/.aws/**)", "Read(~/.cardume/guard.key)", "Bash(cat *id_rsa*)", "Bash(sudo *)"] { assert!(a.iter().any(|x| x == must), "{must}"); }
        assert!(protect_args_env(false, true).is_empty());
        assert_eq!(protect_args_env(true, false), protect_args(true));
    }
}

/// Spawna um processo de tarefa em um NOVO grupo (setsid) e o registra por id,
/// pra podermos pausar/abortar a árvore inteira. Uma thread limpa o registro
/// quando o processo termina naturalmente (evita PID reciclado no mapa).
fn spawn_tracked(state: &State<AppState>, task_id: &str, mut cmd: Command) -> Result<(), String> {
    // O APP é quem notifica (plugin Tauri, atribuído ao Starfork — clicar
    // abre o app). As do motor via osascript saem como "Editor de Script" e o
    // clique abre ele; caladas aqui. No CLI puro (sem app) elas continuam.
    cmd.env("CARDUME_NOTIFY", "0");
    // intervalo (min) pra retomar sozinho quando bate o limite de uso da IA
    if let Some(m) = setting_get("limitRetryMin") { cmd.env("CARDUME_LIMIT_RETRY_MIN", m); }
    // modo protegido do PROJETO (padrão ligado) → o motor passa as regras de negação ao claude
    let protect = repo_of(state).map(|r| protect_on(&r)).unwrap_or(true);
    cmd.env("CARDUME_PROTECT", if protect { "1" } else { "0" });
    cmd.env("CARDUME_ENV_READ", if repo_of(state).map(|r| env_read_on(&r)).unwrap_or(false) { "1" } else { "0" });
    // novo grupo/sessão: o node vira líder e o claude herda o grupo
    detach_new_group(&mut cmd);
    // stdout/stderr ficam como o CHAMADOR configurou (ex.: new_task redireciona
    // pra .cardume/logs); quem não configura herda… nada: os callers setam null.
    let child = cmd
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("falha ao iniciar processo: {e}"))?;
    let pid = child.id() as i32;
    if let Ok(mut m) = state.procs.lock() {
        m.insert(task_id.to_string(), pid);
    }
    let procs = state.procs.clone();
    let tid = task_id.to_string();
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
        if let Ok(mut m) = procs.lock() {
            if m.get(&tid) == Some(&pid) {
                m.remove(&tid);
            }
        }
    });
    Ok(())
}

// ============================ e2e do APP (só na build de teste: `--features e2e`) ============================
/// Roteiro de teste (STARFORK_E2E_SCRIPT) que o front roda ao subir — só existe na build de teste isolada (identificador e
/// HOME próprios). No app de verdade recusa sempre: nada de código vindo de fora.
#[tauri::command(async)]
fn e2e_script() -> Result<String, String> {
    if !cfg!(feature = "e2e") { return Err("indisponível".into()); }
    let p = std::env::var("STARFORK_E2E_SCRIPT").map_err(|_| "sem roteiro".to_string())?;
    std::fs::read_to_string(p).map_err(|e| e.to_string())
}
/// Uma linha do relatório do roteiro de teste (STARFORK_E2E_REPORT).
#[tauri::command(async)]
fn e2e_report(line: String) -> Result<(), String> {
    if !cfg!(feature = "e2e") { return Err("indisponível".into()); }
    use std::io::Write;
    let p = std::env::var("STARFORK_E2E_REPORT").map_err(|_| "sem relatório".to_string())?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).map_err(|e| e.to_string())?;
    writeln!(f, "{}", line.replace('\n', " ")).map_err(|e| e.to_string())
}

// ============================ ASSUMIR no terminal (turno de fundo → PTY) ============================
/// Processo de FUNDO (headless `cardume start/talk/rework…`) desta tarefa, vivo agora — o PID do PTY não conta (o hook
/// grava o pid do terminal no mesmo `busy_pid` quando a sessão do terminal está ocupada).
pub(crate) fn headless_busy_pid(state: &State<AppState>, task_id: &str) -> Option<i32> { headless_pid(state, task_id) }
fn headless_pid(state: &State<AppState>, task_id: &str) -> Option<i32> {
    let live_pty = term::mgr().and_then(|m| m.live(task_id)).map(|s| s.pid as i32);
    live_task_pid(state, task_id).filter(|p| Some(*p) != live_pty)
}
/// Escada de sinais no GRUPO do turno de fundo (o node do motor é líder — setsid): SIGINT (o `claude -p` e o node saem
/// limpos, sem retry nem "erro"), 3 s → SIGTERM, 8 s → SIGKILL (Téo na mesa). Devolve se morreu.
fn stop_ladder(p: i32) -> bool {
    // líder de grupo (o app sobe o motor com setsid) → o grupo inteiro; senão (motor que alguém subiu num terminal) → a
    // subárvore do processo, filhos primeiro — kill(-pid) num não-líder não faz nada (Edge Case Hunter)
    #[cfg(unix)]
    let leader = unsafe { libc::getpgid(p) } == p;
    #[cfg(not(unix))]
    let leader = true;
    let sig = |s: i32| {
        if leader { signal_group(p, s); return; }
        #[cfg(unix)]
        for x in term::subtree(&term::ps_table(), p as i64) { unsafe { libc::kill(x as i32, s); } }
    };
    sig(procsig::CONT); // pausado (teto) também precisa poder sair
    let wait = |ms: u64| { let t0 = std::time::Instant::now(); while t0.elapsed() < std::time::Duration::from_millis(ms) { if !pid_alive(p) { return true; } std::thread::sleep(std::time::Duration::from_millis(50)); } !pid_alive(p) };
    sig(procsig::INT);
    if wait(3000) { return true; }
    sig(procsig::TERM);
    if wait(5000) { return true; }
    sig(procsig::KILL);
    wait(1500)
}
/// Espera o transcript da sessão PARAR de crescer (~500 ms sem mudar, no máx. 3 s): o `--resume` só depois que o
/// último escritor soltou — dois escritores bifurcam a sessão.
fn transcript_settle(worktree: &str, sid: Option<&str>) {
    let (Some(cfg), Some(sid)) = (term_hist::claude_config_dir(), sid.filter(|s| !s.is_empty())) else { return };
    let Some(p) = term_hist::find_transcript(&cfg, worktree, sid) else { return };
    let stamp = || std::fs::metadata(&p).ok().map(|m| (m.len(), m.modified().ok()));
    let t0 = std::time::Instant::now();
    let mut last = stamp();
    let mut same_since = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let now = stamp();
        if now != last { last = now; same_since = std::time::Instant::now(); } else if same_since.elapsed() >= std::time::Duration::from_millis(500) { return; }
    }
}
/// Antes de qualquer coisa ir pro terminal: se um turno de FUNDO está vivo, ASSUME — para num ponto seguro e devolve se a
/// sessão do terminal deve ser NOVA (o turno era de planner/revisor). Sem turno de fundo → Ok(None). Piloto automático
/// → erro explicado (ele é dono do processo).
fn takeover_headless(state: &State<AppState>, task_id: &str) -> Result<Option<bool>, String> {
    let Some(p) = headless_pid(state, task_id) else { return Ok(None) };
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let (spec_json, stage, wt, sid): (String, Option<String>, Option<String>, Option<String>) = conn
        .query_row("SELECT spec_json, stage, worktree, session_id FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| e.to_string())?;
    let spec: serde_json::Value = serde_json::from_str(&spec_json).unwrap_or_default();
    if term::is_autopilot(&spec) { return Err(term::AUTOPILOT_OWNS.to_string()); }
    term::taking_set(task_id, true);
    let dead = stop_ladder(p);
    if let Ok(mut m) = state.procs.lock() { if m.get(task_id) == Some(&p) { m.remove(task_id); } }
    if !dead { term::taking_set(task_id, false); return Err("não consegui parar o turno de fundo desta tarefa — tente de novo em alguns segundos".into()); }
    let _ = conn.execute("INSERT INTO event (task_id, agent, ts, type, text, ok) VALUES (?1, 'Sistema', ?2, 'note', ?3, 1)", params![task_id, now_ms(), "trazendo a IA pro terminal — o turno de fundo parou num ponto seguro e a conversa continua aqui"]);
    let _ = conn.execute("UPDATE task SET busy_pid=NULL WHERE id=?1 AND busy_pid=?2", params![task_id, p as i64]);
    let _ = stop_set_review(&conn, task_id);
    transcript_settle(wt.as_deref().unwrap_or(""), sid.as_deref());
    Ok(Some(!term::takeover_resumes(stage.as_deref().unwrap_or(""), &spec)))
}
/// "Assumir no terminal" (a 1ª tecla no terminal de uma tarefa de fundo): para o turno de fundo e abre o PTY retomando a
/// MESMA sessão (ou nova, se o turno era de planner/revisor), quieto — as teclas guardadas no front entram depois.
#[tauri::command(async)]
fn term_takeover(state: State<AppState>, task_id: String, cols: u16, rows: u16) -> Result<(), String> {
    let r = (|| {
        let fresh = takeover_headless(&state, &task_id)?.unwrap_or(false);
        let repo = repo_of(&state)?;
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        term::open_task_x(&repo, &db, &task_id, cols, rows, true, None, true, fresh).map(|_| ())
    })();
    term::taking_set(&task_id, false);
    r
}
/// Mensagem pro terminal de uma tarefa que roda no terminal: turno de fundo vivo → assume antes (abre com o texto como 1ª
/// mensagem, na sessão certa); senão o roteamento de sempre (fila/abre).
pub(crate) fn term_route_after_takeover(state: &State<AppState>, task_id: &str, kind: &str, msg: &str, as_req: bool, deliver: Option<&str>) -> Result<(), String> {
    let r = (|| {
        if let Some(fresh) = takeover_headless(state, task_id)? {
            if fresh { term::set_fresh_next(task_id); }
        }
        term::route(state, task_id, kind, msg, as_req, deliver)
    })();
    term::taking_set(task_id, false);
    let _ = term::take_fresh_next(task_id); // não vaza pra uma abertura futura (só vale pra ESTA mensagem)
    r
}

/// Grava o status de uma tarefa direto no DB (usado por pausar/abortar, já que o
/// orquestrador está congelado/morto e não vai gravar sozinho).
fn set_task_status(state: &State<AppState>, task_id: &str, status: &str) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    conn.execute("UPDATE task SET status=?1 WHERE id=?2", params![status, task_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// O pedaço do spec que o front lê em `t.spec` no snapshot (None quando não há nada):
/// teto de custo (budgetUsd, budgetHit; `autopilot` = tarefa do piloto automático, que o app não pausa), o RESUMO das edições de agente (agentEdits: quem/quando/campos —
/// o antes/depois vem por `task_agent_edit`) e as propostas de remoção (agentProposals, curtas).
fn task_front_spec(spec: &serde_json::Value) -> Option<serde_json::Value> {
    let mut m = serde_json::Map::new();
    // ciclo da tarefa (mesa 03/10): teto/liberações, exceção "precisa de você", tipo, rodadas e o que rodou por papel; termMode (motor terminal)
    // advisor: o conselheiro PEDIDO na tarefa (faixa, Entrega e doca do terminal — src/advisor.ts)
    // verification/ciGate: o selo da verificação independente (src/test-runner.ts) e o vigia do CI (83-verificacao.js)
    for k in ["budgetUsd", "budgetHit", "autopilot", "termMode", "needsYou", "budgetReleases", "taskKind", "reviewRounds", "roleRuns", "termRole", "advisor", "verification", "ciGate"] {
        if let Some(v) = spec.get(k).filter(|v| !v.is_null()) { m.insert(k.to_string(), v.clone()); }
    }
    // Cadeado 1 na faixa: a tarefa pausa pra aprovar o plano?
    if let Some(v) = spec.pointer("/autonomy/planApproval").and_then(|v| v.as_str()) { m.insert("planApproval".into(), serde_json::json!(v)); }
    if let Some(e) = agent_edits::compact_edits(spec) { m.insert("agentEdits".into(), e); }
    if let Some(p) = spec.get("agentProposals").and_then(|v| v.as_array()) {
        let tail: Vec<serde_json::Value> = p.iter().rev().take(10).rev().cloned().collect();
        m.insert("agentProposals".into(), serde_json::Value::Array(tail));
    }
    if m.is_empty() { None } else { Some(serde_json::Value::Object(m)) }
}

/// Texto EXATO do evento que o motor grava quando o Claude Code consulta o conselheiro (src/advisor.ts advisorEventOf).
const ADVISOR_CONSULTED: &str = "Conselheiro consultado";
/// Banco travado/ocupado SOBE o erro (o snapshot cai no último estado bom em vez de esperar duas vezes o busy_timeout).
fn advisor_calls_by_task(conn: &Connection) -> Result<HashMap<String, i64>, String> {
    let mut out = HashMap::new();
    let mut st = match conn.prepare("SELECT task_id, COUNT(*) FROM event WHERE text = ?1 GROUP BY task_id") {
        Ok(st) => st,
        Err(e) if e.to_string().contains("no such table") => return Ok(out),
        Err(e) => return Err(e.to_string()),
    };
    let rows = st.query_map(params![ADVISOR_CONSULTED], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
    for row in rows { let (k, n) = row.map_err(|e| e.to_string())?; out.insert(k, n); }
    Ok(out)
}
/// Junta a contagem de consultas ao spec do front (t.spec.advisorCalls) — só quando houve alguma.
fn with_advisor_calls(spec: Option<serde_json::Value>, calls: Option<i64>) -> Option<serde_json::Value> {
    match calls.filter(|n| *n > 0) {
        None => spec,
        Some(n) => { let mut o = spec.and_then(|v| v.as_object().cloned()).unwrap_or_default(); o.insert("advisorCalls".into(), serde_json::json!(n)); Some(serde_json::Value::Object(o)) }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    title: String,
    objective: String,
    status: String,
    agent: String,
    stage: String,
    roles: serde_json::Value,
    branch: String,
    worktree: String,
    base: String,
    engine: String,
    model: Option<String>,
    created_at: i64,
    /// F4 (inventário 01): data de CONCLUSÃO = ts do último evento da tarefa (0 sem eventos) — "concluída hoje" usa esta
    finished_at: i64,
    sort_order: Option<i64>,
    deliverables: serde_json::Value,
    requirements: serde_json::Value,
    refs: serde_json::Value,
    kind: String,
    pr_url: Option<String>,
    issue_url: Option<String>,
    flag: Option<String>,
    auto_pr: Option<String>,
    linked_to: Option<String>,
    /// Plano do orquestrador que criou esta tarefa ({id,title,phase}) e de quem ela depende.
    orchestration: Option<serde_json::Value>,
    /// Campos de tarefa SOB ÉPICO (epicId, verify, covers, after, wave, risk, hitl, boundaries)
    /// tal como estão no spec — None numa tarefa comum. O front espalha isso de volta na nuvem.
    epic: Option<serde_json::Value>,
    depends_on: Vec<String>,
    /// Só as chaves do TETO de custo do spec (budgetUsd, budgetHit) — o front (53-teto-protecao) lê
    /// `t.spec`; sem isto a pausa acontecia mas a pergunta "continuar/parar" nunca aparecia.
    spec: Option<serde_json::Value>,
    /// Um turno do MOTOR está rodando agora (lock busy_pid vivo) — pode ser um
    /// turno de fundo (verificar provas, rework) mesmo com status 'review'.
    busy: bool,
    /// Pedidos (mensagens, entregáveis, rework) esperando na FILA do motor (work_queue 'queued').
    /// Com `busy` false e isto > 0 = fila parada: o front avisa em vez de a mensagem "sumir".
    queued: i64,
    /// Aviso do DETECTOR DE LOOP (src/loop-detect.ts): a IA repetindo o mesmo erro. Vem da tabela loop_state (fora do
    /// spec — nada de corrida com patch_task_spec); o front lê `t.loop`.
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    loop_warn: Option<serde_json::Value>,
    /// A tarefa roda no TERMINAL (regra única term::starts_in_terminal, já resolvida — o front não relê spec.termMode):
    /// tarefa do CLI sem `termMode` aparece como terminal antes de o PTY abrir.
    term_run: bool,
    /// Um turno de FUNDO (headless) é dono da tarefa agora: lock vivo que NÃO é o PTY dela — o terminal mostra "a IA está
    /// trabalhando sozinha · digite aqui para entrar na conversa" e a 1ª tecla assume (term_takeover)
    bg: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Review {
    task_id: String,
    summary: String,
    functions: serde_json::Value,
    files: serde_json::Value,
    how_to_test: String,
    by_agent: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Event {
    id: i64,
    task_id: String,
    agent: String,
    ts: i64,
    #[serde(rename = "type")]
    kind: String,
    text: String,
    ok: Option<i64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Claim {
    id: i64,
    task_id: String,
    agent: String,
    path: String,
    mode: String,
    yielded_to: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Diff {
    task_id: String,
    files: i64,
    additions: i64,
    deletions: i64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Pending {
    id: i64,
    task_id: String,
    agent: String,
    kind: String,
    prompt: String,
    options: serde_json::Value,
    created_at: i64,
    /// pergunta do AskUserQuestion (modo terminal): { src:"auq", group, idx, n, header, desc[], multi } — null no resto
    meta: serde_json::Value,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Cost {
    task_id: String,
    agent: String,
    role: Option<String>,
    usd: f64,
    in_tok: i64,
    out_tok: i64,
    /// duração somada dos turnos (ms) — base da previsão de tempo
    ms: i64,
    /// P7: id estável do agente (None = linha antiga, "sem ficha")
    agent_id: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    repo: Option<String>,
    /// false = pasta aberta sem repositório git (sem branch/PR/worktree até criar um)
    git: bool,
    /// false = repositório só local (sem remote): "abrir PR" vira "publicar no GitHub" (E4)
    remote: bool,
    tasks: Vec<Task>,
    events: Vec<Event>,
    claims: Vec<Claim>,
    diffs: Vec<Diff>,
    reviews: Vec<Review>,
    pending: Vec<Pending>,
    costs: Vec<Cost>,
}

/// Garante que o state.sqlite tenha as colunas/tabelas que o app CONSULTA
/// (o app abre read-only e não migra; quem migra é o CLI node). Sem isso, um
/// DB antigo quebra o snapshot inteiro e a UI fica vazia. Best-effort.
fn ensure_app_schema(db: &PathBuf) {
    if !db.exists() {
        return;
    }
    if let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE) {
        let _ = conn.busy_timeout(std::time::Duration::from_millis(5000));
        for stmt in [
            "ALTER TABLE task ADD COLUMN stage TEXT NOT NULL DEFAULT 'builder'",
            "ALTER TABLE task ADD COLUMN roles_json TEXT NOT NULL DEFAULT '[]'",
            "ALTER TABLE task ADD COLUMN session_id TEXT",
            "ALTER TABLE task ADD COLUMN sort_order INTEGER",
            "ALTER TABLE task ADD COLUMN done_roles INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE task ADD COLUMN flag TEXT",
        ] {
            let _ = conn.execute(stmt, []);
        }
        let _ = conn.execute(
            "CREATE TABLE IF NOT EXISTS cost (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, agent TEXT NOT NULL, role TEXT, usd REAL NOT NULL, in_tok INTEGER NOT NULL, out_tok INTEGER NOT NULL, created_at INTEGER NOT NULL)",
            [],
        );
        // duração por turno (previsão de tempo) — idempotente
        let _ = conn.execute("ALTER TABLE cost ADD COLUMN ms INTEGER NOT NULL DEFAULT 0", []);
        // P7 (mesa 03/10): identidade estável do agente; linha antiga fica NULL ("sem ficha")
        let _ = conn.execute("ALTER TABLE cost ADD COLUMN agent_id TEXT", []);
        let _ = conn.execute("ALTER TABLE event ADD COLUMN agent_id TEXT", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS cost_agent ON cost(agent_id)", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS ev_agent ON event(agent_id, type)", []);
        // previsão de tempo/tokens gravada ao criar a tarefa (previsto × real)
        let _ = conn.execute(
            "CREATE TABLE IF NOT EXISTS estimate (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, created_at INTEGER NOT NULL)",
            [],
        );
        let _ = conn.execute(
            "CREATE TABLE IF NOT EXISTS instruction (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, text TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open', created_at INTEGER NOT NULL, applied_at INTEGER)",
            [],
        );
        // rascunho do Planner (1 linha) — sobrevive a fechar/crashar o app
        let _ = conn.execute(
            "CREATE TABLE IF NOT EXISTS planner_draft (id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL, updated_at INTEGER NOT NULL)",
            [],
        );
    }
}

fn open(path: &PathBuf) -> Result<Connection, String> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|e| format!("abrindo {}: {}", path.display(), e))?;
    let _ = c.busy_timeout(std::time::Duration::from_millis(8000));
    Ok(c)
}

#[tauri::command(async)]
fn set_repo(state: State<AppState>, repo: String) -> Result<String, String> {
    // motivo REAL (pasta bloqueada pelo macOS ≠ falta preparar) — antes tudo virava "sem state.sqlite… rode `cardume init`"
    let db = repo_acesso::workspace_db(Path::new(&repo)).inspect_err(|e| web_log(format!("[repo] set_repo {repo} falhou: {e}")))?;
    ensure_app_schema(&db);
    web_log(format!("[repo] set_repo {repo}: ok"));
    *state.db.lock().unwrap_or_else(|e| e.into_inner()) = Some(db.clone());
    Ok(repo)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    hash: String,
    parents: Vec<String>,
    refs: String,
    author: String,
    ts: i64,
    subject: String,
}

/// Lê o grafo de commits do repo (git log --all) para desenhar as branches.
#[tauri::command(async)]
fn graph(state: State<AppState>) -> Result<Vec<Commit>, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let repo = db
        .and_then(|p| p.parent().and_then(|d| d.parent()).map(|r| r.to_path_buf()))
        .ok_or("repo não definido")?;
    let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args([
            "log",
            "--all",
            "--date-order",
            "--max-count",
            "300",
            "--pretty=format:%H\x1f%P\x1f%D\x1f%an\x1f%at\x1f%s",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Ok(vec![]);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut commits = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\u{1f}').collect();
        if f.len() < 6 {
            continue;
        }
        commits.push(Commit {
            hash: f[0].to_string(),
            parents: if f[1].is_empty() {
                vec![]
            } else {
                f[1].split(' ').map(|s| s.to_string()).collect()
            },
            refs: f[2].to_string(),
            author: f[3].to_string(),
            ts: f[4].parse().unwrap_or(0),
            subject: f[5].to_string(),
        });
    }
    Ok(commits)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommitDetail {
    hash: String,
    author: String,
    date: String,
    subject: String,
    body: String,
    files: Vec<serde_json::Value>,
    diff: String,
    task_id: Option<String>,
}

/// Resumo técnico de um commit: mensagem (o quê + porquê) + arquivos alterados.
#[tauri::command(async)]
fn commit_detail(state: State<AppState>, hash: String) -> Result<CommitDetail, String> {
    let repo = repo_of(&state)?;
    let meta = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args([
            "show",
            "-s",
            "--date=short",
            "--format=%H\u{1f}%an\u{1f}%ad\u{1f}%s\u{1f}%b",
            &hash,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&meta.stdout);
    let f: Vec<&str> = text.trim_end().splitn(5, '\u{1f}').collect();
    if f.len() < 4 {
        return Err("commit não encontrado".into());
    }
    let stat = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["diff-tree", "--no-commit-id", "--numstat", "-r", &hash])
        .output()
        .map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for line in String::from_utf8_lossy(&stat.stdout).lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 3 {
            files.push(serde_json::json!({
                "path": p[2],
                "add": p[0].parse::<i64>().unwrap_or(0),
                "del": p[1].parse::<i64>().unwrap_or(0),
            }));
        }
    }
    let patch = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["show", "--no-color", "--format=", "-p", "--unified=3", &hash])
        .output()
        .map_err(|e| e.to_string())?;
    let diff = String::from_utf8_lossy(&patch.stdout).trim_start().to_string();

    // A qual tarefa o commit pertence: branch agent/<id> que o contém, ou "(agent/<id>)" no assunto.
    let branches = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["branch", "--contains", &hash, "--format=%(refname:short)"])
        .output()
        .map_err(|e| e.to_string())?;
    let mut task_id: Option<String> = String::from_utf8_lossy(&branches.stdout)
        .lines()
        .find_map(|b| b.trim().strip_prefix("agent/").map(|s| s.to_string()));
    if task_id.is_none() {
        let subj = f.get(3).unwrap_or(&"");
        if let Some(pos) = subj.find("agent/") {
            let id: String = subj[pos + 6..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !id.is_empty() {
                task_id = Some(id);
            }
        }
    }

    Ok(CommitDetail {
        hash: f[0].to_string(),
        author: f.get(1).unwrap_or(&"").to_string(),
        date: f.get(2).unwrap_or(&"").to_string(),
        subject: f.get(3).unwrap_or(&"").to_string(),
        body: f.get(4).unwrap_or(&"").trim().to_string(),
        files,
        diff,
        task_id,
    })
}

/// Lê apenas o cache do resumo por IA (não gera). Retorna null se ainda não existe.
#[tauri::command(async)]
fn commit_summary_cached(state: State<AppState>, hash: String) -> Result<Option<String>, String> {
    let dbpath = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&dbpath, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.execute(
        "CREATE TABLE IF NOT EXISTS commit_summary(hash TEXT PRIMARY KEY, summary TEXT, created_at INTEGER)",
        [],
    );
    Ok(conn
        .query_row("SELECT summary FROM commit_summary WHERE hash=?1", params![&hash], |r| r.get::<_, String>(0))
        .ok())
}

/// Resumo técnico do commit escrito pela IA (Claude) — explica o quê e o porquê.
/// Cacheado por hash em commit_summary (gera uma vez; depois é instantâneo).
#[tauri::command]
async fn ai_commit_summary(state: State<'_, AppState>, hash: String) -> Result<String, String> {
    let dbpath = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let repo = dbpath
        .parent()
        .and_then(|d| d.parent())
        .map(|r| r.to_path_buf())
        .ok_or("repo inválido")?;

    let conn = Connection::open_with_flags(&dbpath, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    conn.execute(
        "CREATE TABLE IF NOT EXISTS commit_summary(hash TEXT PRIMARY KEY, summary TEXT, created_at INTEGER)",
        [],
    )
    .map_err(|e| e.to_string())?;
    if let Ok(s) = conn.query_row("SELECT summary FROM commit_summary WHERE hash=?1", params![&hash], |r| r.get::<_, String>(0)) {
        return Ok(s);
    }

    let git = |args: &[&str]| {
        Command::new("git").arg("-C").arg(&repo).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    };
    let msg = git(&["show", "-s", "--format=%s%n%b", &hash]).map_err(|e| e.to_string())?.trim().to_string();
    let mut diff = git(&["show", "--no-color", "--format=", "-p", &hash]).map_err(|e| e.to_string())?;
    if diff.len() > 8000 {
        diff.truncate(8000);
        diff.push_str("\n…(diff truncado)");
    }

    // contexto da tarefa (objetivo + entregáveis), quando o commit é de um agente
    let branches = git(&["branch", "--contains", &hash, "--format=%(refname:short)"]).map_err(|e| e.to_string())?;
    let task_id = branches
        .lines()
        .find_map(|b| b.trim().strip_prefix("agent/").map(|s| s.to_string()))
        .or_else(|| {
            msg.find("agent/").map(|p| {
                msg[p + 6..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect::<String>()
            }).filter(|x| !x.is_empty())
        });
    let mut ctx = String::new();
    if let Some(tid) = &task_id {
        if let Ok((obj, spec)) = conn.query_row("SELECT objective, spec_json FROM task WHERE id=?1", params![tid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            ctx.push_str(&format!("Objetivo da tarefa: {obj}\n"));
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&spec) {
                if let Some(dels) = v.get("deliverables").and_then(|d| d.as_array()) {
                    let list: Vec<String> = dels.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
                    if !list.is_empty() {
                        ctx.push_str(&format!("Entregáveis pedidos: {}\n", list.join("; ")));
                    }
                }
            }
        }
    }

    let prompt = format!(
        "Você é um revisor de código sênior. Em 2 a 4 frases, explique de forma TÉCNICA e direta O QUE foi feito neste commit e POR QUE (a intenção/como se conecta ao objetivo). NÃO liste arquivos nem número de linhas — foque na mudança e no propósito. Responda em português.\n\n{ctx}Mensagem do commit: {msg}\n\nDiff:\n{diff}"
    );
    let summary = ai_once::ai_once_as("commit-pr", Some(std::path::Path::new(&repo)), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: None, claude_extra: &[], cwd: Some(&repo), secs: 60 })?;
    if summary.is_empty() {
        return Err("a IA devolveu uma resposta vazia — tente de novo".into());
    }
    let _ = conn.execute("INSERT OR REPLACE INTO commit_summary(hash,summary,created_at) VALUES(?1,?2,?3)", params![&hash, &summary, now_ms()]);
    Ok(summary)
}

/// Commits de uma tarefa (base..branch) — para vincular commits à tarefa.
#[tauri::command(async)]
fn task_commits(state: State<AppState>, task_id: String) -> Result<Vec<serde_json::Value>, String> {
    Ok(task_commit_info(state, task_id)?.commits)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct CommitInfo {
    /// commits À FRENTE da base (mais novo primeiro)
    commits: Vec<serde_json::Value>,
    /// a worktree tem alterações ainda não commitadas (o front diz "alterações não commitadas")
    uncommitted: bool,
}

/// Commits à frente da base + se há alteração não commitada. Conta a partir da WORKTREE (HEAD — o mesmo ponto do
/// diffstat do motor, `base...HEAD`) quando ela existe; só sem worktree cai na branch gravada no repo. Antes contava
/// SÓ por `task.branch` no repo: worktree noutra branch (ex.: PR de fora em "homol") ou branch renomeada → "0 commits"
/// numa tarefa em revisão com +20 −14.
#[tauri::command(async)]
fn task_commit_info(state: State<AppState>, task_id: String) -> Result<CommitInfo, String> {
    let dbpath = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let repo = dbpath.parent().and_then(|d| d.parent()).map(|r| r.to_path_buf()).ok_or("repo inválido")?;
    let conn = open(&dbpath)?;
    // tarefa fora do state.sqlite do projeto ATIVO (apagada, de outro projeto, só na nuvem): não há
    // commits a listar — vazio, não "Query returned no rows" (era o erro recorrente em app_errors)
    let (branch, base, wt): (String, String, String) = match conn
        .query_row("SELECT branch, base, worktree FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
    {
        Ok(v) => v,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(CommitInfo::default()),
        Err(e) => return Err(e.to_string()),
    };
    Ok(commit_info_in(&repo, &base, &branch, (!wt.is_empty()).then(|| PathBuf::from(&wt)).as_deref()))
}

fn commit_info_in(repo: &Path, base: &str, branch: &str, wt: Option<&Path>) -> CommitInfo {
    let live = wt.filter(|w| w.join(".git").exists());
    let (dir, tip) = match live { Some(w) => (w.to_path_buf(), "HEAD".to_string()), None => (repo.to_path_buf(), branch.to_string()) };
    // sem worktree e branch já dentro da base (merge commit): fork pelo merge commit — senão "0 commits" na mergeada
    let mb = if live.is_some() { merge_base_ref(&dir, base, &tip) } else { task_code::fork_point(&dir, base, &tip) };
    let mut commits = Vec::new();
    if let Ok(out) = Command::new("git").arg("-C").arg(&dir)
        .args(["log", &format!("{mb}..{tip}"), "--format=%H\u{1f}%s\u{1f}%an\u{1f}%ad", "--date=short"]).output()
    {
        // falhou (branch removida — tarefa mergeada): sem commits a listar
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let f: Vec<&str> = line.split('\u{1f}').collect();
                if f.len() >= 2 {
                    commits.push(serde_json::json!({
                        "hash": f[0], "subject": f[1],
                        "author": f.get(2).unwrap_or(&""), "date": f.get(3).unwrap_or(&""),
                    }));
                }
            }
        }
    }
    // alteração não commitada (ignora a pasta do próprio Starfork: .cardume/ é artefato, não código)
    let uncommitted = live.is_some_and(|w| Command::new("git").arg("-C").arg(w)
        .args(["status", "--porcelain", "--untracked-files=normal", "--", ".", ":(exclude).cardume"]).output()
        .map(|o| o.status.success() && !o.stdout.iter().all(|b| b.is_ascii_whitespace()))
        .unwrap_or(false));
    CommitInfo { commits, uncommitted }
}

/// Resolve o repo do projeto ativo (parent do .cardume/state.sqlite).
fn active_repo(state: &State<AppState>) -> Result<PathBuf, String> {
    let dbpath = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    dbpath.parent().and_then(|d| d.parent()).map(|r| r.to_path_buf()).ok_or_else(|| "repo inválido".to_string())
}

/// Métricas de coordenação (conflitos, colisões, reworks) — baseline do "caos".
/// Mesmo JSON do `cardume metrics --json` (Store.coordinationMetrics no núcleo TS), mas feito AQUI
/// com 3 COUNTs read-only: antes spawnava `node cli.mjs metrics` a cada 20s (e a cada 2s quando
/// falhava), abrindo o Store com migrate() no MESMO sqlite em que os agentes escrevem.
#[tauri::command(async)]
fn coordination_metrics(state: State<AppState>) -> Result<String, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0) };
    let mut by_status = serde_json::Map::new();
    let mut total: i64 = 0;
    if let Ok(mut st) = conn.prepare("SELECT status, COUNT(*) FROM task GROUP BY status") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for (k, n) in rows.flatten() {
                total += n;
                by_status.insert(k, serde_json::json!(n));
            }
        }
    }
    let conflict = by_status.get("conflict").and_then(|v| v.as_i64()).unwrap_or(0);
    let m = serde_json::json!({
        "totalTasks": total,
        "byStatus": by_status,
        "conflictTasks": conflict,
        "collisionEvents": count("SELECT COUNT(*) FROM event WHERE type = 'collision'"),
        "reworkCount": count("SELECT COUNT(*) FROM work_queue WHERE kind = 'rework'"),
    });
    Ok(m.to_string())
}

/// Checa sobreposição de escopo de uma demanda nova contra tarefas ativas.
/// `owns` = padrões separados por vírgula (ex.: "src/auth/**,src/api/*.ts").
/// Proxy do CLI `cardume overlap --owns <...> --json`. Retorna JSON de ScopeOverlap[].
#[tauri::command(async)]
fn overlap_check(state: State<AppState>, owns: String) -> Result<String, String> {
    let repo = active_repo(&state)?;
    let out = node_cmd()
        .args([
            "--disable-warning=ExperimentalWarning".to_string(),
            cli_path(&repo),
            "overlap".to_string(),
            "--owns".to_string(),
            owns,
            "--repo".to_string(),
            repo.display().to_string(),
            "--json".to_string(),
        ])
        .current_dir(&repo)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------- edições de spec feitas por agentes (src/agent-edits.ts) ----------
/// Pendências que o motor não aplica sozinho (épico/cartão na nuvem): o front aplica pela sessão dele.
#[tauri::command(async)]
fn agent_edits_pending(state: State<AppState>) -> Result<Vec<serde_json::Value>, String> {
    let repo = active_repo(&state)?;
    Ok(agent_edits::read_pending(&repo.join(".cardume").join("agent-edits")))
}

/// Contexto vivo do épico pro motor (src/epic-context.ts) — escrita atômica em .cardume/epic-context/.
#[tauri::command(async)]
fn write_epic_context(state: State<AppState>, epic_id: String, json: String) -> Result<(), String> {
    let repo = active_repo(&state)?;
    epic_context::write_context(&repo.join(".cardume").join("epic-context"), &epic_id, &json)
}

/// Épicos cujo contexto o motor pediu pra atualizar (lê e apaga o pedido).
#[tauri::command(async)]
fn epic_context_requests(state: State<AppState>) -> Result<Vec<String>, String> {
    let repo = active_repo(&state)?;
    Ok(epic_context::take_requests(&repo.join(".cardume").join("epic-context")))
}

/// Anota o desfecho (applied | refused | gone) — a edição sai da fila de vez.
#[tauri::command(async)]
fn agent_edits_done(state: State<AppState>, id: String, outcome: String, msg: Option<String>) -> Result<(), String> {
    let repo = active_repo(&state)?;
    agent_edits::mark_done(&repo.join(".cardume").join("agent-edits"), &id, &outcome, &msg.unwrap_or_default())
}

/// Edita / desfaz / decide proposta na spec de uma tarefa LOCAL sem acionar o agente dela.
/// Proxy do CLI `cardume task edit <id> --json [--patch <json>] [--edit-id <id>] [--undo|--approve|--reject <id>]`.
/// Ok = JSON do resultado (com `mode`: applied | queued | proposed | unchanged); Err = mensagem do motor.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn task_edit_cli(state: State<AppState>, task_id: String, patch: Option<String>, undo: Option<String>, approve: Option<String>, reject: Option<String>,
                 edit_id: Option<String>, by_agent: Option<String>, by_task: Option<String>, note: Option<String>) -> Result<String, String> {
    let repo = active_repo(&state)?;
    let mut args = vec![
        "--disable-warning=ExperimentalWarning".to_string(),
        cli_path(&repo),
        "task".to_string(),
        "edit".to_string(),
        task_id,
        "--json".to_string(),
        "--repo".to_string(),
        repo.display().to_string(),
        "--by-agent".to_string(),
        by_agent.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Você".to_string()),
    ];
    for (flag, v) in [("--patch", patch), ("--undo", undo), ("--approve", approve), ("--reject", reject), ("--edit-id", edit_id), ("--by-task", by_task), ("--note", note)] {
        if let Some(v) = v.filter(|s| !s.trim().is_empty()) { args.push(flag.into()); args.push(v); }
    }
    let out = node_cmd().args(&args).current_dir(&repo).env_remove("CARDUME_ROLE").output().map_err(|e| e.to_string())?;
    agent_edits::parse_cli_edit(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

// ---------- pedidos de épico do motor (src/epic-requests.ts): criar épico / vincular tarefas existentes ----------
/// Pedidos ainda sem resultado (o front executa com a sessão do time).
#[tauri::command(async)]
fn epic_requests_pending(state: State<AppState>) -> Result<Vec<serde_json::Value>, String> {
    let repo = active_repo(&state)?;
    Ok(epic_requests::read_pending(&repo.join(".cardume").join("epic-requests")))
}

/// Resultado de um pedido (o CLI/MCP que pediu está esperando por ele).
#[tauri::command(async)]
fn epic_request_done(state: State<AppState>, id: String, result: String) -> Result<(), String> {
    let repo = active_repo(&state)?;
    epic_requests::write_result(&repo.join(".cardume").join("epic-requests"), &id, &result)
}

/// Lista dos épicos do time pro `cardume epic list` / tool list_epics.
#[tauri::command(async)]
fn write_team_epics(state: State<AppState>, json: String) -> Result<(), String> {
    let repo = active_repo(&state)?;
    epic_requests::write_epics(&repo.join(".cardume").join("epic-requests"), &json)
}

/// A nuvem confirmou → a tarefa LOCAL passa a ser (ou deixa de ser) do épico. Proxy do CLI
/// `cardume epic apply-link <taskId> --json (--epic-id <id> [--epic-title …] [--patch '{"doneWhen":[…],"seq":N}'] | --clear)`.
/// Nunca muda status/worktree/sessão da tarefa.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn epic_link_cli(state: State<AppState>, task_id: String, epic_id: Option<String>, epic_title: Option<String>, done_when: Option<Vec<String>>, seq: Option<i64>,
                 by_agent: Option<String>, by_task: Option<String>) -> Result<String, String> {
    let repo = active_repo(&state)?;
    let by = by_agent.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Starfork".to_string());
    let args = epic_requests::link_cli_args(&cli_path(&repo), &repo.display().to_string(), &task_id, epic_id.as_deref(), epic_title.as_deref(),
        &done_when.unwrap_or_default(), seq.unwrap_or(0), &by, by_task.as_deref());
    let out = node_cmd().args(&args).current_dir(&repo).env_remove("CARDUME_ROLE").env_remove("CARDUME_TASK").output().map_err(|e| e.to_string())?;
    agent_edits::parse_cli_edit(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

/// Lista OFICIAL do "pronto quando" (da nuvem) → cópias locais das tarefas abertas do épico (CLI `epic sync`).
#[tauri::command(async)]
fn epic_sync_cli(state: State<AppState>, epic_id: String, done_when: Vec<String>, seq: Option<i64>, note: Option<String>) -> Result<String, String> {
    let repo = active_repo(&state)?;
    let patch = serde_json::json!({ "doneWhen": done_when, "seq": seq.unwrap_or(0) }).to_string();
    let mut args = vec![
        "--disable-warning=ExperimentalWarning".to_string(), cli_path(&repo), "epic".into(), "sync".into(), epic_id,
        "--json".into(), "--repo".into(), repo.display().to_string(), "--by-agent".into(), "Starfork".into(), "--patch".into(), patch,
    ];
    if let Some(n) = note.filter(|s| !s.trim().is_empty()) { args.push("--note".into()); args.push(n); }
    let out = node_cmd().args(&args).current_dir(&repo).env_remove("CARDUME_ROLE").output().map_err(|e| e.to_string())?;
    agent_edits::parse_cli_edit(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}

/// Detalhe COMPLETO (antes → depois) de uma edição/proposta de agente — o snapshot só leva o resumo.
#[tauri::command(async)]
fn task_agent_edit(state: State<AppState>, task_id: String, edit_id: String) -> Result<serde_json::Value, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(3000));
    let spec_json: String = conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get(0)).map_err(|_| "tarefa não encontrada".to_string())?;
    let spec: serde_json::Value = serde_json::from_str(&spec_json).map_err(|_| "spec ilegível".to_string())?;
    for k in ["agentEdits", "agentProposals"] {
        if let Some(hit) = spec.get(k).and_then(|v| v.as_array()).and_then(|a| a.iter().find(|e| e.get("id").and_then(|x| x.as_str()) == Some(edit_id.as_str()))) {
            return Ok(hit.clone());
        }
    }
    Err("edição não encontrada (saiu do rastro)".into())
}

// ---------- lista de projetos (switcher multi-projeto) ----------
fn projects_file() -> PathBuf {
    let home = home_dir_s();
    PathBuf::from(home).join(".cardume").join("projects.json")
}
/// TODOS os caminhos salvos (de todas as contas) — boot e a lista branca do reveal_project.
fn read_project_list() -> Vec<String> {
    projetos_conta::read_from(&projects_file()).items.into_iter().map(|e| e.path).collect()
}
/// Caminhos que a conta ATUAL enxerga (dela + os sem dono) — o que a barra lateral, a Central,
/// as concluídas e os planos mostram. Projeto de outra conta fica oculto, nunca apagado.
fn visible_project_list() -> Vec<String> {
    let user = projetos_conta::current_user();
    projetos_conta::visible_paths(&projetos_conta::read_from(&projects_file()), user.as_deref())
}
/// Projeto aberto/criado: topo da lista e, com sessão, passa a ser da conta logada.
fn register_opened_project(path: &str) {
    let user = projetos_conta::current_user();
    projetos_conta::update(&projects_file(), |f| projetos_conta::register_opened(f, path, user.as_deref()));
}
fn active_repo_of(state: &State<AppState>) -> Option<String> {
    state
        .db
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .and_then(|p| p.parent().and_then(|d| d.parent()).map(|r| r.display().to_string()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    path: String,
    name: String,
    active: bool,
}

/// Projetos da conta atual (+ os sem dono). `user` (id da nuvem; vazio = sem sessão) atualiza a conta
/// da vez; sem o argumento vale a última que o front informou.
#[tauri::command(async)]
fn list_projects(state: State<AppState>, user: Option<String>) -> Vec<Project> {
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
fn set_projects_user(state: State<AppState>, user: Option<String>) -> serde_json::Value {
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
fn active_for_user(active: Option<&str>, user: Option<&str>, f: &projetos_conta::ProjFile, vis: &[String]) -> Option<Option<PathBuf>> {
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
fn projects_scope() -> serde_json::Value {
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
fn projects_owner_audit() -> serde_json::Value {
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
struct ProjAssign {
    path: String,
    owner: Option<String>,
}
/// Grava os donos decididos pela migração (`done` encerra a migração do formato antigo).
#[tauri::command(async)]
fn assign_project_owners(assign: Vec<ProjAssign>, done: bool) -> serde_json::Value {
    let pairs: Vec<(String, Option<String>)> = assign.into_iter().map(|a| (a.path, a.owner)).collect();
    projetos_conta::update(&projects_file(), |f| projetos_conta::assign(f, &pairs, done));
    projects_scope()
}

/// Abre um projeto: valida git, inicializa o workspace do Starfork se preciso,
/// torna-o o projeto ativo e adiciona ao topo da lista.
#[tauri::command(async)]
fn open_project(state: State<AppState>, path: String) -> Result<String, String> {
    open_project_at(&state, &path)
}

/// Cache do "é git?" por pasta (30s): o snapshot perguntava a cada 1s = fork+exec de
/// `git rev-parse` por segundo. git_init_repo limpa; o TTL cobre `git init` feito fora do app.
fn git_cache() -> &'static Mutex<HashMap<String, (bool, std::time::Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
fn repo_is_git_cached(path: &str) -> bool {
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
fn remote_cache() -> &'static Mutex<HashMap<String, (bool, std::time::Instant)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
fn repo_has_remote(path: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("remote")
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}
fn repo_has_remote_cached(path: &str) -> bool {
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
fn publish_github(state: State<AppState>, private: bool, owner: String, account: Option<String>) -> Result<String, String> {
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
fn gh_create_cmd(repo: &std::path::Path, owner: &str, account: Option<&str>) -> Command {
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
fn repo_is_git(path: &str) -> bool {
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
fn git_init_repo(state: State<AppState>) -> Result<String, String> {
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

fn open_project_at(state: &AppState, path: &str) -> Result<String, String> {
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
fn create_project(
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
fn starfork_projects_dir() -> PathBuf {
    PathBuf::from(home_dir_s()).join("Documents").join("Starfork")
}

/// Nome livre dentro de `parent`: `slug`, senão `slug-2`, `slug-3`…
fn unique_child(parent: &std::path::Path, slug: &str) -> String {
    if !parent.join(slug).exists() { return slug.to_string(); }
    let mut n = 2;
    loop {
        let c = format!("{slug}-{n}");
        if !parent.join(&c).exists() { return c; }
        n += 1;
    }
}

/// letra acentuada → letra base (sem crate de Unicode: cobre o português e o espanhol)
fn fold_accent(c: char) -> char {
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

fn project_slug(name: &str) -> String {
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
fn git_available() -> bool {
    Command::new("git").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}
const GIT_MISSING_MSG: &str = "O git não está instalado neste computador (o Starfork usa o git por baixo pra guardar cada versão do seu trabalho).\n\nNo Mac: abra o app Terminal, cole  xcode-select --install  e aperte Enter; aceite a instalação. No Windows/Linux: instale pelo site git-scm.com.\n\nDepois clique em Começar de novo.";

/// Onde o "Começar" vai criar a pasta (sem criar nada): ~/Documents/Starfork/<nome livre>
#[tauri::command(async)]
fn quick_project_target(name: String) -> Result<String, String> {
    let slug = project_slug(&name);
    if slug.is_empty() { return Err("dê um nome ao projeto".into()); }
    let dir = starfork_projects_dir();
    Ok(dir.join(unique_child(&dir, &slug)).display().to_string())
}

/// Endereço de clone → (url pro git, nome da pasta). Aceita https://…, git@host:dono/repo(.git) e o atalho
/// "github.com/dono/repo" (vira https). Recusa o resto (nada de file://, ext:: ou caminho local).
fn clone_url_norm(raw: &str) -> Result<(String, String), String> {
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
fn clone_project(state: State<AppState>, url: String) -> Result<String, String> {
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
fn quick_create_project(state: State<AppState>, name: String) -> Result<String, String> {
    if !git_available() { return Err(GIT_MISSING_MSG.into()); }
    let slug = project_slug(&name);
    if slug.is_empty() { return Err("dê um nome ao projeto".into()); }
    let dir = starfork_projects_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("não consegui criar a pasta {}: {e}", dir.display()))?;
    let free = unique_child(&dir, &slug);
    create_project_in(&state, dir.display().to_string(), free, false, true, String::new(), None)
}

fn create_project_in(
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

// ---------- contas do GitHub (gh auth) ----------
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct GhAccount {
    user: String,
    active: bool,
    protocol: String,
}

/// Contas logadas no `gh` (pode haver várias; a ATIVA é a que abre PR e faz push).
#[tauri::command(async)]
fn gh_accounts() -> Result<Vec<GhAccount>, String> {
    gh_accounts_with(&gh_bin())
}
/// `gh` = binário (nos testes, um gh falso).
fn gh_accounts_with(gh: &str) -> Result<Vec<GhAccount>, String> {
    let mut c = Command::new(gh);
    c.args(["auth", "status"]);
    // gh NÃO instalado = nenhuma conta (a tela já oferece instalar) — antes virava erro no painel (30/09)
    let out = match output_timeout(c, 10) {
        Ok(o) => o,
        Err(e) if e.contains("os error 2") || e.to_lowercase().contains("no such file") || e.contains("not found") => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout);
    let mut list: Vec<GhAccount> = vec![];
    for line in text.lines() {
        let l = line.trim();
        if let Some(i) = l.find(" account ") {
            if l.contains("Logged in to") {
                let rest = &l[i + 9..];
                let user = rest.split_whitespace().next().unwrap_or("").to_string();
                if !user.is_empty() {
                    list.push(GhAccount { user, active: false, protocol: "https".into() });
                }
            }
        } else if l.starts_with("- Active account:") {
            if let Some(last) = list.last_mut() { last.active = l.ends_with("true"); }
        } else if l.starts_with("- Git operations protocol:") {
            if let Some(last) = list.last_mut() { last.protocol = l.rsplit(' ').next().unwrap_or("https").to_string(); }
        }
    }
    if list.is_empty() && !out.status.success() {
        return Err("gh sem login — adicione uma conta".into());
    }
    Ok(list)
}

/// Torna outra conta a ativa (PRs e push passam a usar ela — git via credencial do gh).
#[tauri::command(async)]
fn gh_switch_account(user: String) -> Result<String, String> {
    let mut c = Command::new(gh_bin());
    c.env_remove("GH_TOKEN").env_remove("GITHUB_TOKEN"); // com a variável setada o gh recusa trocar de conta
    c.args(["auth", "switch", "-h", "github.com", "-u", &user]);
    let out = output_timeout(c, 15)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut g = Command::new(gh_bin());
    g.args(["auth", "setup-git", "-h", "github.com"]);
    let _ = output_timeout(g, 15);
    Ok(user)
}

struct GhLogin {
    log: String,
    done: bool,
    ok: bool,
}
static GH_LOGIN: Mutex<Option<GhLogin>> = Mutex::new(None);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GhLoginStart { code: String, url: String }

/// Começa `gh auth login` por navegador: devolve o código de uso único e a URL
/// (github.com/login/device). O processo segue em background até o usuário
/// autorizar; `gh_login_status` acompanha. Nenhum token passa pelo app.
#[tauri::command(async)]
fn gh_login_start() -> Result<GhLoginStart, String> {
    *GH_LOGIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(GhLogin { log: String::new(), done: false, ok: false });
    let mut child = Command::new(gh_bin())
        .args(["auth", "login", "-h", "github.com", "-p", "https", "-w", "--skip-ssh-key"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("gh: {e}"))?;
    if let Some(mut si) = child.stdin.take() {
        use std::io::Write;
        let _ = si.write_all(b"\n\n");
    }
    let stderr = child.stderr.take();
    let stdout = child.stdout.take();
    fn pump<R: std::io::Read + Send + 'static>(r: Option<R>) {
        if let Some(mut r) = r {
            std::thread::spawn(move || {
                let mut buf = [0u8; 512];
                loop {
                    match r.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let s = String::from_utf8_lossy(&buf[..n]).to_string();
                            if let Some(g) = GH_LOGIN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { g.log.push_str(&s); }
                        }
                    }
                }
            });
        }
    }
    pump(stderr);
    pump(stdout);
    std::thread::spawn(move || {
        let ok = child.wait().map(|s| s.success()).unwrap_or(false);
        if let Some(g) = GH_LOGIN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { g.done = true; g.ok = ok; }
        if ok {
            let mut g = Command::new(gh_bin());
            g.args(["auth", "setup-git", "-h", "github.com"]);
            let _ = output_timeout(g, 15);
        }
    });
    // espera o código aparecer (XXXX-XXXX)
    for _ in 0..80 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let (log, done) = {
            let g = GH_LOGIN.lock().unwrap_or_else(|e| e.into_inner());
            g.as_ref().map(|x| (x.log.clone(), x.done)).unwrap_or_default()
        };
        if let Some(code) = log.split(|c: char| c.is_whitespace()).find(|t| t.len() == 9 && t.as_bytes()[4] == b'-' && t.chars().filter(|c| *c != '-').all(|c| c.is_ascii_alphanumeric() && !c.is_ascii_lowercase())) {
            return Ok(GhLoginStart { code: code.to_string(), url: "https://github.com/login/device".into() });
        }
        if done {
            return Err(format!("gh encerrou antes de gerar o código:\n{}", log.trim()));
        }
    }
    Err("gh não respondeu com o código (rede?)".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GhLoginStatus { done: bool, ok: bool, log: String }

#[tauri::command(async)]
fn gh_login_status() -> GhLoginStatus {
    let g = GH_LOGIN.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(x) => GhLoginStatus { done: x.done, ok: x.ok, log: x.log.clone() },
        None => GhLoginStatus { done: true, ok: false, log: String::new() },
    }
}

/// Donos possíveis pro repositório novo: usuário + organizações de TODAS as contas logadas no gh
/// (cada conta consultada com o próprio token — a ativa não importa). A ativa vem primeiro.
#[tauri::command(async)]
fn gh_owners() -> Vec<gh_contas::GhOwner> {
    gh_contas::list_owners_with(&gh_bin())
}

/// Troca o projeto ativo para um já existente na lista.
#[tauri::command(async)]
fn switch_project(state: State<AppState>, path: String) -> Result<String, String> {
    let db = repo_acesso::workspace_db(Path::new(&path)).inspect_err(|e| web_log(format!("[repo] trocar pra {path} falhou: {e}")))?;
    ensure_app_schema(&db);
    *state.db.lock().unwrap_or_else(|e| e.into_inner()) = Some(db);
    // move pro topo: o topo da lista é o "último projeto ativo" restaurado no boot
    projetos_conta::update(&projects_file(), |f| projetos_conta::touch(f, &path, None)); // só reordena: o dono não muda
    Ok(path)
}

/// Remove um projeto da lista (não apaga nada do repo em disco).
#[tauri::command(async)]
fn remove_project(state: State<AppState>, path: String) -> Vec<String> {
    projetos_conta::update(&projects_file(), |f| f.items.retain(|e| e.path != path));
    let list = visible_project_list();
    // BUG-20: tirar o projeto ATIVO da lista também o fecha — vai pro próximo da lista (ou pro estado vazio).
    // Antes ele seguia aberto e o list_projects o devolvia pra lista no refresh seguinte.
    if active_repo_of(&state).as_deref() == Some(path.as_str()) {
        let next = list.iter().map(|p| PathBuf::from(p).join(".cardume").join("state.sqlite")).find(|db| db.exists());
        if let Some(db) = &next { ensure_app_schema(db); }
        *state.db.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }
    list
}

/// Abre a pasta de um projeto DA LISTA no Finder/Explorer (o open_url só aceita http/https — BUG-15).
#[tauri::command(async)]
fn reveal_project(path: String) -> Result<(), String> {
    // só pastas que já são projetos conhecidos: o webview não pode mandar abrir um caminho qualquer
    if !read_project_list().iter().any(|p| p == &path) {
        return Err("esse projeto não está na lista".into());
    }
    let dir = PathBuf::from(&path);
    if !dir.is_dir() {
        return Err(format!("a pasta não existe mais: {path}"));
    }
    os_open(dir.as_os_str()).map_err(|e| format!("não consegui abrir a pasta: {e}"))?;
    Ok(())
}

// ---------- artefatos da tarefa (docs/provas produzidos pelo agente) ----------
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Artifact {
    name: String,
    kind: String, // "doc" | "image" | "pdf" | "video" | "file"
    size: u64,
    /// mtime em ms — pra ordenar por data de criação na UI.
    created: i64,
}

fn artifact_kind(name: &str) -> &'static str {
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
fn artifact_name_ok(name: &str) -> bool {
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
fn scan_artifacts_dir(dir: &std::path::Path, task_id: &str, out: &mut Vec<Artifact>, seen: &mut std::collections::HashSet<String>) {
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
fn list_artifacts(state: State<AppState>, task_id: String) -> Result<Vec<Artifact>, String> {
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
struct ArtifactContent {
    kind: String,
    text: Option<String>,
    data_url: Option<String>,
}

#[tauri::command(async)]
fn read_artifact(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactContent, String> {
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
fn base64_encode(bytes: &[u8]) -> String {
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

/// "Carimbo" barato do estado: caminho do DB + (mtime, tamanho) do state.sqlite e do -wal.
/// Qualquer escrita do motor muda o -wal (ou o arquivo principal no checkpoint). O poll de 1s
/// do front (33-switcher) só pede o snapshot inteiro (~0,5 MB de JSON) quando o carimbo muda
/// (ou a cada poucos segundos, pelo que não mora no DB: pid vivo, cache multi-projeto).
#[tauri::command(async)]
fn snapshot_stamp(state: State<AppState>) -> String {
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
fn snapshot(state: State<AppState>) -> Result<Snapshot, String> {
    let __t0 = std::time::Instant::now();
    let r = snapshot_inner(state);
    let ms = __t0.elapsed().as_millis();
    if ms > 1000 { web_log(format!("[rust] snapshot interno {ms}ms")); }
    r
}
fn snapshot_inner(state: State<AppState>) -> Result<Snapshot, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    snapshot_or_cached(path)
}
/// Último snapshot BOM por banco. Com o state.sqlite travado (checkpoint/recuperação do WAL depois de
/// um processo morto, CLI fechando…), o snapshot esperava o busy_timeout inteiro (8s) = o mesmo prazo
/// do front → "snapshot demorou >8s" e a tela parava justo depois de enviar mensagem. Agora a leitura
/// desiste em SNAP_BUSY_MS e devolve o último estado bom (até 60s de idade); o próximo poll pega o novo.
const SNAP_BUSY_MS: u64 = 2500;
fn snap_cache() -> &'static Mutex<HashMap<PathBuf, (std::time::Instant, Snapshot)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<PathBuf, (std::time::Instant, Snapshot)>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
fn snapshot_or_cached(path: Option<PathBuf>) -> Result<Snapshot, String> {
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
fn snapshot_at(path: Option<PathBuf>) -> Result<Snapshot, String> {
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
                roles: serde_json::from_str(&roles_json).unwrap_or(serde_json::Value::Array(vec![])),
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

/// Grava a resposta do humano a uma pergunta pendente (write-path do app).
#[tauri::command(async)]
fn resolve_pending(state: State<AppState>, id: i64, answer: String) -> Result<(), String> {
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
fn rework_task(state: State<AppState>, task_id: String, text: String) -> Result<(), String> {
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
fn rerun_task(state: State<AppState>, task_id: String) -> Result<(), String> {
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

/// Pede um ENTREGÁVEL sob demanda numa tarefa já pronta: doc de arquitetura,
/// testes comprovando, ou prova (prints). Roda um agente que lê o código e
/// produz o artefato — sem reimplementar. kind: "doc" | "tests" | "proof".
#[tauri::command(async)]
fn deliver_artifact(state: State<AppState>, task_id: String, kind: String) -> Result<(), String> {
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

/// "Chamar outro agente…" na revisão (src/revisao-alteracao.ts): ETAPA EXTRA com outro agente do time na MESMA branch.
/// Terminal vivo → a instrução entra na mesma sessão (`term-msg --kind stage`, o fim do turno fecha a etapa);
/// senão → `cardume etapa <tarefa> <agente>` (motor da tarefa, persona/skills do agente, teto conferido no motor).
#[tauri::command(async)]
fn extra_stage(state: State<AppState>, task_id: String, agent: String, note: Option<String>) -> Result<(), String> {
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
fn talk_task(state: State<AppState>, task_id: String, message: String, as_req: Option<bool>, agent: Option<String>) -> Result<(), String> {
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
fn add_instruction(state: State<AppState>, task_id: String, text: String) -> Result<(), String> {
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

/// Catálogo de agentes/workflows (cardume.config.json) para o modal de nova tarefa.
#[tauri::command(async)]
fn config(state: State<AppState>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let repo_cfg = match std::fs::read_to_string(repo.join("cardume.config.json")) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| e.to_string())?,
        Err(_) => serde_json::json!({ "agents": [], "workflows": [] }),
    };
    Ok(merge_global_catalog(repo_cfg))
}

/// Catálogo global do usuário (~/.cardume/agents.json) — agentes/workflows
/// disponíveis em TODO projeto. O config do repo tem precedência por id.
fn merge_global_catalog(mut cfg: serde_json::Value) -> serde_json::Value {
    let home = home_dir_s();
    let gpath = PathBuf::from(home).join(".cardume").join("agents.json");
    let global: serde_json::Value = std::fs::read_to_string(&gpath)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({ "agents": [], "workflows": [] }));
    for key in ["agents", "workflows"] {
        let have: std::collections::HashSet<String> = cfg
            .get(key)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.get("id").and_then(|i| i.as_str()).map(String::from)).collect())
            .unwrap_or_default();
        let extra: Vec<serde_json::Value> = global
            .get(key)
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter(|x| x.get("id").and_then(|i| i.as_str()).map(|id| !have.contains(id)).unwrap_or(false)).cloned().collect())
            .unwrap_or_default();
        if !extra.is_empty() {
            let arr = cfg.get_mut(key).and_then(|v| v.as_array_mut());
            if let Some(a) = arr {
                a.extend(extra);
            } else {
                cfg[key] = serde_json::Value::Array(extra);
            }
        }
    }
    cfg
}

/// Salva o catálogo (agentes + workflows) editado na UI em cardume.config.json.
#[tauri::command(async)]
fn save_config(state: State<AppState>, config: serde_json::Value) -> Result<(), String> {
    let repo = repo_of(&state)?;
    let old: serde_json::Value = std::fs::read_to_string(repo.join("cardume.config.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(serde_json::json!({}));
    let s = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    std::fs::write(repo.join("cardume.config.json"), s + "\n").map_err(|e| e.to_string())?;
    // P11: persona/modelo/motor salvos à mão (aceite explícito da pessoa) = nova versão do agente, com o valor de antes
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    for c in config_agent_changes(&old, &config) {
        let _ = agent_versions::bump_agent(&repo.join(".cardume"), &c.0, now, &c.1, &c.2, c.3.as_deref(), Some(&c.4));
    }
    Ok(())
}

/// O que mudou por agente entre dois catálogos: (id, mudança, frase, persona nova, valor de antes).
/// Só persona/modelo/motor (o que muda o comportamento). Agente novo não conta (nasce na v1).
fn config_agent_changes(old: &serde_json::Value, new: &serde_json::Value) -> Vec<(String, String, String, Option<String>, String)> {
    let mut out = vec![];
    let olds: Vec<serde_json::Value> = old["agents"].as_array().cloned().unwrap_or_default();
    for a in new["agents"].as_array().cloned().unwrap_or_default() {
        let id = a["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() { continue; }
        let Some(o) = olds.iter().find(|x| x["id"].as_str() == Some(id.as_str())) else { continue };
        let g = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        if g(o, "persona") != g(&a, "persona") { out.push((id.clone(), "persona".into(), "persona editada à mão".into(), Some(g(&a, "persona")), g(o, "persona"))); }
        if g(o, "model") != g(&a, "model") { out.push((id.clone(), "modelo".into(), format!("modelo: {} → {}", if g(o, "model").is_empty() { "padrão".into() } else { g(o, "model") }, if g(&a, "model").is_empty() { "padrão".into() } else { g(&a, "model") }), None, g(o, "model"))); }
        if g(o, "engine") != g(&a, "engine") { out.push((id.clone(), "motor".into(), format!("motor: {} → {}", g(o, "engine"), g(&a, "engine")), None, g(o, "engine"))); }
    }
    out
}

/// "Voltar pro jeito antigo" de persona/modelo/motor (P11): restaura BYTE A BYTE o valor de antes da versão atual
/// do agente no cardume.config.json e registra a volta como versão nova.
#[tauri::command(async)]
fn agent_revert(state: State<AppState>, repo: Option<String>, agent_id: String, reason: Option<String>) -> Result<serde_json::Value, String> {
    let repo = repo_or(&state, repo)?; // F5: a Memória pode estar mostrando outro projeto — o cartão manda o dele
    agent_revert_in(&repo, &agent_id, reason.as_deref().unwrap_or(""))
}
fn agent_revert_in(repo: &Path, agent_id: &str, reason: &str) -> Result<serde_json::Value, String> {
    let cd = repo.join(".cardume");
    let cur = agent_versions::read_agent_versions(&cd, agent_id);
    let v = cur["current"].as_i64().unwrap_or(1);
    let entry = cur["versions"].as_array().and_then(|l| l.iter().find(|x| x["v"].as_i64() == Some(v)).cloned()).ok_or("esse agente ainda não tem versão anterior pra voltar")?;
    let change = entry["change"].as_str().unwrap_or("");
    let key = match change { "persona" => "persona", "modelo" => "model", "motor" => "engine", _ => return Err("a última mudança desse agente foi um aprendizado — volte pela skill dele".into()) };
    let before = entry["before"].as_str().ok_or("essa versão não guardou o valor de antes")?.to_string();
    let path = repo.join("cardume.config.json");
    let mut cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let agents = cfg["agents"].as_array_mut().ok_or("catálogo sem agentes")?;
    let a = agents.iter_mut().find(|x| x["id"].as_str() == Some(agent_id)).ok_or("agente não está no catálogo do projeto")?;
    let now_val = a[key].as_str().unwrap_or("").to_string();
    if before.is_empty() && key != "persona" { if let Some(o) = a.as_object_mut() { o.remove(key); } } else { a[key] = serde_json::json!(before); }
    std::fs::write(&path, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let what = if reason.trim().is_empty() { format!("voltou {change} da v{}", v - 1) } else { format!("voltou {change} da v{}: {}", v - 1, reason.trim()) };
    let nv = agent_versions::bump_agent(&cd, agent_id, now, "voltar", &what, if key == "persona" { Some(before.as_str()) } else { None }, Some(&now_val))?;
    Ok(serde_json::json!({ "agentId": agent_id, "version": nv, "restored": key }))
}

/// "Restaurar" uma persona do histórico (Editar · ajustes avançados): põe no catálogo a persona da versão `v` e registra
/// como versão nova (com a de antes guardada — dá pra voltar de novo). Só versões de persona guardam o texto.
#[tauri::command(async)]
fn agent_restore_persona(state: State<AppState>, repo: Option<String>, agent_id: String, v: i64) -> Result<serde_json::Value, String> {
    let repo = repo_or(&state, repo)?;
    agent_restore_persona_in(&repo, &agent_id, v)
}
fn agent_restore_persona_in(repo: &Path, agent_id: &str, v: i64) -> Result<serde_json::Value, String> {
    let cd = repo.join(".cardume");
    let cur = agent_versions::read_agent_versions(&cd, agent_id);
    let entry = cur["versions"].as_array().and_then(|l| l.iter().find(|x| x["v"].as_i64() == Some(v)).cloned()).ok_or_else(|| format!("essa versão não está mais no histórico (guardamos as últimas {})", agent_versions::KEEP_VERSIONS))?;
    let persona = entry["persona"].as_str().ok_or("essa versão não mudou a persona — nada pra restaurar")?.to_string();
    let path = repo.join("cardume.config.json");
    let mut cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let a = cfg["agents"].as_array_mut().and_then(|l| l.iter_mut().find(|x| x["id"].as_str() == Some(agent_id))).ok_or("agente não está no catálogo do projeto")?;
    let before = a["persona"].as_str().unwrap_or("").to_string();
    if before == persona { return Err("a persona atual já é essa".into()); }
    a["persona"] = serde_json::json!(persona);
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let nv = agent_versions::bump_agent(&cd, agent_id, now, "persona", &format!("restaurou a persona da v{v}"), Some(&persona), Some(&before))?;
    Ok(serde_json::json!({ "agentId": agent_id, "version": nv }))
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

/// Cria e dispara uma tarefa (detached) — roda o núcleo em background; o SQLite
/// é atualizado ao vivo. Tarefas paralelas se coordenam pelo mesmo state.sqlite.
/// Conselheiro aceito no new_task: só os dois que o app oferece (o motor confere par/versão a cada abertura).
fn advisor_flag(v: Option<&str>) -> Option<&'static str> {
    match v.map(|s| s.trim().to_ascii_lowercase()).as_deref() { Some("opus") => Some("opus"), Some("fable") => Some("fable"), _ => None }
}

/// PURA: o `--term-mode` que a criação grava. terminal → "terminal"; automático só quando foi ESCOLHA (pedido "auto"
/// ou o padrão "auto" de Ajustes); senão nada (ausente = decide no início, pelo padrão).
fn term_mode_arg(terminal: bool, explicit: Option<&str>, default: &str) -> Option<&'static str> {
    if terminal { Some("terminal") } else if explicit == Some("auto") || default == "auto" { Some("auto") } else { None }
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
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
fn new_task(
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
            for _ in 0..12 {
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

/// Remote origin do repo aberto, normalizado (ex.: github.com/org/repo) —
/// identifica o "projeto" no time da nuvem, independente de https/ssh/alias.
#[tauri::command(async)]
fn repo_remote(state: State<AppState>) -> Result<String, String> {
    remote_of_path(&repo_of(&state)?)
}

/// Mesma identidade, pra QUALQUER projeto da lista local (painel de Issues: conectar vários).
#[tauri::command(async)]
fn repo_remote_of(path: String) -> Result<String, String> {
    remote_of_path(&PathBuf::from(path))
}

/// Identidade atual + a forma ANTIGA desta máquina (antes da normalização do alias de ssh):
/// o front lê a nuvem pelas duas (`in.(remote,legacy)`) e grava sempre na `remote`.
/// `path` vazio = projeto aberto. `legacy` == `remote` quando não houve mudança.
#[tauri::command(async)]
fn repo_remote_ids(state: State<AppState>, path: Option<String>) -> Result<serde_json::Value, String> {
    let repo = match path.filter(|p| !p.trim().is_empty()) { Some(p) => PathBuf::from(p), None => repo_of(&state)? };
    let remote = remote_of_path(&repo)?;
    let legacy = remote_of_path_legacy(&repo).unwrap_or_else(|_| remote.clone());
    Ok(serde_json::json!({ "remote": remote, "legacy": legacy }))
}

/// Identidade do projeto: remote do github.com (direto, com usuário/token, `www.`, alias de ssh)
/// vira SEMPRE `github.com/owner/repo`; outros hosts mantêm a forma antiga.
fn remote_of_path(repo: &PathBuf) -> Result<String, String> {
    match origin_url(repo) {
        Ok(raw) => Ok(remote_identity_from_url(&raw, &ssh_resolve_hostname_cached)),
        Err(_) => Ok(local_identity(repo)),
    }
}

/// A identidade de antes (host do jeito que estava no remote, alias incluso) — só pra achar
/// linhas/chaves gravadas por versões antigas.
fn remote_of_path_legacy(repo: &PathBuf) -> Result<String, String> {
    match origin_url(repo) {
        Ok(raw) => Ok(legacy_identity_from_url(&raw)),
        Err(_) => Ok(local_identity(repo)),
    }
}

fn local_identity(repo: &PathBuf) -> String {
    // sem remote: usa o nome da pasta como identidade local
    format!("local/{}", repo.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

fn remote_identity_from_url(raw: &str, resolve: &dyn Fn(&str) -> Option<String>) -> String {
    if let Some(r) = parse_git_remote(raw) {
        if remote_is_github(&r, resolve) { return format!("github.com/{}/{}", r.owner, r.name); }
    }
    legacy_identity_from_url(raw)
}

fn legacy_identity_from_url(raw: &str) -> String {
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
fn ssh_resolve_hostname_cached(alias: &str) -> Option<String> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, Option<String>>>> = std::sync::OnceLock::new();
    let c = C.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = c.lock().unwrap_or_else(|e| e.into_inner()).get(alias) { return v.clone(); }
    let v = ssh_resolve_hostname(alias);
    c.lock().unwrap_or_else(|e| e.into_inner()).insert(alias.to_string(), v.clone());
    v
}

/// Remote git decomposto. `ssh` = forma scp (`git@host:o/r`) ou `ssh://` — só aí o host pode ser
/// um ALIAS do ~/.ssh/config (ex.: `github.com-work`, `github-market4u`) que aponta pro github.com.
#[derive(Debug, Clone, PartialEq)]
struct GitRemote { host: String, owner: String, name: String, ssh: bool }

/// Aceita `git@host:owner/repo(.git)`, `host:owner/repo`, `ssh://git@host[:porta]/owner/repo`,
/// `https://[user[:token]@][www.]github.com/owner/repo(.git)`. Caminho local → None.
fn parse_git_remote(raw: &str) -> Option<GitRemote> {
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
fn ssh_resolve_hostname(alias: &str) -> Option<String> {
    if alias.starts_with('-') { return None; }
    let mut c = Command::new("ssh");
    c.args(["-G", alias]);
    let o = output_timeout(c, 3).ok()?;
    if !o.status.success() { return None; }
    String::from_utf8_lossy(&o.stdout).lines()
        .find_map(|l| l.strip_prefix("hostname ").map(|h| h.trim().to_ascii_lowercase()))
}

fn is_github_dot_com(h: &str) -> bool { h == "github.com" || h == "ssh.github.com" }

/// O host do remote é o github.com? Direto, via alias do ssh (resolver injetável nos testes) ou,
/// sem ssh disponível, pela heurística de alias (`github.com-work`, `github-market4u`, `github`).
/// `github.empresa.com` (Enterprise) NÃO conta: tem ponto e não é github.com.
fn remote_is_github(r: &GitRemote, resolve: &dyn Fn(&str) -> Option<String>) -> bool {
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
fn github_slug_from_url(raw: &str, resolve: &dyn Fn(&str) -> Option<String>) -> Result<(String, bool), String> {
    let r = parse_git_remote(raw).ok_or("não reconheci a URL do remote origin")?;
    if !remote_is_github(&r, resolve) {
        return Err(format!("criar PR pelo navegador só vale pra repos do github.com (o remote aponta pra {})", r.host));
    }
    Ok((format!("{}/{}", r.owner, r.name), r.host != "github.com"))
}

fn origin_url(repo: &PathBuf) -> Result<String, String> {
    let out = Command::new("git").arg("-C").arg(repo)
        .args(["config", "--get", "remote.origin.url"]).output().map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if raw.is_empty() { return Err("sem remote origin".into()); }
    Ok(raw)
}

fn github_slug_of(repo: &PathBuf) -> Result<(String, bool), String> {
    github_slug_from_url(&origin_url(repo)?, &ssh_resolve_hostname)
}

/// `--repo owner/repo` quando o origin usa alias de ssh (o gh pode não mapear o alias pro github.com).
fn gh_repo_args(repo: &PathBuf) -> Vec<String> {
    match github_slug_of(repo) {
        Ok((slug, true)) => vec!["--repo".into(), slug],
        _ => vec![],
    }
}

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

/// Reordena as tarefas no Fluxo: grava sort_order = posição na lista recebida.
#[tauri::command(async)]
fn reorder_tasks(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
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
fn start_task(state: State<AppState>, task_id: String) -> Result<(), String> {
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
fn review_pr(state: State<AppState>, pr_url: String, agents: Option<String>) -> Result<(), String> {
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
fn task_mark_closed(conn: &Connection, task_id: &str, closed: bool, at: i64) {
    let _ = conn.execute("ALTER TABLE task ADD COLUMN closed_at INTEGER", []); // idempotente
    if task_has_col_raw(conn, "closed_at") { task_col_known(conn, "closed_at"); }
    let v: Option<i64> = if closed { Some(at) } else { None };
    let _ = conn.execute("UPDATE task SET closed_at=?1 WHERE id=?2", params![v, task_id]);
}
static TASK_COL_CACHE: std::sync::OnceLock<Mutex<HashMap<(String, String), (bool, std::time::Instant)>>> = std::sync::OnceLock::new();
/// Acabou de criar a coluna: o cache passa a saber (sem esperar a revisão de 30s).
fn task_col_known(conn: &Connection, col: &str) {
    let key = (conn.path().unwrap_or("").to_string(), col.to_string());
    TASK_COL_CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner()).insert(key, (true, std::time::Instant::now()));
}
fn task_has_col_raw(conn: &Connection, col: &str) -> bool {
    conn.query_row("SELECT COUNT(*) FROM pragma_table_info('task') WHERE name=?1", params![col], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}
fn task_has_col(conn: &Connection, col: &str) -> bool {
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
fn finished_at_sql(has_closed_at: bool) -> &'static str {
    if has_closed_at { "COALESCE(task.closed_at, (SELECT e.ts FROM event e WHERE e.task_id=task.id ORDER BY e.id DESC LIMIT 1))" }
    else { "(SELECT e.ts FROM event e WHERE e.task_id=task.id ORDER BY e.id DESC LIMIT 1)" }
}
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

#[tauri::command(async)]
fn set_task_flag(state: State<AppState>, task_id: String, flag: Option<String>) -> Result<(), String> {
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

/// Momento do build (mtime do executável) — carimbo no rodapé pra saber qual
/// versão está rodando (evita depurar tela de build antiga).
#[tauri::command(async)]
fn build_info() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis().to_string())
        .unwrap_or_default()
}

/// INTEGRADA — o caminho único (merge pelo app, merge feito no GitHub e achado na conferência, "marcar como integrada"
/// à mão): status merged, data de conclusão, claims/pendências liberadas, preview morto e worktree removida.
/// `only_open`: não mexe em tarefa já encerrada (merged/done/cancelled ou flag closed) — a conferência automática
/// nunca "ressuscita" nem re-encerra. Devolve se virou integrada agora.
fn task_mark_merged(state: &State<AppState>, task_id: &str, only_open: bool) -> bool {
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

/// Marca o STATUS da tarefa manualmente (ex.: PR mergeado direto no GitHub →
/// "marcar como mergeada"; erro resolvido à mão → "voltar pra review").
/// Whitelist de estados seguros; merged também libera claims/pendências.
#[tauri::command(async)]
fn mark_task_status(state: State<AppState>, task_id: String, status: String) -> Result<(), String> {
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

// ---------- rascunho do Planner (persistência no banco) ----------
/// Salva/atualiza o rascunho do Planner (1 linha). Chamado a cada rodada da
/// conversa, pra sobreviver a fechar/crashar o app.
#[tauri::command(async)]
fn save_draft(state: State<AppState>, json: String) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let _ = conn.execute("CREATE TABLE IF NOT EXISTS planner_draft (id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL, updated_at INTEGER NOT NULL)", []);
    conn.execute(
        "INSERT INTO planner_draft(id,json,updated_at) VALUES(1,?1,?2) ON CONFLICT(id) DO UPDATE SET json=?1, updated_at=?2",
        params![json, now_ms()],
    ).map_err(|e| e.to_string())?;
    Ok(())
}
/// Lê o rascunho salvo (ou None).
#[tauri::command(async)]
fn load_draft(state: State<AppState>) -> Result<Option<String>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let r = conn.query_row("SELECT json FROM planner_draft WHERE id=1", [], |row| row.get::<_, String>(0));
    match r { Ok(s) => Ok(Some(s)), Err(_) => Ok(None) }
}
/// Descarta o rascunho (após criar a tarefa ou o usuário começar do zero).
#[tauri::command(async)]
fn clear_draft(state: State<AppState>) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
        let _ = conn.execute("DELETE FROM planner_draft WHERE id=1", []);
    }
    Ok(())
}

/// Eventos COMPLETOS de uma tarefa (texto inteiro), incremental via since_id —
/// alimenta a conversa do workspace sem inflar o snapshot de 1s.
#[tauri::command(async)]
fn task_events(state: State<AppState>, task_id: String, since_id: Option<i64>) -> Result<Vec<Event>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let since = since_id.unwrap_or(0);
    let rows = conn
        .prepare("SELECT id,task_id,agent,ts,\"type\",text,ok FROM event WHERE task_id=?1 AND id>?2 ORDER BY id LIMIT 2000")
        .map_err(|e| e.to_string())?
        .query_map(params![task_id, since], |r| {
            Ok(Event { id: r.get(0)?, task_id: r.get(1)?, agent: r.get(2)?, ts: r.get(3)?, kind: r.get(4)?, text: r.get(5)?, ok: r.get(6)? })
        })
        .and_then(|it| it.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

// ---------- controles por execução (pausar / retomar / abortar) ----------

/// PID VIVO do processo da tarefa: o mapa `procs` (spawn desta sessão do app) ou, depois
/// de reiniciar o app (o mapa zera, mas o motor segue vivo via setsid), o lock `busy_pid`
/// do banco. Usado por iniciar/pausar/retomar/parar/abortar — antes só o parar tinha o fallback.
fn live_task_pid(state: &State<AppState>, task_id: &str) -> Option<i32> {
    let from_map = { state.procs.lock().unwrap_or_else(|e| e.into_inner()).get(task_id).copied() };
    if let Some(p) = from_map { if pid_alive(p) { return Some(p); } }
    busy_task_pid(state, task_id)
}
/// Só o LOCK do motor (task.busy_pid, gravado enquanto um turno roda e limpo ao fim):
/// é o que diz "tem um time trabalhando nesta worktree agora".
fn busy_task_pid(state: &State<AppState>, task_id: &str) -> Option<i32> {
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone(); // trava solta já aqui
    let path = db_path_now?;
    let conn = open(&path).ok()?;
    let bp: Option<i64> = conn
        .query_row("SELECT busy_pid FROM task WHERE id = ?1", params![task_id], |r| r.get::<_, Option<i64>>(0))
        .ok()
        .flatten();
    let bp = bp? as i32;
    if bp > 0 && pid_alive(bp) { Some(bp) } else { None }
}

/// Congela a árvore de processos do agente (SIGSTOP no grupo) e marca 'paused'.
#[tauri::command(async)]
fn pause_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    let pid = live_task_pid(&state, &task_id);
    match pid {
        Some(p) => {
            signal_group(p, procsig::STOP);
            set_task_status(&state, &task_id, "paused")
        }
        None => Err("tarefa não está em execução".to_string()),
    }
}

/// Retoma a árvore congelada (SIGCONT) e volta pra 'running' — o orquestrador
/// segue e atualiza o status conforme avança nas etapas.
#[tauri::command(async)]
fn resume_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    let pid = live_task_pid(&state, &task_id);
    match pid {
        Some(p) => {
            signal_group(p, procsig::CONT);
            set_task_status(&state, &task_id, "running")
        }
        None => Err("tarefa não está pausada".to_string()),
    }
}

/// PARA o turno atual do agente (ex.: no chat, pra intervir) sem "abortar" a
/// tarefa: mata o processo em execução e volta o status pra 'review', deixando a
/// worktree e os registros como estão — aí o humano manda uma nova mensagem.
#[tauri::command(async)]
fn stop_task(state: State<AppState>, task_id: String, keep_loop: Option<bool>) -> Result<(), String> {
    // parar = a pessoa interveio: o detector de loop zera — salvo a PAUSA AUTOMÁTICA do próprio detector (keep_loop),
    // que precisa deixar o aviso na tarefa pra pessoa saber por que parou
    if keep_loop != Some(true) { loop_clear_db(&state, &task_id); }
    // MODO TERMINAL: "■ parar" = Esc no CLI (interrompe o turno; a sessão segue aberta pra próxima mensagem)
    if term::is_terminal(&state, &task_id) && term::mgr().and_then(|m| m.live(&task_id)).is_some() {
        term::interrupt(&state, &task_id)?;
        return stop_task_status(&state, &task_id);
    }
    // App reiniciado perde o mapa de processos, mas o turno do MOTOR continua
    // vivo (setsid) — live_task_pid cai no lock busy_pid do banco.
    let pid = live_task_pid(&state, &task_id);
    if let Some(p) = pid {
        // ESPERA o turno morrer (≤ ~1,6s) antes de voltar: o "■ parar e enviar" do chat chama
        // talk_task logo em seguida, e o motor novo via o busy_pid do processo AINDA VIVO → a
        // mensagem ia pra fila de um turno que morria no SIGKILL sem drenar = presa pra sempre.
        // Roda numa thread do runtime (comando async), não na da janela.
        stop_and_wait(p, 1000);
        if let Ok(mut m) = state.procs.lock() {
            if m.get(&task_id) == Some(&p) {
                m.remove(&task_id);
            }
        }
    }
    // volta pra review (não 'aborted') pra poder continuar conversando — salvo tarefa já integrada/concluída
    stop_task_status(&state, &task_id)
}

/// DETECTOR DE LOOP (src/loop-detect.ts): o aviso ativo de cada tarefa ($.warn da linha em loop_state).
fn loop_warns(conn: &Connection) -> HashMap<String, serde_json::Value> {
    let mut out = HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT task_id, json_extract(json,'$.warn') FROM loop_state WHERE json_valid(json) AND json_type(json,'$.warn')='object'") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (id, w) in rows.flatten() { if let Ok(v) = serde_json::from_str::<serde_json::Value>(&w) { out.insert(id, v); } }
        }
    }
    out
}
/// Apaga a janela e o aviso da tarefa (dispensar, parar, interromper). Banco antigo sem a tabela: nada a fazer.
fn loop_clear_row(conn: &Connection, task_id: &str) {
    let _ = conn.execute("DELETE FROM loop_state WHERE task_id=?1", params![task_id]);
}
fn loop_clear_db(state: &State<AppState>, task_id: &str) {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(p) = path {
        if let Ok(conn) = Connection::open_with_flags(&p, OpenFlags::SQLITE_OPEN_READ_WRITE) {
            let _ = conn.busy_timeout(std::time::Duration::from_millis(3000));
            loop_clear_row(&conn, task_id);
        }
    }
}
/// "Dispensar" o aviso de loop (70-loop.js) — a tabela é do motor; o spec nem é tocado.
#[tauri::command(async)]
fn loop_clear(state: State<AppState>, task_id: String) -> Result<(), String> { loop_clear_db(&state, &task_id); Ok(()) }
#[cfg(test)]
mod loop_warn_tests {
    use super::*;
    #[test]
    fn aviso_de_loop_vem_da_tabela_e_some_ao_limpar() {
        let c = Connection::open_in_memory().unwrap();
        assert!(loop_warns(&c).is_empty(), "banco antigo sem a tabela: nada (sem erro)");
        loop_clear_row(&c, "t1");
        c.execute_batch(r#"CREATE TABLE loop_state (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, updated_at INTEGER NOT NULL);
          INSERT INTO loop_state VALUES ('t1','{"w":{},"warn":{"kind":"erro","n":3,"what":"`npm test` falhou 3×","at":5}}',1),
            ('t2','{"w":{},"warn":null}',1),('t3','não é json',1);"#).unwrap();
        let w = loop_warns(&c);
        assert_eq!(w.len(), 1, "só quem tem aviso ativo");
        assert_eq!(w["t1"]["n"], 3);
        loop_clear_row(&c, "t1");
        assert!(loop_warns(&c).is_empty());
    }
}

/// "■ parar" só INTERROMPE a IA: tarefa já integrada/concluída (merged/done/cancelled/aborted, ou encerrada à mão com
/// flag='closed') que voltou a conversar continua como estava — antes voltava pra 'review' e saía de Concluídas.
/// As outras voltam pra 'review' (dá pra continuar conversando). Devolve se o status mudou.
fn stop_set_review(conn: &Connection, task_id: &str) -> Result<bool, String> {
    let flag = if task_has_col_raw(conn, "flag") { " AND (flag IS NULL OR flag!='closed')" } else { "" };
    let sql = format!("UPDATE task SET status='review' WHERE id=?1 AND status NOT IN ('merged','done','cancelled','aborted'){}", flag);
    conn.execute(&sql, params![task_id]).map(|n| n > 0).map_err(|e| e.to_string())
}
fn stop_task_status(state: &State<AppState>, task_id: &str) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    stop_set_review(&conn, task_id).map(|_| ())
}
#[cfg(test)]
mod stop_task_status_tests {
    use super::*;
    fn st(c: &Connection, id: &str) -> String { c.query_row("SELECT status FROM task WHERE id=?1", params![id], |r| r.get(0)).unwrap() }
    #[test]
    fn parar_tarefa_integrada_nao_muda_o_status() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, status TEXT, flag TEXT);
          INSERT INTO task VALUES ('m','merged',NULL),('d','done',NULL),('x','cancelled',NULL),('a','aborted',NULL),('c','review','closed'),('r','running',NULL),('t','thinking',NULL),('e','error',NULL);").unwrap();
        for id in ["m", "d", "x", "a", "c"] { assert!(!stop_set_review(&c, id).unwrap(), "{id}: integrada/concluída não muda"); }
        assert_eq!(st(&c, "a"), "aborted");
        assert_eq!(st(&c, "m"), "merged"); assert_eq!(st(&c, "d"), "done"); assert_eq!(st(&c, "x"), "cancelled"); assert_eq!(st(&c, "c"), "review");
        for id in ["r", "t", "e"] { assert!(stop_set_review(&c, id).unwrap(), "{id}: em andamento volta pra review"); assert_eq!(st(&c, id), "review"); }
    }
    #[test]
    fn banco_antigo_sem_coluna_flag_continua_funcionando() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, status TEXT); INSERT INTO task VALUES ('m','merged'),('r','running');").unwrap();
        assert!(!stop_set_review(&c, "m").unwrap()); assert_eq!(st(&c, "m"), "merged");
        assert!(stop_set_review(&c, "r").unwrap()); assert_eq!(st(&c, "r"), "review");
    }
}

/// CONT + TERM no grupo, espera até `grace_ms` o processo sair; senão KILL e mais um respiro curto.
/// Devolve se o processo morreu.
fn stop_and_wait(p: i32, grace_ms: u64) -> bool {
    signal_group(p, procsig::CONT);
    signal_group(p, procsig::TERM);
    let step = std::time::Duration::from_millis(50);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_millis(grace_ms) {
        if !pid_alive(p) { return true; }
        std::thread::sleep(step);
    }
    signal_group(p, procsig::KILL);
    let t1 = std::time::Instant::now();
    while t1.elapsed() < std::time::Duration::from_millis(600) {
        if !pid_alive(p) { return true; }
        std::thread::sleep(step);
    }
    !pid_alive(p)
}

/// Aborta a tarefa: mata a árvore de processos (SIGCONT p/ destravar + SIGTERM,
/// e SIGKILL após um respiro), marca 'aborted' e libera os claims de arquivo
/// pra não travar outros agentes. A worktree é preservada pra inspeção.
#[tauri::command(async)]
fn abort_task(state: State<AppState>, task_id: String) -> Result<(), String> {
    loop_clear_db(&state, &task_id);
    term::kill_task(&task_id); // terminal da tarefa (grupo inteiro)
    let pid = live_task_pid(&state, &task_id);
    if let Some(p) = pid {
        signal_group(p, procsig::CONT); // caso esteja pausado, destrava pra poder morrer
        signal_group(p, procsig::TERM);
        let procs = state.procs.clone();
        let tid = task_id.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            signal_group(p, procsig::KILL);
            if let Ok(mut m) = procs.lock() {
                if m.get(&tid) == Some(&p) {
                    m.remove(&tid);
                }
            }
        });
    }
    set_task_status(&state, &task_id, "aborted")?;
    // libera claims de arquivo + perguntas pendentes desta tarefa (best-effort)
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(path) = db_path_now {
        if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
            let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
            let _ = conn.execute("DELETE FROM claim WHERE task_id=?1", params![task_id]);
            let _ = conn.execute("DELETE FROM pending WHERE task_id=?1", params![task_id]);
        }
    }
    Ok(())
}

// ---------- assistente de IA para montar a spec da tarefa ----------
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AiChat {
    text: String,
    session_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DailyTask {
    id: String,
    title: String,
    status: String,
    branch: String,
    edits: i64,
    cmds: i64,
    asks: i64,
    usd: f64,
    tok: i64,
    notes: Vec<String>,
}

/// Digest do DIA: o que cada tarefa produziu na janela [from_ms, to_ms) —
/// base da visão de daily do dev.
#[tauri::command(async)]
fn daily_digest(state: State<AppState>, from_ms: i64, to_ms: i64) -> Result<Vec<DailyTask>, String> {
    let dbpath = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&dbpath)?;
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, t.status, t.branch,
               SUM(CASE WHEN e.type IN ('edit','write') THEN 1 ELSE 0 END),
               SUM(CASE WHEN e.type='bash' THEN 1 ELSE 0 END),
               SUM(CASE WHEN e.text LIKE 'perguntou ao humano%' OR e.text LIKE '❓%' THEN 1 ELSE 0 END)
             FROM event e JOIN task t ON t.id=e.task_id
             WHERE e.ts>=?1 AND e.ts<?2
             GROUP BY t.id ORDER BY MAX(e.ts) DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![from_ms, to_ms], |r| {
            Ok(DailyTask {
                id: r.get(0)?, title: r.get(1)?, status: r.get(2)?, branch: r.get(3)?,
                edits: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                cmds: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                asks: r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                usd: 0.0, tok: 0, notes: vec![],
            })
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for mut t in rows {
        if let Ok((u, k)) = conn.query_row(
            "SELECT COALESCE(SUM(usd),0), COALESCE(SUM(in_tok+out_tok),0) FROM cost WHERE task_id=?1 AND created_at>=?2 AND created_at<?3",
            params![t.id, from_ms, to_ms],
            |r| Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?)),
        ) {
            t.usd = u;
            t.tok = k;
        }
        // marcos do dia: status/notes relevantes (curtos, sem stream)
        if let Ok(mut ns) = conn.prepare(
            "SELECT text FROM event WHERE task_id=?1 AND ts>=?2 AND ts<?3 AND type IN ('status','note') AND text NOT LIKE '⏳%' AND text NOT LIKE 'Na fila (%' AND text NOT LIKE 'Limite de uso%' AND text NOT LIKE '▶%' ORDER BY id",
        ) {
            if let Ok(it) = ns.query_map(params![t.id, from_ms, to_ms], |r| r.get::<_, String>(0)) {
                let mut v: Vec<String> = it.flatten().map(|s| s.chars().take(160).collect()).collect();
                if v.len() > 6 {
                    let tail = v.split_off(v.len() - 3);
                    v.truncate(3);
                    v.extend(tail);
                }
                t.notes = v;
            }
        }
        out.push(t);
    }
    Ok(out)
}

/// Resumo do dia em bullets, pronto pra colar na daily (Haiku).
#[tauri::command(async)]
fn ai_daily(state: State<AppState>, text: String) -> Result<String, String> {
    let ctx: String = text.chars().take(6000).collect();
    let prompt = format!(
        "Você escreve o update de DAILY de um dev, em português, a partir do log abaixo (tarefas tocadas, commits, marcos, custo). Formato: bullets curtos '- ' agrupados em 'Feito:' e 'Em andamento:' (e 'Bloqueios:' só se houver pergunta pendente). Direto, específico, sem enfeite, sem custo/token. Máx 8 bullets.\n\n{ctx}"
    );
    ai_once::ai_once_as("relatorios", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: None, secs: 180 })
}

/// RELATÓRIO técnico do dia (markdown completo): o quê, por quê, arquitetura, como validar.
#[tauri::command(async)]
fn ai_daily_report(state: State<AppState>, text: String, date: String) -> Result<String, String> {
    let ctx: String = text.chars().take(14000).collect();
    let prompt = format!(
        "Você escreve um RELATÓRIO EXECUTIVO do dia de engenharia PARA A DIRETORIA, em português (pt-BR), tom profissional e objetivo — foco em RESULTADO e IMPACTO no produto/negócio, não na mecânica interna. Saída SOMENTE em Markdown bem formatado, começando com `# Relatório do dia — {date}`.\n\n\
         Estrutura:\n\
         1) RESUMO EXECUTIVO (2 a 4 frases): o que avançou no produto hoje e o valor pro usuário/negócio.\n\
         2) Uma seção `## <tema da entrega>` por frente relevante (AGRUPE entregas relacionadas num tema só), cada uma com:\n\
         - **Entrega:** o que passou a funcionar ou melhorou, em termos de PRODUTO (não de código).\n\
         - **Impacto:** por que importa pro usuário/negócio.\n\
         - **Nota técnica:** só se houve mudança de arquitetura relevante — descreva em linguagem acessível (1-2 frases). OMITA a linha inteira se não houver.\n\
         3) Se houver riscos ou pontos que precisam de decisão de NEGÓCIO, uma seção final `## Pontos de atenção` (profissional, sem jargão de processo).\n\n\
         PROIBIDO mencionar (não cite NADA disso): nomes de branch, hashes de commit, caminhos de arquivo internos (.cardume etc.), status internos de execução (timeout, erro de pipeline, rework, 'em review', 'merged'), perguntas feitas ao time durante a execução, custos/tokens, e a frase 'não especificado no log'. Se um dado não estiver claro, simplesmente NÃO comente — NUNCA escreva que faltou informação. Escreva com confiança e clareza, como um líder de produto reportando à diretoria.\n\n{ctx}"
    );
    ai_once::ai_once_as("relatorios", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: Some("claude-sonnet-5"), claude_extra: &[], cwd: None, secs: 600 })
}

/// Relatório por DEMANDA (o que foi feito e por quê) ou por PERÍODO (várias entregas),
/// escrito pela IA a partir dos fatos que o app já guarda (spec, provas, commits, PR).
#[tauri::command(async)]
fn ai_task_report(state: State<AppState>, text: String, kind: String, label: String) -> Result<String, String> {
    let ctx: String = text.chars().take(16000).collect();
    let prompt = if kind == "periodo" {
        format!(
            "Você escreve um RELATÓRIO DE ENTREGAS do período para a liderança, em português (pt-BR), tom profissional e objetivo — foco em RESULTADO e IMPACTO no produto/negócio. Saída SOMENTE em Markdown bem formatado, começando com `# Relatório de entregas — {label}`.\n\n\
             Estrutura: 1) RESUMO EXECUTIVO (2 a 4 frases). 2) Uma seção `## <nome da demanda>` por entrega, cada uma com **Entrega:** (o que passou a funcionar, em termos de produto), **Por quê:** (motivação/contexto), **Validação:** (o que foi comprovado — testes, prints, revisão) e, só quando houver decisão técnica relevante, **Nota técnica:** em linguagem acessível. 3) `## Pontos de atenção` só se houver pendências ou riscos.\n\n\
             PROIBIDO citar hashes de commit, caminhos internos (.cardume etc.), status internos de execução, custos/tokens ou a frase 'não especificado'. Se um dado não estiver claro, não comente. Escreva com confiança, como um líder de produto.\n\n{ctx}"
        )
    } else {
        format!(
            "Você escreve o RELATÓRIO DE UMA ENTREGA de engenharia, em português (pt-BR), para o time e a liderança lerem: claro, objetivo, sem jargão de processo. Saída SOMENTE em Markdown bem formatado, começando com `# {label}`.\n\n\
             Estrutura obrigatória:\n\
             `## Resumo` — 2 a 3 frases: o que foi entregue e o valor pro usuário/negócio.\n\
             `## O que foi feito` — lista do que passou a funcionar ou mudou, em termos de PRODUTO; cite o PR quando houver (número e link).\n\
             `## Por quê` — o contexto e a motivação da demanda (use o objetivo e os requisitos).\n\
             `## Como foi feito` — as decisões técnicas relevantes em linguagem acessível (arquitetura, integrações, trade-offs). Sem caminhos internos nem hashes.\n\
             `## Validação` — o que foi comprovado: requisitos provados (com a evidência citada pelo nome do arquivo de prova/teste), testes rodados, revisão e como testar.\n\
             `## Pendências` — SÓ se houver requisitos não provados, comentários abertos no PR ou próximos passos; senão omita a seção.\n\n\
             PROIBIDO: hashes de commit, caminhos internos (.cardume etc.), status internos de execução (timeout, rework, 'em review'), custos/tokens, e frases como 'não informado'. Se um dado faltar, não comente.\n\n{ctx}"
        )
    };
    ai_once::ai_once_as("relatorios", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: Some("claude-sonnet-5"), claude_extra: &[], cwd: None, secs: 600 })
}

/// Grava um artefato GERADO PELO APP (ex.: relatório da entrega) na pasta coletada
/// do repo (.cardume/artifacts/<task-id>/) — aparece na lista de artefatos e persiste após o merge.
#[tauri::command(async)]
fn write_artifact(state: State<AppState>, task_id: String, name: String, content: String) -> Result<String, String> {
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.trim().is_empty() {
        return Err("nome de artefato inválido".into());
    }
    let repo = repo_of(&state)?;
    let dir = repo.join(".cardume").join("artifacts").join(&task_id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(name.trim());
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    Ok(p.display().to_string())
}

/// Troca o modelo (versão do Claude, id do gateway…) de uma demanda JÁ criada: atualiza
/// task.model, roles_json e o spec_json (é dele que o motor lê o modelo de cada papel).
/// Vale a partir do PRÓXIMO turno (talk/rework/retomada) — o turno em andamento termina no modelo atual.
#[tauri::command(async)]
fn set_task_model(state: State<AppState>, task_id: String, model: String) -> Result<(), String> {
    let m = model.trim().to_string();
    if m.len() > 80 || m.chars().any(|c| !(c.is_ascii_alphanumeric() || "-_.:/".contains(c))) {
        return Err("id de modelo inválido".into());
    }
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open(&db).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(5000));
    let (roles_json, spec_json): (String, String) = conn
        .query_row("SELECT roles_json, spec_json FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    let set_model = |v: &mut serde_json::Value| {
        if let Some(o) = v.as_object_mut() {
            if m.is_empty() { o.remove("model"); } else { o.insert("model".into(), serde_json::Value::String(m.clone())); }
        }
    };
    let mut roles: serde_json::Value = serde_json::from_str(&roles_json).unwrap_or(serde_json::Value::Array(vec![]));
    if let Some(arr) = roles.as_array_mut() { for r in arr.iter_mut() { set_model(r); } }
    let mut spec: serde_json::Value = serde_json::from_str(&spec_json).unwrap_or(serde_json::json!({}));
    set_model(&mut spec);
    if let Some(arr) = spec.get_mut("roles").and_then(|r| r.as_array_mut()) { for r in arr.iter_mut() { set_model(r); } }
    let model_col: Option<String> = if m.is_empty() { None } else { Some(m.clone()) };
    conn.execute(
        "UPDATE task SET model=?1, roles_json=?2, spec_json=?3 WHERE id=?4",
        params![model_col, roles.to_string(), spec.to_string(), task_id],
    ).map_err(|e| e.to_string())?;
    let _ = conn.execute(
        "INSERT INTO event (task_id, agent, ts, type, text, ok) VALUES (?1, 'Sistema', ?2, 'note', ?3, 1)",
        params![task_id, now_ms(), format!("modelo trocado para {} — vale a partir do próximo turno", if m.is_empty() { "o padrão da assinatura".to_string() } else { m.clone() })],
    );
    Ok(())
}

// ---------- Orquestrador: um agente lê o problema inteiro e abre uma tarefa por fase ----------

/// Pede ao orquestrador (claude headless, só leitura no repo) um PLANO em JSON:
/// fases com objetivos verificáveis, dependências e autonomia. Nada é criado aqui.
#[tauri::command(async)]
fn ai_orchestrate(state: State<AppState>, briefing: String, model: Option<String>, req_id: Option<String>) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let sys = "Você é o ORQUESTRADOR do Starfork. O usuário descreve um problema inteiro; você o quebra em FASES e cada fase vira uma tarefa real com branch e worktree próprias, executada por um subagente. Você NUNCA escreve código — só planeja. Pode explorar o repositório (Read, Grep, Glob) antes de responder pra citar arquivos, serviços e testes REAIS. Responda SOMENTE com um bloco de código ```json no formato {\"title\":\"nome curto do plano\",\"summary\":\"1-2 frases explicando o plano\",\"phases\":[{\"key\":\"n1\",\"name\":\"nome curto da fase\",\"kind\":\"invest|design|build|review\",\"agent\":\"Investigador|Designer|Coder|Revisor\",\"objective\":\"o que essa fase entrega, em 1-3 frases\",\"objectives\":[\"critério verificável 1\",\"critério 2\"],\"autonomy\":\"ask|free\",\"dependsOn\":[\"n0\"]}]}. Regras: 2 a 6 fases; keys n1..n6; kind invest = investigação sem mexer em código (gera INVESTIGATION.md com evidência), design = proposta/desenho (DESIGN.md), build = implementação com testes e prova, review = revisar e provar a implementação de outra fase. INTEGRAÇÃO: sempre que houver 2 ou mais fases build, a ÚLTIMA fase do plano deve ser uma review que dependa de TODAS as fases build — ela recebe uma branch criada a partir da main com o merge de todas as branches de build, testa tudo junto (suite + UI real) e é dela que sai o Pull Request final; as fases build NÃO abrem PR próprio. Com uma única fase build, a review final é opcional. Cada fase tem 2 a 5 objetivos VERIFICÁVEIS (algo que dá pra provar com print, teste ou arquivo). dependsOn lista as fases que precisam PROVAR o resultado antes desta começar; fases sem dependência rodam em paralelo — use paralelismo quando os escopos são disjuntos. autonomy \"ask\" quando a fase toma decisão que é do usuário (ex.: escolher a correção), \"free\" quando pode seguir sozinha. Nada de texto fora do bloco json.";
    // memória do projeto (índice + notas relevantes ao briefing): o orquestrador não começa do zero
    let sys = memoria::with_memory(sys, &repo, &briefing);
    // chave por pedido (req_id do front): duas abas "Dividir" montando plano ao mesmo tempo, o parar de uma não derruba a
    // outra; sem req_id, uma chave ÚNICA (antes todas caíam em "orq-plan:" e se derrubavam)
    let key = orq_plan_key(req_id);
    let eng = ai_once::chat_engine()?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("orquestrador", eng, &sys, &briefing, &None, &repo, ORQ_PLAN_SECS, ChatStop::Key(&key), "ORQ_PLAN_STOPPED", &|_| {}).map(|c| c.text);
    }
    let tag = usage_ledger::Tag::new("orquestrador", &repo, &model, &None); // livro de uso
    let claude = claude_bin();
    let mut args: Vec<String> = vec![
        "-p".to_string(),
        briefing,
        "--output-format".to_string(),
        "json".to_string(),
        "--append-system-prompt".to_string(),
        sys,
        "--allowedTools".to_string(),
        "Read,Grep,Glob".to_string(),
    ];
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
        args.push("--model".to_string());
        args.push(m);
    }
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude);
    cmd.args(&args).current_dir(&repo);
    // parável (orq_plan_stop → ORQ_PLAN_STOPPED): antes eram até 5 min de "montando o plano" sem saída
    let started = std::time::Instant::now();
    let out = output_stoppable_keyed(cmd, ORQ_PLAN_SECS, &key, "ORQ_PLAN_STOPPED")?;
    usage_ledger::record_claude_output(&tag, &out, started);
    let v = claude_json(&out)?;
    Ok(v["result"].as_str().unwrap_or("").to_string())
}
fn orq_plan_key(req_id: Option<String>) -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    match req_id.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()) {
        Some(r) => format!("orq-plan:{r}"),
        None => format!("orq-plan:~anon-{}-{}", now_ms(), SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)),
    }
}
/// Prazo do ai_orchestrate — o front mostra o mesmo número (ORQ_PLAN_SECS em 34-orquestrador.js).
const ORQ_PLAN_SECS: u64 = 300;
/// PARA o orquestrador montando o plano do pedido `req_id` (ai_orchestrate → ORQ_PLAN_STOPPED).
#[tauri::command(async)]
fn orq_plan_stop(req_id: String) -> Result<bool, String> { Ok(stop_keyed(&format!("orq-plan:{req_id}"))) }

fn orch_dir(repo: &PathBuf) -> PathBuf {
    let d = repo.join(".cardume").join("orchestrations");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn orch_ok_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Salva/atualiza o plano (JSON inteiro) em .cardume/orchestrations/<id>.json
#[tauri::command(async)]
fn orch_save(state: State<AppState>, id: String, data: serde_json::Value, repo: Option<String>) -> Result<(), String> {
    if !orch_ok_id(&id) { return Err("id inválido".into()); }
    let repo = repo_or(&state, repo)?;
    let s = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    std::fs::write(orch_dir(&repo).join(format!("{id}.json")), s).map_err(|e| e.to_string())
}

/// Planos de TODOS os projetos conhecidos (ativo primeiro). Cada plano sai com `repo`
/// preenchido (o dele, ou a pasta de onde foi lido) — o plano é preso ao repo, então
/// trocar o projeto ativo não pode "sumir" com ele da Central.
#[tauri::command(async)]
fn orch_list(state: State<AppState>) -> Vec<serde_json::Value> {
    let active = repo_of(&state).ok();
    let mut repos: Vec<PathBuf> = vec![];
    if let Some(a) = &active { repos.push(a.clone()); }
    for p in visible_project_list() {
        let pb = PathBuf::from(&p);
        if !repos.contains(&pb) && pb.is_dir() { repos.push(pb); }
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<serde_json::Value> = vec![];
    for repo in repos {
        // só o ativo cria a pasta; nos outros apenas lê (sem efeito colateral)
        let dir = if Some(&repo) == active.as_ref() { orch_dir(&repo) } else { repo.join(".cardume").join("orchestrations") };
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().map(|x| x == "json").unwrap_or(false) { continue; }
            let Ok(txt) = std::fs::read_to_string(&p) else { continue };
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue };
            let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if id.is_empty() || !seen.insert(id) { continue; }
            if v.get("repo").and_then(|x| x.as_str()).map(|x| x.trim().is_empty()).unwrap_or(true) {
                v["repo"] = serde_json::Value::String(repo.display().to_string());
            }
            out.push(v);
        }
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.get("createdAt").and_then(|x| x.as_i64()).unwrap_or(0)));
    out
}

#[tauri::command(async)]
fn orch_delete(state: State<AppState>, id: String, repo: Option<String>) -> Result<(), String> {
    if !orch_ok_id(&id) { return Err("id inválido".into()); }
    let repo = repo_or(&state, repo)?;
    let p = orch_dir(&repo).join(format!("{id}.json"));
    if p.exists() { std::fs::remove_file(p).map_err(|e| e.to_string())?; }
    Ok(())
}

/// Funde chaves no spec_json da tarefa (ex.: orchestration, dependsOn) e,
/// se vier `base`, troca a branch base da worktree (fase que parte da anterior).
#[tauri::command(async)]
fn patch_task_spec(state: State<AppState>, task_id: String, patch: serde_json::Value, base: Option<String>) -> Result<(), String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open(&db).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(5000));
    let spec_json: String = conn
        .query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut spec: serde_json::Value = serde_json::from_str(&spec_json).unwrap_or(serde_json::json!({}));
    if let (Some(o), Some(p)) = (spec.as_object_mut(), patch.as_object()) {
        for (k, v) in p { o.insert(k.clone(), v.clone()); }
    }
    if let Some(b) = &base {
        if let Some(o) = spec.as_object_mut() { o.insert("base".into(), serde_json::Value::String(b.clone())); }
        conn.execute("UPDATE task SET base=?1 WHERE id=?2", params![b, task_id]).map_err(|e| e.to_string())?;
    }
    conn.execute("UPDATE task SET spec_json=?1 WHERE id=?2", params![spec.to_string(), task_id]).map_err(|e| e.to_string())?;
    Ok(())
}

/// Fase de INTEGRAÇÃO do orquestrador (a revisão final): a worktree nasce da base
/// (main) e aqui recebe o merge de TODAS as branches das fases de build — assim o
/// revisor testa tudo junto e o PR sai desta branch, com os merges. Cada merge é
/// `--no-ff` (fica visível no histórico). Conflito NÃO aborta: fica na worktree e
/// o agente resolve (a resposta lista o que conflitou).
#[tauri::command(async)]
fn orch_integrate(state: State<AppState>, task_id: String, branches: Vec<String>) -> Result<serde_json::Value, String> {
    let (wt, base) = task_wt_base(&state, &task_id)?;
    if !wt.is_dir() { return Err("worktree da fase de integração não existe".into()); }
    let wts = wt.display().to_string();
    // alinha com a ponta da base antes (só se a worktree ainda não tem nada próprio)
    let ahead = Command::new("git").args(["-C", &wts, "rev-list", "--count", &format!("{base}..HEAD")]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i64>().unwrap_or(1)).unwrap_or(1);
    if ahead == 0 && !base.is_empty() {
        let _ = Command::new("git").args(["-C", &wts, "reset", "--hard", &base]).output();
    }
    let mut merged: Vec<String> = vec![];
    let mut conflicts: Vec<String> = vec![];
    let mut skipped: Vec<String> = vec![];
    for b in branches.iter().filter(|b| !b.trim().is_empty()) {
        // já contida? (re-execução / branch vazia)
        let contained = Command::new("git").args(["-C", &wts, "merge-base", "--is-ancestor", b, "HEAD"]).output()
            .map(|o| o.status.success()).unwrap_or(false);
        if contained { skipped.push(b.clone()); continue; }
        let out = Command::new("git").args(["-C", &wts, "merge", "--no-ff", "--no-edit", "-m", &format!("merge: integra {b} (orquestrador)"), b]).output().map_err(|e| e.to_string())?;
        if out.status.success() { merged.push(b.clone()); continue; }
        let unmerged = Command::new("git").args(["-C", &wts, "diff", "--name-only", "--diff-filter=U"]).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        if unmerged.is_empty() {
            // falhou por outro motivo (branch inexistente etc.) — segue com as outras
            skipped.push(format!("{b} ({})", String::from_utf8_lossy(&out.stderr).trim().lines().next().unwrap_or("falha")));
            let _ = Command::new("git").args(["-C", &wts, "merge", "--abort"]).output();
            continue;
        }
        conflicts.push(format!("{b}: {}", unmerged.replace('\n', ", ")));
        break; // o agente resolve este conflito e faz os merges restantes
    }
    let remaining: Vec<String> = branches.iter().filter(|b| !merged.contains(b) && !skipped.iter().any(|s| s.starts_with(b.as_str())) && !conflicts.iter().any(|c| c.starts_with(&format!("{b}:")))).cloned().collect();
    Ok(serde_json::json!({ "merged": merged, "conflicts": conflicts, "skipped": skipped, "remaining": remaining }))
}

/// Antes de uma fase dependente começar: alinha a worktree (ainda sem commits
/// próprios) com a ponta atual da branch base — a fase anterior commitou depois
/// que a worktree foi criada. Best-effort; nunca descarta trabalho da própria fase.
#[tauri::command(async)]
fn orch_sync_base(state: State<AppState>, task_id: String) -> Result<String, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open(&db).map_err(|e| e.to_string())?;
    let (wt, base): (String, String) = conn
        .query_row("SELECT worktree, base FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    if wt.is_empty() || base.is_empty() || !PathBuf::from(&wt).is_dir() { return Ok("sem worktree".into()); }
    let ahead = Command::new("git").args(["-C", &wt, "rev-list", "--count", &format!("{base}..HEAD")]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i64>().unwrap_or(1)).unwrap_or(1);
    if ahead > 0 { return Ok(format!("worktree já tem {ahead} commit(s) próprios — mantida")); }
    let dirty = Command::new("git").args(["-C", &wt, "status", "--porcelain"]).output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty()).unwrap_or(true);
    if dirty { return Ok("worktree com alterações locais — mantida".into()); }
    let out = Command::new("git").args(["-C", &wt, "reset", "--hard", &base]).output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(String::from_utf8_lossy(&out.stderr).trim().to_string()); }
    Ok(format!("worktree alinhada com {base}"))
}

/// Google Chrome (ou similar) pra gerar PDF via headless.
fn chrome_bin() -> Option<String> {
    // caminhos absolutos conhecidos (macOS .app + instalações comuns de Linux)
    for p in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ] {
        if std::path::Path::new(p).is_file() { return Some(p.to_string()); }
    }
    // no Linux o binário costuma vir por pacote/symlink — resolve pelo PATH
    for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"] {
        if let Ok(o) = Command::new("which").arg(name).output() {
            if o.status.success() {
                let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !path.is_empty() && std::path::Path::new(&path).is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

/// Salva um documento (.md) em ~/Documents/Constellation/ e revela no Finder.
#[tauri::command(async)]
fn save_doc(name: String, content: String) -> Result<String, String> {
    let dir = PathBuf::from(home_dir_s()).join("Documents").join("Constellation");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-'|'_'|'.'|' ') { c } else { '-' }).collect();
    let p = dir.join(safe.trim());
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    let _ = os_reveal(&p);
    Ok(p.display().to_string())
}

/// Gera um PDF a partir de HTML (headless Chrome), salva em ~/Documents/Constellation/ e abre.
#[tauri::command(async)]
fn html_to_pdf(html: String, name: String) -> Result<String, String> {
    let chrome = chrome_bin().ok_or("Google Chrome não encontrado — instale o Chrome pra gerar PDF")?;
    let dir = PathBuf::from(home_dir_s()).join("Documents").join("Constellation");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-'|'_'|'.') { c } else { '-' }).collect();
    let html_path = dir.join(format!("{safe}.html"));
    let pdf_path = dir.join(format!("{safe}.pdf"));
    std::fs::write(&html_path, &html).map_err(|e| e.to_string())?;
    let out = Command::new(&chrome)
        .args([
            "--headless=new", "--disable-gpu", "--no-pdf-header-footer", "--no-sandbox",
            &format!("--print-to-pdf={}", pdf_path.display()),
            &format!("file://{}", html_path.display()),
        ])
        .output()
        .map_err(|e| format!("falha ao rodar o Chrome: {e}"))?;
    if !pdf_path.is_file() {
        return Err(format!("Chrome não gerou o PDF: {}", String::from_utf8_lossy(&out.stderr).chars().take(300).collect::<String>()));
    }
    let _ = std::fs::remove_file(&html_path);
    let _ = os_open(pdf_path.as_os_str()); // abre no leitor de PDF padrão (Preview no Mac)
    Ok(pdf_path.display().to_string())
}

/// Desdobra um trabalho grande em sub-tarefas (JSON) — pro fluxo de épico.
#[tauri::command(async)]
fn ai_decompose(state: State<AppState>, text: String, guide: Option<String>) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("sem contexto pra desdobrar".to_string());
    }
    let ctx: String = t.chars().take(6000).collect();
    // guia: SPEC.md do repo vence; senão o template da org/produto vindo do app
    let guide = repo_of(&state).ok()
        .and_then(|r| std::fs::read_to_string(PathBuf::from(r).join(".cardume").join("SPEC.md")).ok())
        .map(|s| s.chars().take(1500).collect::<String>())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| guide.filter(|s| !s.trim().is_empty()).map(|s| s.chars().take(1500).collect()))
        .map(|s| format!("\n\nGUIA DE SPEC DESTE TIME (siga ao escrever requisitos):\n{s}"))
        .unwrap_or_default();
    let prompt = format!(
        "Você é um tech lead quebrando um trabalho grande num ÉPICO com tarefas que AGENTES DE IA executarão (cada uma vira branch + worktree própria; tarefas sem dependência entre si rodam AO MESMO TEMPO). Com base no contexto, monte o envelope do épico e de 3 a 7 tarefas. Responda SOMENTE um objeto JSON válido, sem markdown, neste formato: {{\"epic\":\"nome curto do épico\",\"outcome\":\"1 frase: pra quem, o que muda e qual sinal mostra que funcionou\",\"requirements\":[{{\"id\":\"R1\",\"text\":\"requisito do épico, uma linha\"}}],\"doneWhen\":[\"checagem que uma PESSOA roda sem abrir nenhuma tarefa (3 a 6; cada uma falha hoje)\"],\"boundaries\":[\"o que NÃO muda com este épico\"],\"tasks\":[{{\"title\":\"verbo + objeto (máx 60 chars)\",\"objective\":\"2-4 frases: o que fazer, onde, e qual o entregável\",\"verify\":\"1 linha: como se prova que ESTA tarefa entregou\",\"covers\":[\"R1\"],\"after\":[],\"risk\":\"medium\",\"hitl\":false,\"boundaries\":[\"comportamento que ESTA tarefa não pode mudar\"],\"requirements\":[\"critério verificável (2 a 4, frases completas que alguém marca ✓/✗ testando)\"],\"owns\":\"pastas/arquivos que ela reivindica, separados por vírgula (deduza do contexto; vazio se não der)\"}}]}}. `after` são os ÍNDICES (0-based, na ordem de tasks) das irmãs que precisam estar PRONTAS antes desta; [] = pode começar já. `risk` é low, medium ou high; `hitl` true quando parte precisa de uma PESSOA. REGRAS: organize por VALOR pro usuário, nunca por camada técnica; a primeira tarefa é o TRACER BULLET; cada tarefa é STANDALONE (funciona sem as posteriores); nenhuma depende de posterior; `after` só com pré-requisitos REAIS e, como única exceção, pra serializar quem mexe nos MESMOS arquivos — tarefas sem `after` entre si têm `owns` DISJUNTOS (nunca o mesmo arquivo); cada `covers` cita ids de requirements e, juntas, as tarefas cobrem todos. NÃO devolva `wave`.{guide}\n\nCONTEXTO:\n{ctx}"
    );
    ai_once::ai_once_as("nova-tarefa", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: None, claude_extra: &[], cwd: None, secs: 600 })
}

/// COMANDO (89-comando.js): traduz o pedido da pessoa num PLANO (JSON) de ações do app. Sem ferramentas e sem ler o
/// repo — o estado vem inteiro no prompt —, pra responder em segundos. Quem valida e executa o plano é o front.
#[tauri::command(async)]
fn comando_plan(state: State<AppState>, prompt: String, system: Option<String>) -> Result<String, String> {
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
fn comando_log(line: String) -> Result<(), String> {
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
static PORTAVOZ_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
const PORTAVOZ_SYS: &str = "Você é o PORTA-VOZ desta tarefa no Starfork: o segundo agente dela. Outro agente (o executor) trabalha nesta mesma pasta, talvez agora mesmo. Você NÃO altera nada: só lê (arquivos; git status/log/diff/show/branch/ls-remote; e o GitHub pelo gh, só consulta: gh pr list/view/checks/diff/status e gh run list/view) e responde a quem coordena a tarefa, em português. A cada pergunta você recebe o que o app sabe (pedido, requisitos com prova, plano, últimos passos e falas do executor). Confira no código e no git antes de afirmar; quando perguntarem de PR ou de CI, consulte o GitHub (gh pr list --head <branch>, e também branches derivadas que o executor tenha criado; gh pr checks <número>) e dê o link; só afirme o que viu e diga quando não conseguiu conferir. Seja curto: Markdown, no máximo 12 linhas. Quando a pergunta for sobre estado ou prontidão, use: **Veredito** (uma frase) · **Feito** (com arquivos) · **Falta** (agrupe e conte) · **Impede a entrega**. Nas outras, responda direto.";
#[tauri::command(async)]
fn comando_portavoz_stop() -> Result<bool, String> { Ok(stop_slot(&PORTAVOZ_PID)) }
#[tauri::command(async)]
fn comando_portavoz(app: tauri::AppHandle, state: State<AppState>, task_id: String, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("comando_portavoz", comando_portavoz_inner(app, state, task_id, prompt, session_id, model))
}
fn comando_portavoz_inner(app: tauri::AppHandle, state: State<AppState>, task_id: String, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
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
static AGENTE_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
const COMANDO_MCP_JS: &str = include_str!("../comando-mcp.mjs");
fn comando_agente_dir() -> PathBuf { PathBuf::from(home_dir_s()).join(".constellation").join("comando-agente") }
/// A ponte da RODADA em curso (…/ponte/<rodada>). Cada resposta do agente tem a sua: pedido escrito por um agente de uma
/// rodada anterior (órfão) cai numa pasta que ninguém mais lê — nunca é executado como se fosse da rodada nova.
static PONTE_ATUAL: Mutex<Option<PathBuf>> = Mutex::new(None);
fn comando_ponte_raiz() -> PathBuf { comando_agente_dir().join("ponte") }
fn comando_ponte_dir() -> PathBuf { PONTE_ATUAL.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| comando_ponte_raiz().join("parada")) }
/// AGENTE ÓRFÃO (02/12, uso real): o app fechou no meio de uma resposta e o `claude` do Comando seguiu vivo por 28 min,
/// gastando IA e com um pedido pendurado na ponte. Antes de subir um agente novo (e quando o app abre), encerra qualquer
/// `claude` que ainda esteja rodando com a configuração do agente do Comando — só ele usa esse arquivo.
fn comando_mata_orfaos(agente: &Path) -> usize {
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
fn unsafe_kill_um(pid: i32) { let _ = Command::new("kill").args(["-9", &pid.to_string()]).output(); }
fn ponte_id_ok(id: &str) -> bool { !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') }
#[tauri::command(async)]
fn comando_agente_stop() -> Result<bool, String> { Ok(stop_slot(&AGENTE_PID)) }
#[tauri::command(async)]
fn comando_agente(app: tauri::AppHandle, prompt: String, system: String, acoes: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("comando_agente", comando_agente_inner(app, prompt, system, acoes, session_id, model))
}
fn comando_agente_inner(app: tauri::AppHandle, prompt: String, system: String, acoes: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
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
fn pendencias_arquivo() -> PathBuf { PathBuf::from(home_dir_s()).join(".constellation").join("pendencias.json") }
#[tauri::command(async)]
fn pendencias_ler() -> Vec<serde_json::Value> {
    std::fs::read_to_string(pendencias_arquivo()).ok().and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok()).unwrap_or_default()
}
#[tauri::command(async)]
fn pendencias_gravar(itens: Vec<serde_json::Value>) -> Result<usize, String> {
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
fn comando_anexos(paths: Vec<String>) -> Result<Vec<String>, String> {
    comando_anexos_em(&comando_agente_dir(), &paths)
}
fn comando_anexos_em(agente: &Path, paths: &[String]) -> Result<Vec<String>, String> {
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
struct PaginaFoto { png: String, html: String, navegador: String }
fn navegador_sem_janela() -> Option<(String, String)> {
    let cands: [(&str, &str); 5] = [
        ("Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), ("Edge", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        ("Brave", "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"), ("Chromium", "/Applications/Chromium.app/Contents/MacOS/Chromium"), ("Chrome", "/usr/bin/google-chrome"),
    ];
    if let Ok(p) = std::env::var("STARFORK_NAVEGADOR") { if PathBuf::from(&p).is_file() { return Some(("navegador".to_string(), p)); } }
    cands.iter().find(|(_, p)| PathBuf::from(p).is_file()).map(|(n, p)| (n.to_string(), p.to_string()))
}
fn roda_com_teto(mut cmd: Command, secs: u64) -> Result<Vec<u8>, String> {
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
fn fala_voz_do_say(lista: &str, pedida: &str) -> Option<String> {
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
fn comando_fala(texto: String, voz: String, ritmo: u32) -> Result<String, String> {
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
fn comando_pagina_foto(state: State<AppState>, task_id: String, url: String) -> Result<PaginaFoto, String> {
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
fn comando_ponte_ler() -> Result<Vec<serde_json::Value>, String> {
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
fn comando_ponte_responder(id: String, texto: String) -> Result<(), String> {
    if !ponte_id_ok(&id) { return Err("id inválido".to_string()); }
    let ponte = comando_ponte_dir();
    let tmp = ponte.join(format!("{id}.res.tmp")); let fin = ponte.join(format!("{id}.res.json"));
    std::fs::write(&tmp, serde_json::json!({ "texto": texto }).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &fin).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(ponte.join(format!("{id}.run.json")));
    Ok(())
}

/// Gera um título curto de tarefa a partir da descrição (Haiku — rápido/barato).
#[tauri::command(async)]
fn ai_title(state: State<AppState>, text: String) -> Result<String, String> {
    ai_title_in(&text, repo_of(&state).ok().as_deref())
}
/// Título da tarefa (sem State — dá pra testar/chamar direto). `project` = repo aberto (livro de uso).
fn ai_title_in(text: &str, project: Option<&Path>) -> Result<String, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("escreva a descrição primeiro".to_string());
    }
    let desc: String = t.chars().take(1500).collect();
    let prompt = format!(
        "Gere um TÍTULO curto (máximo 60 caracteres) em português para uma tarefa de desenvolvimento, no estilo de issue: verbo no infinitivo + objeto específico (ex.: \"Adicionar autocomplete nos filtros da home\"). Responda SOMENTE o título — sem aspas, sem ponto final, sem explicação.\n\nDescrição da tarefa:\n{desc}"
    );
    let s = ai_once::ai_once_as("titulo-branch", project, ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: None, secs: 180 })?;
    let title = s.trim().trim_matches('"').trim().chars().take(80).collect::<String>();
    if title.is_empty() {
        return Err("não veio título — tente de novo".to_string());
    }
    Ok(title)
}

/// Uma linha em português do que a IA está fazendo (tool_use do stream-json) — vai pro chat do planner.
pub(crate) fn tool_line(name: &str, input: &serde_json::Value) -> String {
    let n = name.to_ascii_lowercase();
    let s = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let short = |t: String, max: usize| -> String { let t = t.replace('\n', " "); if t.chars().count() > max { format!("{}…", t.chars().take(max).collect::<String>()) } else { t } };
    let rel = |p: String| -> String { p.rsplit('/').take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/") };
    if n == "read" || n == "read_file" { let p = s("file_path"); format!("lendo {}", rel(if p.is_empty() { s("path") } else { p })) } // dsh: `path`
    else if n == "grep" { let pat = short(s("pattern"), 60); let path = s("path"); if path.is_empty() { format!("procurando \"{pat}\"") } else { format!("procurando \"{pat}\" em {}", rel(path)) } }
    else if n == "glob" { format!("listando {}", short(s("pattern"), 60)) }
    else if n == "ls" { format!("listando {}", rel(s("path"))) }
    else if n == "bash" { format!("rodando {}", short(s("command"), 90)) }
    else if n.contains("task") { format!("subagente: {}", short(s("description"), 80)) }
    // web: Claude (WebFetch/WebSearch), Codex (websearch) e DeepSeek (web_search/web_fetch — com "_")
    else if n.replace('_', "").contains("webfetch") || n.replace('_', "").contains("websearch") { format!("consultando {}", short(if s("url").is_empty() { s("query") } else { s("url") }, 80)) }
    else { short(name.to_string(), 40) }
}

static PLANNER_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Onde o pid de um chat fica pro botão "parar": um slot por tela ou uma chave por pedido.
enum ChatStop<'a> {
    Slot(&'static std::sync::atomic::AtomicI32),
    Key(&'a str),
}
/// Uma rodada de chat num motor que NÃO é o Claude (Codex/DeepSeek/gateway, via ai_once::chat_turn): mesmas
/// instruções (`sys`), só-leitura no `cwd`, linhas de atividade em `activity`, parável como o Claude da tela.
#[allow(clippy::too_many_arguments)]
fn chat_other(source: &str, eng: ai_once::AiEngine, sys: &str, prompt: &str, session_id: &Option<String>, cwd: &Path, secs: u64, stop: ChatStop, marker: &str, activity: &dyn Fn(String)) -> Result<AiChat, String> {
    use std::sync::atomic::Ordering;
    let started = std::time::Instant::now();
    let stop_id = match &stop { ChatStop::Slot(s) => slot_stop_id(s), ChatStop::Key(k) => k.to_string() };
    let on_start = |pid: i32| match &stop { ChatStop::Slot(s) => s.store(pid, Ordering::SeqCst), ChatStop::Key(k) => keyed_set(k, pid) };
    let on_end = |pid: i32| match &stop { ChatStop::Slot(s) => { let _ = s.compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst); } ChatStop::Key(k) => keyed_clear(k, pid) };
    // parado = o *_stop tirou o MEU pid do slot/chave
    let stopped = |pid: i32| match &stop {
        ChatStop::Slot(s) => s.load(Ordering::SeqCst) != pid,
        ChatStop::Key(k) => KEYED_PIDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(*k).copied()) != Some(pid),
    };
    // "parar" pedido DEPOIS que esta rodada começou (mesmo sem processo vivo no momento — ex.: entre duas tentativas)
    let cancelled = || stop_requested_since(&stop_id, started);
    let t = ai_once::ChatTurn { sys, prompt, session_id: session_id.as_deref(), cwd, secs, web: false };
    let h = ai_once::ChatHooks { activity, on_start: &on_start, on_end: &on_end, stopped: &stopped, cancelled: &cancelled, stop_marker: marker };
    let r = ai_once::chat_turn(eng, &t, &h);
    ai_once::record_chat(source, eng, cwd, &r, started); // livro de uso (melhor-esforço)
    r.map(|o| AiChat { text: o.text, session_id: o.session_id })
}
/// Emite a linha de atividade da tela (planner-activity / project-chat-activity) — mesmo formato do stream do Claude.
fn emit_activity(app: &tauri::AppHandle, event: &str) -> impl Fn(String) {
    use tauri::Emitter;
    let (app, event) = (app.clone(), event.to_string());
    move |line: String| { let _ = app.emit(&event, serde_json::json!({ "line": line })); }
}
#[cfg(all(test, unix))]
mod chat_other_tests {
    use super::*;
    use crate::ai_once::tests::{fake_codex_chat, tmpdir, EnvGuard};
    use std::sync::atomic::Ordering;

    /// IA padrão Codex (falso, travando 30 s) num HOME temporário.
    fn setup(tag: &str) -> (std::sync::MutexGuard<'static, ()>, PathBuf, PathBuf, EnvGuard) {
        let lock = crate::ai_once::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = tmpdir(&format!("{tag}-home"));
        std::fs::create_dir_all(home.join(".constellation")).unwrap();
        std::fs::write(home.join(".constellation/settings.json"), r#"{"aiEngine":"codex"}"#).unwrap();
        let d = tmpdir(tag);
        let bin = fake_codex_chat(&d, "sleep");
        let g = EnvGuard::set(&[("HOME", home.display().to_string().as_str()), ("CARDUME_CODEX", bin.as_str()), ("CARDUME_CLAUDE", "/nao/existe/claude")]);
        crate::ai_once::clear_avail_cache();
        (lock, home, d, g)
    }
    fn wait_until(f: impl Fn() -> bool) { for _ in 0..200 { if f() { return; } std::thread::sleep(std::time::Duration::from_millis(25)); } panic!("não aconteceu a tempo"); }

    /// Livro de uso: uma rodada do planner no Codex grava `nova-tarefa`, codex, tokens (com o cache) e US$ estimado.
    #[test]
    fn chat_other_grava_a_rodada_no_livro() {
        let lock = crate::ai_once::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = tmpdir("chatother-livro-home");
        std::fs::create_dir_all(home.join(".constellation")).unwrap();
        std::fs::write(home.join(".constellation/settings.json"), r#"{"aiEngine":"codex"}"#).unwrap();
        let d = tmpdir("chatother-livro");
        let bin = fake_codex_chat(&d, "");
        let db = d.join("usage.sqlite");
        let _g = EnvGuard::set(&[("HOME", home.display().to_string().as_str()), ("CARDUME_CODEX", bin.as_str()), ("CARDUME_CLAUDE", "/nao/existe/claude"), ("CARDUME_USAGE_DB", db.display().to_string().as_str())]);
        crate::ai_once::clear_avail_cache();
        let r = chat_other("nova-tarefa", ai_once::AiEngine::Codex, "PLANNER", "oi", &None, &d, 60, ChatStop::Slot(&PLANNER_PID), "PLANNER_STOPPED", &|_| {});
        assert!(r.is_ok(), "{:?}", r.err());
        let rows = usage_ledger::ledger_rows(&db, 0, None, None).unwrap();
        assert_eq!(rows.len(), 1);
        let x = &rows[0];
        assert_eq!((x.source.as_str(), x.engine.as_str(), x.in_tok, x.out_tok, x.estimated, x.ok), ("nova-tarefa", "codex", 120, 30, true, true));
        assert_eq!(x.model.as_deref(), Some("gpt-5-codex"));
        assert!((x.usd - usage_ledger::estimate_usd("codex", "gpt-5-codex", 120, 0, 30)).abs() < 1e-12);
        assert_eq!(x.project.as_deref(), Some(usage_ledger::norm_project(&d.display().to_string()).as_str()));
        crate::ai_once::clear_avail_cache();
        drop(lock);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn chat_other_parar_pelo_slot_devolve_o_marcador_da_tela() {
        let (_l, home, d, _g) = setup("chatother-slot");
        let t0 = std::time::Instant::now();
        let r = std::thread::scope(|sc| {
            let h = sc.spawn(|| chat_other("outros", ai_once::AiEngine::Codex, "PLANNER", "oi", &None, &d, 60, ChatStop::Slot(&PLANNER_PID), "PLANNER_STOPPED", &|_| {}));
            wait_until(|| PLANNER_PID.load(Ordering::SeqCst) > 0);
            assert!(ai_chat_stop(), "o parar do planner acha o processo");
            h.join().unwrap()
        });
        assert_eq!(r.err().as_deref(), Some("PLANNER_STOPPED"));
        assert!(t0.elapsed() < std::time::Duration::from_secs(10));
        assert_eq!(PLANNER_PID.load(Ordering::SeqCst), 0);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn chat_other_parar_pela_chave_e_chave_unica_sem_req_id() {
        let (_l, home, d, _g) = setup("chatother-key");
        let key = orq_plan_key(Some("teste-chave".into()));
        assert_eq!(key, "orq-plan:teste-chave");
        assert_ne!(orq_plan_key(None), orq_plan_key(None), "sem req_id cada pedido tem a sua chave");
        let r = std::thread::scope(|sc| {
            let h = sc.spawn(|| chat_other("outros", ai_once::AiEngine::Codex, "ORQ", "plano", &None, &d, 60, ChatStop::Key(&key), "ORQ_PLAN_STOPPED", &|_| {}));
            wait_until(|| KEYED_PIDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(&key)));
            assert!(orq_plan_stop("teste-chave".into()).unwrap());
            h.join().unwrap()
        });
        assert_eq!(r.err().as_deref(), Some("ORQ_PLAN_STOPPED"));
        // "parar" já pedido antes da rodada nascer não vale pra rodada NOVA (só pras que já tinham começado)
        assert!(!stop_requested_since(&key, std::time::Instant::now()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// QUEM ESTÁ FALANDO (bug 14/10): o colega que assumiu a demanda manda "teste" e a IA tem que falar com ELE — o planner
/// tinha o nome do dono do time FIXO no prompt. Aqui: duas contas fictícias (Dora cria e grava memória do time; Pedro
/// está logado nesta máquina) e um codex FALSO que grava o prompt recebido (nunca a IA real).
#[cfg(all(test, unix))]
mod quem_chat_tests {
    use super::*;
    use crate::ai_once::tests::{fake_codex_chat, tmpdir, EnvGuard};

    fn note(repo: &Path, scope: &str, slug: &str, body: &str) {
        let d = if scope == "time" { memoria::brain_root(repo).join("time") } else { memoria::brain_root(repo) };
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{slug}.md")), body).unwrap();
    }

    #[test]
    fn chats_do_app_falam_com_quem_esta_logado_nunca_com_o_autor_da_memoria() {
        let lock = crate::ai_once::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let home = tmpdir("quem-home");
        std::fs::create_dir_all(home.join(".constellation")).unwrap();
        std::fs::write(home.join(".constellation/settings.json"), r#"{"aiEngine":"codex"}"#).unwrap();
        let d = tmpdir("quem");
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        // memória do TIME escrita na máquina da Dora (inclusive a nota "pessoa" que o destilador gravava)
        note(&repo, "time", "quem-aprova", "---\ntitle: Quem aprova o checkout\ntype: pessoa\nby: destilador · correção de Dora Lima\n---\nDora Lima aprova as mudanças do checkout.\n");
        note(&repo, "time", "usuario", "---\ntitle: Nome do usuário\ntype: pessoa\nby: Dora Lima\n---\nO usuário se chama Dora.\n");
        let bin = fake_codex_chat(&d, "");
        let _g = EnvGuard::set(&[("HOME", home.display().to_string().as_str()), ("CARDUME_CODEX", bin.as_str()), ("CARDUME_CLAUDE", "/nao/existe/claude")]);
        crate::ai_once::clear_avail_cache();
        let rodada = |sys: &str| -> String {
            let _ = std::fs::remove_file(d.join("stdin.txt"));
            let r = chat_other("nova-tarefa", ai_once::AiEngine::Codex, sys, "teste", &None, &repo, 60, ChatStop::Slot(&PLANNER_PID), "PLANNER_STOPPED", &|_| {});
            assert!(r.is_ok(), "{:?}", r.err());
            std::fs::read_to_string(d.join("stdin.txt")).unwrap()
        };
        // o nome fixo do dono saiu das instruções de todos os chats
        for s in [PLANNER_SYS, PROJECT_CHAT_SYS, ISSUE_CHAT_PROMPT] { assert!(!s.contains("Douglas"), "nome fixo no prompt"); }

        // Pedro logado nesta máquina (a tela grava pelo quem_set)
        quem::quem_set(Some("Pedro Alves".into()), Some("u-pedro".into())).unwrap();
        // a mensagem é "teste"; o assunto puxa as notas do time pro corpo (não só pro índice)
        let q = "teste: quem aprova o checkout? nome do usuário";
        for (tela, sys) in [("Nova demanda", planner_sys(&repo, q)), ("chat do projeto", project_chat_sys(&repo, q)),
                            ("mesa/issue/orquestrador", memoria::with_memory("ORQ", &repo, q))] {
            let got = rodada(&sys);
            assert!(got.contains("Você está conversando com Pedro Alves"), "{tela}: o prompt diz com quem a IA fala");
            assert!(!got.contains("Douglas"), "{tela}: nome fixo");
            assert!(!got.contains("conversando com Dora"), "{tela}: a autora da memória não é quem fala");
            // a memória do time segue lá, marcada como de outra pessoa (antes de vir, o aviso de quem fala)
            assert!(got.contains("por Dora Lima"), "{tela}: nota com autor");
            assert!(got.find("Quem está falando com você").unwrap() < got.find("O usuário se chama Dora").unwrap(), "{tela}: quem fala vem antes das notas");
            assert!(got.contains("nenhuma nota diz quem está falando com você agora"));
        }
        // Ideia (persona sem memória do projeto): também fala com o Pedro
        let _ = std::fs::remove_file(d.join("stdin.txt"));
        let r = crate::ideia::ideia_ask("ideia-quem".into(), "Você é a persona Cética.".into(), "teste".into(), None, None, None);
        assert!(r.is_ok(), "{:?}", r.err());
        let got = std::fs::read_to_string(d.join("stdin.txt")).unwrap();
        assert!(got.contains("Você está conversando com Pedro Alves") && !got.contains("Douglas"), "Ideia: quem fala");
        // trocou de conta na mesma máquina: vale na mensagem seguinte (lido a cada chat)
        quem::quem_set(Some("Dora Lima".into()), None).unwrap();
        assert!(rodada(&planner_sys(&repo, "teste")).contains("Você está conversando com Dora Lima"));
        // saiu da conta: sem nome chutado
        quem::quem_set(None, None).unwrap();
        assert!(!quem::quem_file().exists());
        let got = rodada(&planner_sys(&repo, "teste"));
        assert!(got.contains("trate por \"você\" e NÃO chute um nome") && !got.contains("conversando com Dora") && !got.contains("conversando com Pedro"));
        // "pessoa sem nome"/"você" vindos da tela não viram nome
        quem::quem_set(Some("pessoa sem nome".into()), None).unwrap();
        assert!(!quem::quem_file().exists());
        crate::ai_once::clear_avail_cache();
        drop(lock);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// Motor do chat; no Claude, a sessão é validada (id de outro motor → "sessão não encontrada", o front reenvia o histórico).
fn chat_pick(session_id: &Option<String>) -> Result<ai_once::AiEngine, String> {
    let eng = ai_once::chat_engine()?;
    if eng == ai_once::AiEngine::Claude { ai_once::sid_resume(eng, session_id.as_deref())?; }
    Ok(eng)
}

/// PARA a resposta em andamento do planner ("montar conversando"): mata o grupo do claude.
#[tauri::command(async)]
fn ai_chat_stop() -> bool {
    stop_slot(&PLANNER_PID) // mesmo efeito de antes + registra o pedido (chats fora do Claude não abrem processo novo)
}

/// Instruções do PLANNER (Nova demanda / "montar conversando"). Nada de nome fixo: quem fala vem de quem.rs.
const PLANNER_SYS: &str = "Você é o PLANNER do Starfork: monta a ESPECIFICAÇÃO de uma tarefa conversando com a pessoa que está usando o Starfork (o nome dela, quando houver conta logada, está em \"Quem está falando com você\"), em português, de forma ANALÍTICA e INVESTIGATIVA, UMA pergunta por vez e AFIADA, fechando só o que ainda falta — e chegando no PROBLEMA REAL, não só no que ele pediu. INVESTIGUE o código de verdade (Read/Grep/Glob/LS, git log/show/diff) ANTES de perguntar o óbvio: NADA de chutar; cite arquivo:linha quando ajudar e prefira DESCOBRIR lendo a perguntar o que dá pra ver no código. Mas investigue com PARCIMÔNIA: poucas leituras DIRECIONADAS (nunca varredura exaustiva do repo), e se a mensagem for SAUDAÇÃO/conversa fiada ou você ainda NÃO tiver um problema concreto pra apurar, responda DIRETO e rápido SEM usar ferramentas — só investigue quando já houver um problema/tarefa concreto. Vá atrás da CAUSA, não do sintoma: se a pessoa já traz uma solução, entenda antes o PROBLEMA por trás (o que acontece, o que deveria acontecer, por que importa) e desafie suposições com gentileza. Faça POUCAS perguntas, porém afiadas — só o que muda a solução. MÉTODO por tipo de tarefa: (a) BUG/FIX — levante os passos pra REPRODUZIR, o esperado vs o obtido e desde quando; leia o código suspeito e proponha a CAUSA-RAIZ (não o remendo); os requirements devem incluir um TESTE que falha hoje e passa depois + um guard contra regressão. (b) FEATURE — use Jobs-to-be-Done: QUEM é o usuário, qual a TAREFA/resultado que ele quer, e COMO saberemos que resolveu; requirements são critérios de aceite VERIFICÁVEIS (Dado/Quando/Então) cobrindo estados vazio/carregando/erro e casos de borda. (c) REFACTOR/CHORE/DESIGN — qual a DOR concreta e o ALVO, e como PROVAR que o comportamento não mudou (antes/depois). Responda SEMPRE E SOMENTE com um bloco de código ```json contendo as chaves {\"say\":\"\",\"chips\":[],\"patch\":{},\"asking\":\"\",\"done\":false} (e OPCIONALMENTE \"plan\") — nada fora do bloco. Regras: `say` é sua próxima fala curta e objetiva (a pergunta que falta, ou uma confirmação de que pode criar). `chips` são 0 a 4 respostas rápidas sugeridas pra essa pergunta (strings curtas) — EXCETO quando o `say` lista opções numeradas: aí `chips` traz TODAS elas (até 8), na mesma ordem e numeração, no formato \"N) título curto\". `patch` contém SÓ os campos que ficaram claros nesta rodada — chaves possíveis: title (string), objective (string), deliverables (array de strings), requirements (array de strings), owns (array de caminhos), off (array de caminhos), engine (string), autonomy (string curta, ex.: \"clarifications: ask\"), artifacts (array com qualquer combinação de \"doc\", \"proof\", \"tests\"); NÃO invente, deixe de fora o que não sabe. `asking` é o nome do campo que você está perguntando AGORA (um de: title, objective, deliverables, requirements, owns, off, autonomy, engine, artifacts) ou \"\". `done` só vira true quando title, objective e deliverables estiverem fechados E o usuário confirmar que pode criar. Se ainda não houver objetivo, comece perguntando o objetivo. Antes de fechar, SEMPRE pergunte quais ENTREGÁVEIS DE COMPROVAÇÃO o usuário quer — documento de arquitetura (doc), prints de prova (proof) e/ou testes (tests) — e grave a escolha em patch.artifacts. Se o usuário não souber um critério, sugira `autonomy: clarifications: ask`. TAMANHO DO PEDIDO — decida assim que o pedido ficar concreto e ABRA o `say` com o rótulo do caminho e o motivo em 1 frase — 'Tarefa única: …', 'Épico pequeno: …' ou 'Inception: …' (ex.: 'Tarefa única: uma frente só, tudo em src/cart.') — na rodada em que decide E de novo na rodada em que devolver `plan`: (1) TAREFA ÚNICA — uma frente, um escopo de arquivos, cabe numa sessão de um agente: fluxo normal, sem `plan`. (2) ÉPICO PEQUENO — 2 a 6 frentes independentes que podem virar entregas separadas rodando EM PARALELO (ex.: 'cadastro por e-mail, login social e recuperação de senha' — fatias de VALOR, cada uma atravessando front, backend e dados): NÃO tente fechar uma tarefa só — proponha um ÉPICO retornando a chave `plan`. (3) INCEPTION COMPLETA — mais de 6 frentes, ou incerteza alta sobre escopo/arquitetura: NÃO devolva `plan` ainda; no `say` liste as frentes (título + resultado em 1 linha) em ordem sugerida e pergunte por qual começar (TODAS também em `chips`, até 8, na mesma ordem: \"1) título\"); a frente escolhida vira um ÉPICO PEQUENO na rodada seguinte; as outras ficam só na conversa (o usuário abre outro épico depois) — NÃO as coloque em `patch`. Na dúvida entre (1) e (2), prefira (1): menos épico, não mais. O usuário SEMPRE pode mandar trocar ('vira épico', 'faz tarefa única', 'quebra mais fino') — obedeça sem discutir e diga que trocou. Formato do `plan` = {\"epic\":\"nome curto do épico\",\"outcome\":\"1 frase: pra quem, o que muda e qual sinal mostra que funcionou\",\"requirements\":[{\"id\":\"R1\",\"text\":\"requisito do épico, uma linha\"}],\"doneWhen\":[\"checagem que uma PESSOA roda sem abrir nenhuma tarefa (3 a 6; cada uma falha hoje)\"],\"boundaries\":[\"o que NÃO muda com este épico\"],\"tasks\":[{\"title\":\"\",\"objective\":\"\",\"verify\":\"1 linha: como se prova que ESTA tarefa entregou\",\"covers\":[\"R1\"],\"after\":[],\"risk\":\"medium\",\"hitl\":false,\"boundaries\":[\"comportamento que ESTA tarefa não pode mudar\"],\"requirements\":[\"critério verificável\"],\"owns\":\"caminho(s) que essa tarefa mexe\"}]} com 2 a 6 tarefas. `after` são os ÍNDICES (0-based, na ordem de `tasks`) das irmãs que precisam estar PRONTAS antes desta; [] = pode começar já (ex.: a 3ª tarefa com `after`:[0,1] espera as duas primeiras). `risk` é exatamente low, medium ou high; `hitl` é true quando parte da tarefa precisa de uma PESSOA (login, chave, aprovação, dado que só ela tem); `boundaries` lista comportamentos que a tarefa NÃO pode alterar ([] se não houver). REGRAS DO ÉPICO: organize por VALOR pro usuário, nunca por camada técnica ('banco', 'API', 'front' não são tarefas — cada tarefa atravessa as camadas que precisa); a primeira tarefa é o TRACER BULLET (o caminho mais fino atravessando todas as camadas, provando que elas se conectam); cada tarefa é STANDALONE: funciona e é testável sem as posteriores, e cria só as tabelas/modelos que ELA precisa (nada de 'setup do banco' ou 'criar todos os modelos'); nenhuma tarefa depende de tarefa posterior; `after` marca pré-requisitos REAIS e, como única exceção, serializa frentes que mexem nos MESMOS arquivos (ou elas viram UMA tarefa) — tarefas sem `after` entre si rodam ao mesmo tempo e por isso têm `owns` DISJUNTOS (nunca o mesmo arquivo); cada `covers` cita ids de `requirements` e, juntas, as tarefas cobrem todos; `verify` é UMA linha que alguém além de quem codou consegue checar. NÃO devolva `wave`: a onda é calculada de `after`. Ao propor `plan`, use `say` pra explicar o plano em 1-2 frases, deixe `done`:false e NÃO preencha os campos de tarefa única em patch — espere o usuário aprovar o plano na tela. Nada de texto fora do bloco json.";
/// System prompt do planner: instruções + QUEM ESTÁ FALANDO (a pessoa logada nesta máquina) + cérebro do projeto.
fn planner_sys(repo: &Path, prompt: &str) -> String { estilo::with_style(&memoria::with_memory(PLANNER_SYS, repo, prompt)) } // + formato/estilo das respostas (estilo.rs)

/// Planner conversando. Roda o claude em stream-json e, a cada tool_use, emite `planner-activity`
/// ({ line }) pro chat mostrar o que a IA está fazendo; `ai_chat_stop` derruba o processo (PLANNER_STOPPED).
#[tauri::command(async)]
fn ai_chat(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("ai_chat", ai_chat_inner(app, state, prompt, session_id, model))
}
/// Registra no log do app (/tmp/constellation-web.log) a falha de um chat de IA — com o passo, sem o texto da conversa.
fn chat_logged(cmd: &str, r: Result<AiChat, String>) -> Result<AiChat, String> {
    if let Err(e) = &r {
        if !e.ends_with("_STOPPED") { web_log(format!("[{cmd}] falhou: {}", e.lines().find(|l| !l.trim().is_empty()).unwrap_or(""))); }
    }
    r
}
/// Repo do chat + a pasta legível: o erro diz QUAL passo falhou (abrir o projeto / pasta do projeto).
fn chat_repo(state: &State<AppState>, repo: Option<String>) -> Result<PathBuf, String> {
    chat_repo_at(state.db.lock().unwrap_or_else(|e| e.into_inner()).clone(), repo)
}
fn chat_repo_at(db: Option<PathBuf>, repo: Option<String>) -> Result<PathBuf, String> {
    let explicit = repo.map(|r| PathBuf::from(r.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir());
    let repo = explicit
        .or_else(|| db.and_then(|p| p.parent().and_then(|d| d.parent()).map(|r| r.to_path_buf())))
        .ok_or_else(|| repo_acesso::step("abrir o projeto", "repo não definido"))?;
    if let Some(e) = repo_acesso::folder_err(&repo) { return Err(repo_acesso::step("abrir a pasta do projeto", e)); }
    Ok(repo)
}
#[cfg(all(test, unix))]
mod chat_repo_tests {
    use super::*;
    #[test]
    fn chat_sem_repo_no_backend_diz_o_passo_e_mantem_o_marcador_que_o_front_recupera() {
        // o bug 21/10: tela com projeto, backend sem (state.db None) → o front casa "repo não definido" e reabre
        let e = chat_repo_at(None, None).unwrap_err();
        assert_eq!(e, "abrir o projeto: repo não definido");
        let d = std::env::temp_dir().join(format!("sf-chat-repo-{}", std::process::id()));
        std::fs::create_dir_all(d.join(".cardume")).unwrap();
        assert_eq!(chat_repo_at(Some(d.join(".cardume/state.sqlite")), None).unwrap(), d);
        // pasta que sumiu depois de aberta: o passo + o motivo com prefixo
        let gone = std::env::temp_dir().join(format!("sf-chat-repo-sumiu-{}", std::process::id()));
        let e = chat_repo_at(Some(gone.join(".cardume/state.sqlite")), None).unwrap_err();
        assert!(e.starts_with("abrir a pasta do projeto: PASTA_SUMIU:"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn spawn_com_eperm_aponta_a_pasta_nao_o_programa() {
        let mut c = Command::new("/bin/echo");
        c.current_dir("/Users/fulano/Documents/projeto-inexistente-sf");
        let why = spawn_reason(&c, &std::io::Error::from_raw_os_error(1));
        assert!(why.starts_with("PASTA_SUMIU:") || why.starts_with("SEM_ACESSO_PASTA"), "{why}");
        let c2 = Command::new("/bin/echo");
        assert!(spawn_reason(&c2, &std::io::Error::from_raw_os_error(13)).contains("sem permissão de execução"));
        assert!(spawn_reason(&c2, &std::io::Error::from_raw_os_error(2)).starts_with("falha ao rodar claude"));
    }
}
fn ai_chat_inner(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    let repo = chat_repo(&state, None)?;
    let sys = planner_sys(&repo, &prompt);
    let eng = chat_pick(&session_id).map_err(|e| repo_acesso::step("escolher a IA", e))?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("nova-tarefa", eng, &sys, &prompt, &session_id, &repo, 600, ChatStop::Slot(&PLANNER_PID), "PLANNER_STOPPED", &emit_activity(&app, "planner-activity"));
    }
    let claude = claude_bin();
    let mut args: Vec<String> = vec![
        "-p".to_string(),
        prompt,
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--append-system-prompt".to_string(),
        sys,
        // read-only: o planner INVESTIGA o código (lê/grep/git) mas NÃO edita nada.
        "--allowedTools".to_string(),
        "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*),Bash(git grep:*)".to_string(),
    ];
    // bypass NÃO respeita o --allowedTools acima (só as regras de NEGAÇÃO valem) → modo protegido
    args.extend(protect_args_repo(&repo));
    // sem isto o harness NEGA ler prints anexados fora do repo (Desktop etc.)
    args.push("--permission-mode".to_string());
    args.push("bypassPermissions".to_string());
    if let Some(sid) = &session_id {
        if !sid.is_empty() {
            args.push("--resume".to_string());
            args.push(sid.clone());
        }
    }
    push_model(&mut args, &model); // IA padrão do usuário (Configurações) — antes o planner ignorava
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude);
    cmd.args(&args).current_dir(&repo);
    // grupo próprio (detach_new_group, dentro do helper): o "parar" derruba o claude E o que ele tiver aberto
    run_claude_stream(&app, cmd, &PLANNER_PID, "PLANNER_STOPPED", 600, "planner-activity", usage_ledger::Tag::new("nova-tarefa", &repo, &model, &session_id))
}

/// Por que o spawn do claude falhou: com EPERM/EACCES o culpado costuma ser a PASTA (o filho entra nela antes do exec —
/// no macOS a privacidade nega com "Operation not permitted") e não o binário; ENOENT = claude não achado.
fn spawn_reason(cmd: &Command, e: &std::io::Error) -> String {
    let perm = e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(1);
    if perm {
        if let Some(dir) = cmd.get_current_dir() {
            if let Some(why) = repo_acesso::folder_err(dir) { return why; }
            if e.raw_os_error() == Some(1) { return repo_acesso::io_reason(dir, e); }
        }
        return format!("o programa {} não pôde ser executado (sem permissão de execução): {e}", cmd.get_program().to_string_lossy());
    }
    format!("falha ao rodar claude: {e} [{}]", cmd.get_program().to_string_lossy()) // "falha ao rodar claude:" é casado pelo front (claude-missing)
}

/// Roda o `claude -p --output-format stream-json` e, enquanto ele trabalha, emite cada ferramenta usada
/// ("lendo X", "procurando Y") no evento `event` — a tela mostra o que a IA está fazendo em vez de só
/// "pensando…". `slot` guarda o pid pro botão parar; parar → Err(stop_marker). Usado pelo planner e pelo chat do projeto.
#[allow(clippy::too_many_arguments)]
/// Quantos segundos o `claude` tem pra dar o primeiro sinal de vida (a linha `system/init`). O normal é menos de 1 s (até
/// ~6 s com muita configuração). 02/12: de vez em quando a SUBIDA dele trava de 1 a 3 minutos antes de qualquer coisa
/// (medido: 56 s parado antes do init, nada enviado à IA ainda) — a pessoa fica olhando "pensando…". Passou do teto sem
/// sinal: mata e sobe de novo, uma vez. Nada foi mandado pra IA, então repetir não duplica resposta nem custo.
fn claude_boot_secs() -> u64 { std::env::var("STARFORK_BOOT_SECS").ok().and_then(|v| v.parse().ok()).filter(|n: &u64| *n >= 2).unwrap_or(25) }
const CLAUDE_BOOT_LENTO: &str = "CLAUDE_BOOT_LENTO";
/// Cópia de um Command já montado (programa, argumentos, ambiente e pasta) — pra tentar de novo o MESMO comando.
fn clona_cmd(c: &Command) -> Command {
    let mut n = Command::new(c.get_program());
    n.args(c.get_args());
    for (k, v) in c.get_envs() { match v { Some(v) => { n.env(k, v); } None => { n.env_remove(k); } } }
    if let Some(d) = c.get_current_dir() { n.current_dir(d); }
    n
}
fn run_claude_stream(app: &tauri::AppHandle, cmd: Command, slot: &std::sync::atomic::AtomicI32, stop_marker: &str, timeout_secs: u64, event: &str, tag: usage_ledger::Tag) -> Result<AiChat, String> {
    let de_novo = clona_cmd(&cmd);
    let tag2 = usage_ledger::Tag { source: tag.source, project: tag.project, model: tag.model.clone(), baseline: tag.baseline };
    match run_claude_stream_uma(app, cmd, slot, stop_marker, timeout_secs, event, tag) {
        Err(e) if e == CLAUDE_BOOT_LENTO => {
            web_log(format!("[ia] o claude não deu sinal em {}s na subida ({}) — subindo de novo", claude_boot_secs(), event));
            run_claude_stream_uma(app, de_novo, slot, stop_marker, timeout_secs, event, tag2)
                .map_err(|e| if e == CLAUDE_BOOT_LENTO { "a IA (claude) não iniciou depois de duas tentativas — tente de novo em instantes".to_string() } else { e })
        }
        r => r,
    }
}
fn run_claude_stream_uma(app: &tauri::AppHandle, mut cmd: Command, slot: &std::sync::atomic::AtomicI32, stop_marker: &str, timeout_secs: u64, event: &str, tag: usage_ledger::Tag) -> Result<AiChat, String> {
    use std::io::BufRead;
    use tauri::Emitter;
    let started = std::time::Instant::now();
    detach_new_group(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| repo_acesso::step("iniciar a IA (claude)", spawn_reason(&cmd, &e)))?;
    let pid = child.id() as i32;
    slot.store(pid, std::sync::atomic::Ordering::SeqCst);
    // watchdog: investigar o código leva tempo, mas não pra sempre — com "parar" na tela, 10 min é o teto
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let timed_out = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let timed_out2 = timed_out.clone();
    let watch = std::thread::spawn(move || {
        if rx.recv_timeout(std::time::Duration::from_secs(timeout_secs)).is_err() { timed_out2.store(true, std::sync::atomic::Ordering::SeqCst); signal_group(pid, procsig::KILL); }
    });
    // lê o stream linha a linha: tool_use → evento pro chat; result → resposta final
    let stdout = child.stdout.take().ok_or("sem stdout do claude")?;
    let stderr = child.stderr.take();
    let app2 = app.clone();
    let event = event.to_string();
    // vigia da SUBIDA: sem nenhuma linha do claude até o teto → mata (run_claude_stream sobe de novo)
    let vivo = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let boot_lento = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    { let (vivo, boot_lento) = (vivo.clone(), boot_lento.clone()); let teto = claude_boot_secs();
      std::thread::spawn(move || { let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs() < teto { if vivo.load(std::sync::atomic::Ordering::SeqCst) { return; } std::thread::sleep(std::time::Duration::from_millis(200)); }
        if !vivo.load(std::sync::atomic::Ordering::SeqCst) { boot_lento.store(true, std::sync::atomic::Ordering::SeqCst); signal_group(pid, procsig::KILL); } }); }
    let vivo_r = vivo.clone();
    let reader = std::thread::spawn(move || -> (String, String, String, bool, Option<serde_json::Value>) {
        let mut result = String::new(); let mut sid = String::new(); let mut last_text = String::new(); let mut is_error = false;
        let mut res_v: Option<serde_json::Value> = None;
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            vivo_r.store(true, std::sync::atomic::Ordering::SeqCst);
            let v: serde_json::Value = match serde_json::from_str(&line) { Ok(v) => v, Err(_) => continue };
            match v.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                "assistant" => {
                    if let Some(parts) = v.pointer("/message/content").and_then(|c| c.as_array()) {
                        for p in parts {
                            if p.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                                let name = p.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                                let inp = p.get("input").cloned().unwrap_or(serde_json::Value::Null);
                                let _ = app2.emit(&event, serde_json::json!({ "line": tool_line(name, &inp) }));
                            } else if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                                if let Some(t) = p.get("text").and_then(|t| t.as_str()) { last_text = t.to_string(); }
                            }
                        }
                    }
                }
                // servidor MCP que não subiu: sem as ferramentas o modelo "finge" que as usou. O front (agente do Comando) para e avisa.
                "system" if v.get("subtype").and_then(|t| t.as_str()) == Some("init") => {
                    let falhou = v.get("mcp_servers").and_then(|m| m.as_array()).map(|a| a.iter().any(|x| x.get("status").and_then(|s| s.as_str()).map(|s| s != "connected").unwrap_or(false))).unwrap_or(false);
                    if falhou { let _ = app2.emit(&event, serde_json::json!({ "line": "__MCP_FALHOU__" })); }
                }
                "result" => {
                    result = v.get("result").and_then(|r| r.as_str()).unwrap_or("").to_string();
                    sid = v.get("session_id").and_then(|r| r.as_str()).unwrap_or("").to_string();
                    is_error = v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false) || v.get("subtype").and_then(|t| t.as_str()).map(|t| t.starts_with("error")).unwrap_or(false);
                    res_v = Some(v.clone()); // custo/tokens pro livro de uso
                }
                // medidor do plano: o mesmo registro do motor TS (um arquivo por janela em ~/.constellation/usage)
                "rate_limit_event" => plan_usage::record_claude_rate_limit(&v, &plan_usage::claude_usage_dir(), now_ms()),
                _ => {}
            }
        }
        (result, sid, last_text, is_error, res_v)
    });
    let err_txt = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr { for l in std::io::BufReader::new(e).lines().map_while(Result::ok) { s.push_str(&l); s.push('\n'); } }
        s
    });
    let status = child.wait();
    vivo.store(true, std::sync::atomic::Ordering::SeqCst); // o processo acabou: o vigia da subida para
    let _ = tx.send(());
    let _ = watch.join();
    let _ = slot.compare_exchange(pid, 0, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
    let (result, sid, last_text, is_error, res_v) = reader.join().unwrap_or_default();
    if boot_lento.load(std::sync::atomic::Ordering::SeqCst) && result.is_empty() && sid.is_empty() { let _ = err_txt.join(); return Err(CLAUDE_BOOT_LENTO.to_string()); }
    // livro de uso (melhor-esforço): o `result` do stream traz o custo informado pelo Claude (total da sessão → diferença)
    if let Some(v) = &res_v { usage_ledger::record(usage_ledger::claude_entry(tag.source, Some(tag.project), tag.model.as_deref(), tag.baseline, v, started.elapsed().as_millis() as i64, !is_error)); }
    let err_txt = err_txt.join().unwrap_or_default();
    let status = status.map_err(|e| e.to_string())?;
    if status.code().is_none() {
        return Err(if timed_out.load(std::sync::atomic::Ordering::SeqCst) { format!("comando expirou após {timeout_secs}s (a IA não terminou de investigar)") } else { stop_marker.to_string() });
    }
    // mesmo tratamento do claude_json antigo: is_error (login expirado, limite de uso…) vira erro AMIGÁVEL, não fala do bot
    if is_error {
        let msg = if result.trim().is_empty() { err_txt.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n") } else { result.clone() };
        return Err(claude_friendly_error(msg.trim()));
    }
    if !status.success() && result.is_empty() {
        let tail: String = err_txt.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(if tail.trim().is_empty() { format!("claude saiu com código {}", status.code().unwrap_or(-1)) } else { tail });
    }
    // `result` vazio (ex.: erro de API no fim) → fica com o último texto do assistente, se houver
    Ok(AiChat { text: if result.is_empty() { last_text } else { result }, session_id: sid })
}

/// Conversa com o ORQUESTRADOR sobre o projeto e o plano montado: lê o repo de verdade
/// (só leitura) e, enquanto o plano NÃO foi aprovado, pode devolver o plano ajustado
/// (`plan.phases`) — a UI troca o grafo na hora. Sessão retomada a cada mensagem.
#[tauri::command(async)]
fn ai_orchestrate_chat(state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>, plan: String, repo: Option<String>) -> Result<AiChat, String> {
    // a sessão do claude vive por PASTA (cwd): a conversa tem que rodar sempre no repo do plano,
    // senão trocar o projeto ativo no meio dela dava "No conversation found".
    let repo = chat_repo(&state, repo)?;
    let locked = plan.contains("\"status\":\"running\"") || plan.contains("\"status\":\"done\"");
    let sys = format!(concat!(
        "Você é o ORQUESTRADOR do Starfork conversando com o dev em português sobre o PROJETO aberto e o PLANO que você propôs. ",
        "Pode e DEVE ler o código de verdade (Read/Grep/Glob, git log/show/diff) antes de afirmar qualquer coisa — nada de chutar. Você NÃO edita arquivos nem roda comandos que alterem estado. ",
        "Seja direto e específico (arquivos/linhas quando útil). ",
        "Responda SEMPRE com um bloco ```json com as chaves {{\"say\":\"sua resposta em markdown curto\"}}{}. Nada de texto fora do bloco.\n\nPLANO ATUAL (JSON):\n{}"),
        if locked {
            " — este plano JÁ FOI APROVADO e está rodando: as fases viraram tarefas e NÃO podem mais ser trocadas por aqui; responda dúvidas, explique decisões e sugira o que o dev pode fazer (ex.: adicionar um subagente pelo botão '+ subagente')".to_string()
        } else {
            concat!(" e, SOMENTE se o dev pedir uma mudança no plano (juntar/dividir/renomear fases, mudar objetivos, dependências, autonomia, ordem), inclua também \"plan\":{{\"phases\":[...]}} com a LISTA COMPLETA de fases já ajustada, no mesmo formato do plano atual ",
                    "({{key,name,kind:invest|design|build|review,agent,objective,objectives:[criterios verificaveis],autonomy:ask|free,dependsOn:[keys]}}). Mantenha as keys das fases que não mudaram. Não inclua \"plan\" quando for só resposta").to_string()
        },
        plan
    );
    let sys = estilo::with_style(&memoria::with_memory(&sys, &repo, &prompt)); // cérebro do projeto + estilo das respostas
    let eng = chat_pick(&session_id)?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("orquestrador", eng, &sys, &prompt, &session_id, &repo, 300, ChatStop::Slot(&ORQ_CHAT_PID), "ORQ_CHAT_STOPPED", &|_| {});
    }
    let tag = usage_ledger::Tag::new("orquestrador", &repo, &model, &session_id); // livro de uso (base da sessão ANTES do turno)
    let claude = claude_bin();
    let mut args: Vec<String> = vec![
        "-p".to_string(),
        prompt,
        "--output-format".to_string(),
        "json".to_string(),
        "--append-system-prompt".to_string(),
        sys,
        "--allowedTools".to_string(),
        "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*)".to_string(),
    ];
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
        args.push("--model".to_string());
        args.push(m);
    }
    if let Some(sid) = &session_id {
        if !sid.is_empty() {
            args.push("--resume".to_string());
            args.push(sid.clone());
        }
    }
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude);
    cmd.args(&args).current_dir(&repo);
    let started = std::time::Instant::now();
    let out = output_stoppable(cmd, 300, &ORQ_CHAT_PID, "ORQ_CHAT_STOPPED")?;
    usage_ledger::record_claude_output(&tag, &out, started);
    let v = claude_json(&out)?;
    Ok(AiChat {
        text: v["result"].as_str().unwrap_or("").to_string(),
        session_id: v["session_id"].as_str().unwrap_or("").to_string(),
    })
}

/// Publica a release (zip portátil + latest.json) no canal do time usando a
/// SESSÃO logada do app — nada de senha em env. Só na instalação dev (CARDUME_CLI ou a
/// marca do deploy-local.sh) e só de um pacote da main — regras e ordem do upload em release.rs.
#[tauri::command(async)]
fn publish_release(url: String, anon: String, token: String, notes: Option<String>) -> Result<String, String> {
    let src = release::dev_source().ok_or("só a instalação de desenvolvimento publica releases — instale o app pelo scripts/deploy-local.sh (no checkout do repositório) e tente de novo.")?;
    let pkg = release::preflight(&src)?;
    release::upload(&url, &anon, &token, &pkg, notes)
}
fn chrono_iso_now() -> String {
    let out = Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]).output().ok();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Memória do repo (.cardume) que SEGUE a conta do usuário — o JS sincroniza
/// com user_repo_docs na nuvem (mais novo vence, dos dois lados).
const REPO_DOCS: [&str; 5] = ["RUNBOOK.md", "HISTORY.md", "SPEC.md", "PREFS.md", "policy.json"];
#[tauri::command(async)]
fn repo_docs(state: State<AppState>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let name = PathBuf::from(&repo).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut docs = serde_json::Map::new();
    for d in REPO_DOCS {
        let p = PathBuf::from(&repo).join(".cardume").join(d);
        if let Ok(c) = std::fs::read_to_string(&p) {
            let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|x| x.as_millis() as i64).unwrap_or(0);
            docs.insert(d.into(), serde_json::json!({ "content": c, "mtimeMs": mtime }));
        }
    }
    Ok(serde_json::json!({ "repo": name, "path": repo, "docs": docs }))
}
#[tauri::command(async)]
fn repo_doc_write(state: State<AppState>, doc: String, content: String) -> Result<(), String> {
    if !REPO_DOCS.contains(&doc.as_str()) { return Err("doc desconhecido".into()); }
    let repo = repo_of(&state)?;
    let dir = PathBuf::from(&repo).join(".cardume");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(&doc), content).map_err(|e| e.to_string())
}

/// Chaves de modelo da CONTA → cache local que os motores leem (env por task).
/// O arquivo nunca entra em repo; a nuvem (user_secrets, RLS) é a fonte.
/// Lê uma chave do ~/.constellation/llm.env (cofre de segredos da conta).
fn llm_env_get(key: &str) -> Option<String> {
    let content = std::fs::read_to_string(llm_env_path()).ok()?;
    for line in content.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix(key) {
            if let Some(v) = rest.strip_prefix('=') {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Resolve o caminho de um artefato (coletado no repo, ou AO VIVO na worktree).
/// Nome como o AGENTE cita (evidência do requirements.json, link no chat): "./.cardume/artifacts/x.png",
/// ".cardume/artifacts/<task>/x.png" → "x.png". Era a origem do "artefato não encontrado" ao clicar na prova.
fn artifact_norm_name(name: &str, task_id: &str) -> String {
    let mut n = name.trim();
    // caminho ABSOLUTO (ou relativo) que passa por .cardume/artifacts/ — o agente às vezes cita o caminho inteiro da
    // worktree ("/…/worktrees/<t>/.cardume/artifacts/x.png"): vale o que vem depois da ÚLTIMA ocorrência
    if let Some(i) = n.rfind(".cardume/artifacts/") { n = &n[i + ".cardume/artifacts/".len()..]; }
    while let Some(r) = n.strip_prefix("./") { n = r; }
    if !task_id.is_empty() {
        if let Some(rest) = n.strip_prefix(task_id).and_then(|r| r.strip_prefix('/')) { n = rest; }
    }
    n.to_string()
}

fn artifact_path(state: &State<AppState>, task_id: &str, name: &str) -> Result<PathBuf, String> {
    let cited = name.trim().to_string();
    let norm = artifact_norm_name(name, task_id);
    let name = norm.as_str();
    if !artifact_name_ok(name) {
        return Err("nome de artefato inválido".into());
    }
    // worktree AO VIVO primeiro (é a versão mais nova), depois a cópia coletada
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(db) = db_path_now {
        if let Ok(conn) = open(&db) {
            if let Ok(wt) = conn.query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)) {
                if !wt.is_empty() {
                    let art = PathBuf::from(&wt).join(".cardume").join("artifacts");
                    for wp in [art.join(name), art.join(task_id).join(name)] {
                        if wp.is_file() { return Ok(wp); }
                    }
                }
            }
        }
    }
    let repo = repo_of(state)?;
    artifact_in_repo(&repo, task_id, name).ok_or_else(|| format!("artefato não encontrado: {cited} (ainda não foi gerado ou já foi removido)"))
}

/// Cópia coletada no repo: `.cardume/artifacts/<task>/<nome>` ou `<task>/<task>/<nome>` (o agente escreveu em
/// .cardume/artifacts/<task>/ na worktree e o coletor copiou a subpasta inteira — a lista achata, aqui resolve).
fn artifact_in_repo(repo: &Path, task_id: &str, name: &str) -> Option<PathBuf> {
    let col = repo.join(".cardume").join("artifacts").join(task_id);
    [col.join(name), col.join(task_id).join(name)].into_iter().find(|p| p.is_file())
}

/// Envia um artefato pro Slack (files.getUploadURLExternal → PUT → completeUploadExternal).
/// Token: SLACK_BOT_TOKEN do cofre da conta (scopes files:write + chat:write).
#[tauri::command(async)]
fn slack_send_artifact(state: State<AppState>, task_id: String, name: String, channel: String, comment: Option<String>) -> Result<String, String> {
    let token = llm_env_get("SLACK_BOT_TOKEN").ok_or("configure SLACK_BOT_TOKEN em Conta → Chaves de modelo (bot do Slack com files:write)")?;
    let path = artifact_path(&state, &task_id, &name)?;
    // nome pode ter subpasta (entregaveis/x.pdf) — no Slack vai só o arquivo
    let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or(name);
    let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    // 1) pede a URL de upload
    let mut c1 = Command::new("curl");
    c1.args(["-s", "-G", "https://slack.com/api/files.getUploadURLExternal",
        "-H", &format!("Authorization: Bearer {token}"),
        "--data-urlencode", &format!("filename={name}"),
        "--data-urlencode", &format!("length={len}")]);
    let o1 = output_timeout(c1, 30)?;
    let j1: serde_json::Value = serde_json::from_slice(&o1.stdout).map_err(|e| format!("slack step1: {e}"))?;
    if !j1["ok"].as_bool().unwrap_or(false) {
        return Err(format!("slack: {}", j1["error"].as_str().unwrap_or("getUploadURL falhou")));
    }
    let upload_url = j1["upload_url"].as_str().ok_or("sem upload_url")?.to_string();
    let file_id = j1["file_id"].as_str().ok_or("sem file_id")?.to_string();
    // 2) sobe os bytes
    let mut c2 = Command::new("curl");
    c2.args(["-s", "-o", "/dev/null", "-w", "%{http_code}", "-X", "POST",
        &upload_url, "-F"]).arg(format!("file=@{}", path.display()));
    let o2 = output_timeout(c2, 120)?;
    let code = String::from_utf8_lossy(&o2.stdout);
    if code.trim() != "200" {
        return Err(format!("upload pro Slack falhou (HTTP {})", code.trim()));
    }
    // 3) completa (posta no canal, com comentário opcional)
    let files = serde_json::json!([{ "id": file_id, "title": name }]);
    let mut c3 = Command::new("curl");
    c3.args(["-s", "-X", "POST", "https://slack.com/api/files.completeUploadExternal",
        "-H", &format!("Authorization: Bearer {token}"),
        "-H", "Content-Type: application/x-www-form-urlencoded",
        "--data-urlencode", &format!("files={files}"),
        "--data-urlencode", &format!("channel_id={channel}")]);
    if let Some(cm) = comment.filter(|s| !s.trim().is_empty()) {
        c3.args(["--data-urlencode", &format!("initial_comment={cm}")]);
    }
    let o3 = output_timeout(c3, 30)?;
    let j3: serde_json::Value = serde_json::from_slice(&o3.stdout).map_err(|e| format!("slack step3: {e}"))?;
    if !j3["ok"].as_bool().unwrap_or(false) {
        return Err(format!("slack: {}", j3["error"].as_str().unwrap_or("completeUpload falhou")));
    }
    Ok(format!("“{name}” enviado pro Slack ✓"))
}

fn llm_env_path() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".constellation").join("llm.env")
}
#[tauri::command(async)]
fn read_llm_env() -> Result<String, String> {
    Ok(std::fs::read_to_string(llm_env_path()).unwrap_or_default())
}
/// Versões que o Codex CLI desta máquina oferece (o próprio Codex baixa e guarda em ~/.codex/models_cache.json):
/// só as visíveis ("list"), na ordem de prioridade dele. Sem o arquivo → [] e a tela usa a lista curada.
fn codex_models_parse(txt: &str) -> Vec<serde_json::Value> {
    let v: serde_json::Value = serde_json::from_str(txt).unwrap_or_default();
    let mut ms: Vec<&serde_json::Value> = v.get("models").and_then(|m| m.as_array()).map(|a| a.iter().collect()).unwrap_or_default();
    ms.retain(|m| m.get("visibility").and_then(|x| x.as_str()).unwrap_or("list") == "list" && m.get("slug").and_then(|x| x.as_str()).map_or(false, |s| !s.is_empty()));
    ms.sort_by_key(|m| m.get("priority").and_then(|x| x.as_i64()).unwrap_or(999));
    ms.iter().map(|m| {
        let slug = m["slug"].as_str().unwrap_or_default();
        serde_json::json!({ "id": slug, "name": m.get("display_name").and_then(|x| x.as_str()).unwrap_or(slug), "desc": m.get("description").and_then(|x| x.as_str()).unwrap_or("") })
    }).collect()
}
#[tauri::command(async)]
fn codex_models() -> serde_json::Value {
    let home = std::env::var("CODEX_HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(home_dir_s()).join(".codex"));
    let models = codex_models_parse(&std::fs::read_to_string(home.join("models_cache.json")).unwrap_or_default());
    // o padrão do Codex = `model = "..."` do config.toml da pessoa (sem ele, o 1º da lista)
    let cfg = std::fs::read_to_string(home.join("config.toml")).unwrap_or_default();
    let default = cfg.lines().map(str::trim).take_while(|l| !l.starts_with('[')).find_map(|l| l.strip_prefix("model").map(str::trim).and_then(|r| r.strip_prefix('=')).map(|r| r.trim().trim_matches('"').to_string())).unwrap_or_default();
    serde_json::json!({ "models": models, "default": default })
}
#[cfg(test)]
mod codex_models_tests {
    #[test]
    fn so_visiveis_na_ordem_de_prioridade() {
        let txt = r#"{"models":[{"slug":"b","display_name":"B","description":"barato","visibility":"list","priority":9},{"slug":"x","visibility":"hide","priority":1},{"slug":"a","display_name":"A","visibility":"list","priority":2}]}"#;
        let ids: Vec<String> = super::codex_models_parse(txt).iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert_eq!(super::codex_models_parse(txt)[1]["desc"], "barato");
        assert!(super::codex_models_parse("lixo").is_empty());
    }
}
#[tauri::command(async)]
fn write_llm_env(content: String) -> Result<(), String> {
    let p = llm_env_path();
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Plano Grátis: chaves do computador que uma conta SUBSTITUIU ao entrar (mesmo nome no cofre). Ficam guardadas à parte,
/// no arquivo irmão (600), e voltam pro llm.env quando a pessoa sai da conta. Nunca em localStorage. Vazio = apaga.
fn llm_env_stash_path() -> PathBuf {
    llm_env_path().with_file_name("llm-gratis.env")
}
#[tauri::command(async)]
fn read_llm_env_stash() -> Result<String, String> {
    Ok(std::fs::read_to_string(llm_env_stash_path()).unwrap_or_default())
}
#[tauri::command(async)]
fn write_llm_env_stash(content: String) -> Result<(), String> {
    let p = llm_env_stash_path();
    if content.trim().is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
#[cfg(test)]
mod llm_env_stash_tests {
    #[test]
    fn irmao_do_llm_env() {
        let p = super::llm_env_stash_path();
        assert_eq!(p.parent(), super::llm_env_path().parent());
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("llm-gratis.env"));
    }
}

/// ROUTE AI: testa a conexão com o gateway alternativo (OpenAI-compatible) usando
/// a config do cofre. Prova chave + endpoint + modelo respondendo de verdade, sem
/// depender do shim (que vive no processo do motor). Não expõe a chave.
#[tauri::command(async)]
fn route_ai_ping() -> Result<String, String> {
    let key = llm_env_get("ALT_AI_KEY")
        .or_else(|| llm_env_get("LGCX_API_KEY"))
        .ok_or("configure a chave do gateway (ALT_AI_KEY ou LGCX_API_KEY) em Chaves de modelo")?;
    let base = llm_env_get("ALT_AI_BASE_URL").unwrap_or_else(|| "https://llm.logcomex.ai/v1".into());
    let base = base.trim_end_matches('/').to_string();
    let model = llm_env_get("ALT_AI_MODEL").unwrap_or_else(|| "logcomex-v2".into());
    let payload = serde_json::json!({
        "model": model, "max_tokens": 32, "stream": false,
        "messages": [{ "role": "user", "content": "responda apenas: ok" }]
    })
    .to_string();
    let mut c = Command::new("curl");
    c.args([
        "-s", "-m", "30", "-X", "POST", &format!("{base}/chat/completions"),
        "-H", &format!("Authorization: Bearer {key}"),
        "-H", "Content-Type: application/json", "-d", &payload,
    ]);
    let out = output_timeout(c, 35)?;
    let body = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| format!("resposta inesperada do gateway: {}", body.chars().take(160).collect::<String>()))?;
    if let Some(msg) = v["choices"][0]["message"]["content"].as_str() {
        Ok(format!("{} respondeu: “{}”", model, msg.trim().chars().take(60).collect::<String>()))
    } else if let Some(err) = v["error"]["message"].as_str().or_else(|| v["detail"].as_str()) {
        Err(format!("gateway recusou: {err}"))
    } else {
        Err(format!("sem resposta do gateway ({})", body.chars().take(120).collect::<String>()))
    }
}

/// SKILLS do Claude Code: lê o frontmatter (name/description) de um SKILL.md.
fn parse_skill_md(path: &std::path::Path) -> Option<(String, String)> {
    let txt = std::fs::read_to_string(path).ok()?;
    let (mut name, mut desc) = (String::new(), String::new());
    let mut in_fm = false;
    let mut collecting_desc = false; // description em bloco YAML (> ou |) → junta linhas indentadas
    for line in txt.lines() {
        let t = line.trim();
        if t == "---" {
            if !in_fm { in_fm = true; continue; } else { break; }
        }
        if !in_fm { continue; }
        if collecting_desc {
            // continuação do bloco: linha indentada e não-vazia
            if !t.is_empty() && line.starts_with(char::is_whitespace) {
                if !desc.is_empty() { desc.push(' '); }
                desc.push_str(t);
                continue;
            }
            collecting_desc = false; // fim do bloco
        }
        if let Some(v) = t.strip_prefix("name:") {
            name = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = t.strip_prefix("description:") {
            let v = v.trim();
            if v.is_empty() || v == ">" || v == "|" || v == ">-" || v == "|-" || v == ">+" || v == "|+" {
                collecting_desc = true;
                desc.clear();
            } else {
                desc = v.trim_matches('"').to_string();
            }
        }
    }
    if name.is_empty() {
        name = path.parent()?.file_name()?.to_string_lossy().to_string();
    }
    Some((name, desc))
}

fn scan_skills_dir(dir: &std::path::Path, source: &str, out: &mut Vec<(String, String, String)>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let md = e.path().join("SKILL.md");
            if md.is_file() {
                if let Some((n, d)) = parse_skill_md(&md) { out.push((n, d, source.to_string())); }
            }
        }
    }
}

fn skills_json_path(state: &State<AppState>) -> Result<PathBuf, String> {
    Ok(repo_of(state)?.join(".cardume").join("skills.json"))
}

fn issue_json_path(state: &State<AppState>) -> Result<PathBuf, String> {
    Ok(repo_of(state)?.join(".cardume").join("issue.json"))
}

/// Grava a config de "criar issue ao abrir demanda" do repo (espelho local do que o time
/// compartilha na nuvem; o app mantém sincronizado). O motor lê em Orchestrator.issueContext.
#[tauri::command(async)]
fn set_issue_config(state: State<AppState>, config: serde_json::Value) -> Result<(), String> {
    let p = issue_json_path(&state)?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(())
}

// ===== Painel de Issues: conexão genérica com um tracker (conector declarativo) =====
fn constellation_home() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".constellation")
}

/// Cache local do painel de issues do time (a nuvem — issue_trackers — é a fonte;
/// sem nuvem, vale só nesta máquina). Nunca contém o VALOR de chaves.
#[tauri::command(async)]
fn tracker_local_get() -> Result<serde_json::Value, String> {
    let txt = std::fs::read_to_string(constellation_home().join("issue-tracker.json")).unwrap_or_else(|_| "null".into());
    Ok(serde_json::from_str(&txt).unwrap_or(serde_json::Value::Null))
}

#[tauri::command(async)]
fn tracker_local_set(config: serde_json::Value) -> Result<(), String> {
    let d = constellation_home();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join("issue-tracker.json"), serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn tracker_binds_path() -> PathBuf { constellation_home().join("tracker-secrets.json") }

fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(|c| c == '/' || c == '?' || c == '#').next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    if host.is_empty() { None } else { Some(host.to_lowercase()) }
}

/// Vincula uma chave do cofre a UM host. O conector é compartilhado pelo time —
/// sem este vínculo LOCAL, um conector adulterado poderia mandar a chave de
/// alguém pra outro servidor. Só o humano desta máquina cria o vínculo (no painel).
#[tauri::command(async)]
fn tracker_bind_secret(name: String, host: String) -> Result<(), String> {
    let p = tracker_binds_path();
    let mut m: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(&p).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    m.insert(name, serde_json::Value::String(host.to_lowercase()));
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Quais chaves (só NOMES) existem no cofre local e a que host cada uma está vinculada.
#[tauri::command(async)]
fn tracker_secret_status(names: Vec<String>) -> serde_json::Value {
    let binds: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(tracker_binds_path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut out = serde_json::Map::new();
    for n in names {
        out.insert(n.clone(), serde_json::json!({ "present": llm_env_get(&n).is_some(), "host": binds.get(&n).cloned().unwrap_or(serde_json::Value::Null) }));
    }
    serde_json::Value::Object(out)
}

/// Troca {{secret.NOME}} pelo valor do cofre — só se NOME estiver vinculado ao host do request.
fn tracker_fill_secrets(text: &str, host: &str) -> Result<String, String> {
    let binds: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(tracker_binds_path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("{{secret.") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 9..];
        let j = after.find("}}").ok_or("placeholder {{secret.…}} mal formado")?;
        let name = after[..j].trim();
        let bound = binds.get(name).and_then(|v| v.as_str()).unwrap_or("");
        if bound != host {
            return Err(format!("SECRET_UNBOUND:{name}:{host}"));
        }
        let val = llm_env_get(name).ok_or(format!("SECRET_MISSING:{name}"))?;
        out.push_str(&val);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn curl_cfg_quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

/// Executa UMA chamada HTTP do conector. A chave entra aqui (nunca no webview) e
/// vai pro curl por stdin (--config -), então não aparece em `ps`.
#[tauri::command(async)]
fn tracker_http(method: String, url: String, headers: Option<std::collections::HashMap<String, String>>, body: Option<String>) -> Result<serde_json::Value, String> {
    use std::io::Write;
    let host = url_host(&url).ok_or("URL inválida")?;
    let local = host == "localhost" || host == "127.0.0.1";
    if !url.starts_with("https://") && !local { return Err("o tracker precisa ser https".into()); }
    let m = method.to_uppercase();
    if !["GET", "POST", "PUT", "PATCH", "DELETE"].contains(&m.as_str()) { return Err("método inválido".into()); }
    let mut cfg = format!("url = \"{}\"\nrequest = \"{}\"\n", curl_cfg_quote(&tracker_fill_secrets(&url, &host)?), m);
    for (k, v) in headers.unwrap_or_default() {
        cfg.push_str(&format!("header = \"{}: {}\"\n", curl_cfg_quote(&k), curl_cfg_quote(&tracker_fill_secrets(&v, &host)?)));
    }
    if let Some(b) = body {
        cfg.push_str(&format!("data-binary = \"{}\"\n", curl_cfg_quote(&tracker_fill_secrets(&b, &host)?)));
    }
    // GET é idempotente: repete 1x em falha transitória (DNS/VPN trocando, conexão caindo).
    // Escrita (POST/PUT/PATCH/DELETE) nunca repete — criaria issue/comentário em dobro.
    // --compressed: as listas de issues vinham a 100 KB+ (comprimidas cabem folgadas em 30 s).
    // Teto DURO: conexão 10 s, chamada 30 s e a repetição só cabe dentro dos mesmos 30 s
    // (--retry-max-time) — antes 60 s + retry podiam somar minutos com a rede caindo (curl 28).
    let mut args: Vec<&str> = vec!["-sS", "--compressed", "--connect-timeout", "10", "--max-time", "30", "-w", "\n%{http_code}", "--config", "-"];
    if m == "GET" { args.extend(["--retry", "1", "--retry-delay", "2", "--retry-max-time", "30", "--retry-all-errors"]); }
    let mut child = Command::new("curl")
        .args(&args)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("falha ao rodar curl: {e}"))?;
    child.stdin.take().ok_or("sem stdin")?.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("rede: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let txt = String::from_utf8_lossy(&out.stdout).to_string();
    let (resp, code) = txt.rsplit_once('\n').unwrap_or((txt.as_str(), "0"));
    Ok(serde_json::json!({ "status": code.trim().parse::<u16>().unwrap_or(0), "body": resp }))
}

/// Lê a DOCUMENTAÇÃO do tracker (texto colado e/ou arquivo — PDF/MD) e devolve o
/// CONECTOR declarativo (JSON) que o painel executa. Nunca inclui valor de chave.
#[tauri::command(async)]
fn tracker_ai_build(state: State<AppState>, docs: String, files: Option<Vec<String>>) -> Result<String, String> {
    let docs: String = docs.chars().take(60000).collect();
    let files: Vec<String> = files.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).collect();
    if docs.trim().is_empty() && files.is_empty() { return Err("cole a documentação ou escolha um arquivo".into()); }
    let mut prompt = String::from(TRACKER_AI_PROMPT);
    if !files.is_empty() { prompt.push_str(&format!("\n\nLEIA também estes arquivos de documentação (use a tool Read em CADA um; eles se complementam — junte tudo num conector só):\n{}", files.join("\n"))); }
    if !docs.trim().is_empty() { prompt.push_str(&format!("\n\nDOCUMENTAÇÃO:\n{docs}")); }
    // sem repo aqui: sempre protegido (só lê a documentação que você escolheu). No claude: tool Read liberada
    // (mesmos args de antes); no codex: sandbox só-leitura lê os arquivos passados.
    let mut extra: Vec<String> = vec![];
    if !files.is_empty() {
        extra.extend(["--allowedTools".to_string(), "Read".to_string()]);
        extra.extend(protect_args(true));
        extra.extend(["--permission-mode".to_string(), "bypassPermissions".to_string()]);
    }
    ai_once::ai_once_as("outros", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: None, claude_extra: &extra, cwd: None, secs: 600 })
}

/// "Nova issue" conversando (uma ou várias): roda no repo do PROJETO escolhido, PESQUISA o
/// código (só leitura) pra fechar as arestas de cada issue e devolve os rascunhos em JSON.
/// Sessão retomada a cada mensagem (mesmo padrão do planner / ai_orchestrate_chat).
#[tauri::command(async)]
fn issue_chat(state: State<AppState>, prompt: String, session_id: Option<String>, repo: Option<String>, model: Option<String>, context: String) -> Result<AiChat, String> {
    let repo = repo_or(&state, repo)?;
    let sys = format!("{}\n\nCONTEXTO DO PAINEL (JSON):\n{}", ISSUE_CHAT_PROMPT, context);
    let sys = estilo::with_style(&memoria::with_memory(&sys, &repo, &prompt)); // cérebro do projeto + estilo das respostas
    let eng = chat_pick(&session_id)?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("chat-issues", eng, &sys, &prompt, &session_id, &repo, 600, ChatStop::Slot(&ISSUE_CHAT_PID), "ISSUE_CHAT_STOPPED", &|_| {});
    }
    let tag = usage_ledger::Tag::new("chat-issues", &repo, &model, &session_id); // livro de uso (base da sessão ANTES do turno)
    let mut args: Vec<String> = vec![
        "-p".to_string(), prompt,
        "--output-format".to_string(), "json".to_string(),
        "--append-system-prompt".to_string(), sys,
        "--allowedTools".to_string(),
        "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*),Bash(git grep:*)".to_string(),
    ];
    args.extend(protect_args_repo(&repo)); // bypass ignora o allowedTools; negação vale
    args.push("--permission-mode".to_string());
    args.push("bypassPermissions".to_string());
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) { args.push("--model".to_string()); args.push(m); }
    if let Some(sid) = &session_id { if !sid.is_empty() { args.push("--resume".to_string()); args.push(sid.clone()); } }
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude_bin());
    cmd.args(&args).current_dir(&repo);
    detach_new_group(&mut cmd); // grupo próprio: o "parar" derruba o claude E o que ele tiver aberto
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let started = std::time::Instant::now();
    let child = cmd.spawn().map_err(|e| format!("falha ao rodar claude: {e}"))?;
    let pid = child.id() as i32;
    ISSUE_CHAT_PID.store(pid, std::sync::atomic::Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        if rx.recv_timeout(std::time::Duration::from_secs(600)).is_err() { signal_group(pid, procsig::KILL); }
    });
    let out = child.wait_with_output();
    let _ = tx.send(());
    let _ = watch.join();
    // só zera se ainda for o MEU pid (outra chamada pode ter começado)
    let _ = ISSUE_CHAT_PID.compare_exchange(pid, 0, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
    let out = out.map_err(|e| e.to_string())?;
    usage_ledger::record_claude_output(&tag, &out, started);
    if out.status.code().is_none() { return Err("ISSUE_CHAT_STOPPED".into()); }
    let v = claude_json(&out)?;
    Ok(AiChat { text: v["result"].as_str().unwrap_or("").to_string(), session_id: v["session_id"].as_str().unwrap_or("").to_string() })
}

static ISSUE_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// PARA a pesquisa em andamento da aba "Nova issue" (mata o grupo do claude).
#[tauri::command(async)]
fn issue_chat_stop() -> bool {
    stop_slot(&ISSUE_CHAT_PID) // mesmo efeito de antes + registra o pedido (chats fora do Claude não abrem processo novo)
}

const ISSUE_CHAT_PROMPT: &str = r#"Você monta ISSUES pro painel do time conversando com o dev, em português, no projeto aberto nesta pasta. O dev manda UMA ideia ou uma LISTA (várias linhas = várias issues). Seu trabalho é FECHAR AS ARESTAS de cada uma antes de criar: PESQUISE o código de verdade (Read/Grep/Glob/LS, git log/show/grep) — onde isso mora, o que já existe, o que está faltando, qual a causa provável — com PARCIMÔNIA (poucas leituras direcionadas por issue, nunca varredura do repo). Você NÃO edita nada.
Para cada issue produza: title (verbo no infinitivo + objeto específico, máx 80 chars), description (2-5 frases: o problema/pedido, ONDE no código — cite arquivo:linha quando achar — e a abordagem provável), requirements (2-5 critérios de aceite VERIFICÁVEIS), goal (critério de pronto em 1 frase), assignee (SÓ se o dev disser quem é o responsável; use o nome/e-mail exatamente como ele disse ou como aparece em `people` do contexto; senão ""), priority (só se o dev disser; use um dos valores de `priorities` do contexto), type (um dos `types` do contexto — ex.: bug quando for defeito; "" se o painel não tiver tipos), open (perguntas que SÓ o dev sabe responder e que mudam o escopo; [] se fechou).
Não invente: o que o código não responde vira pergunta em `open`. Pergunte POUCO e agrupado — no `say`, faça no máximo 1-3 perguntas por rodada, as que mais mudam o escopo, dizendo de qual issue é cada uma. Se a lista tiver itens duplicados ou que já existem no painel (veja `existing` no contexto), avise no `say` e marque `"skip": true` neles.
TAMANHO DA LISTA (diga no `say`, na 1ª frase, qual caminho tomou): se as linhas forem 3 ou mais FRENTES de UMA MESMA entrega (mesmo resultado pro usuário — ex.: cadastro, login social e recuperação de senha), proponha agrupar num ÉPICO: devolva a chave opcional `epic` = {"title":"nome curto","outcome":"1 frase: pra quem, o que muda e o sinal de que funcionou","doneWhen":["3 a 6 checagens que uma PESSOA roda sem abrir nenhuma issue"]} e abra o `say` com "Épico: <título> — …"; a ordem das issues é a ordem de build (a primeira é o caminho mais fino que atravessa tudo). Bugs soltos, itens sem relação entre si ou lista curta NÃO ganham `epic` (mande `"epic":null`) e o `say` abre com "Issues soltas: …". Na dúvida, sem épico. `epic` é ESTADO COMPLETO como `issues`: enquanto o agrupamento valer, repita o objeto inteiro em TODA rodada (perguntas, respostas e lotes); só mande `"epic":null` quando decidir desagrupar. O dev pode mandar "vira épico" ou "sem épico" — obedeça e diga que trocou. Se o contexto trouxer `epicSupport:false`, ainda proponha o `epic` quando fizer sentido: o app cita o épico no corpo das issues.
Responda SEMPRE E SOMENTE com um bloco ```json: {"say":"sua fala curta em markdown","chips":["0 a 8 respostas rápidas — se o say numera opções, todas elas, na ordem"],"epic":null,"issues":[{"title":"","description":"","requirements":[""],"goal":"","assignee":"","priority":"","type":"","open":[""],"skip":false}],"done":false}. `issues` traz SEMPRE a lista COMPLETA e atualizada (não só o que mudou), na ordem do dev — EXCETO quando a mensagem vier marcada com [LOTE k/n]: aí devolva em `issues` SÓ as issues daquele lote (o app junta) e guarde as perguntas menos importantes em `open` em vez de encher o `say`. Lista grande = pesquisa mais enxuta por item (1-2 buscas direcionadas cada). `done` só vira true quando nenhuma issue tem `open` pendente E o dev confirmar que pode criar. Se a mensagem for saudação ou ainda não houver nada concreto, responda direto sem usar ferramentas e com "issues":[]. JSON ESTRITAMENTE VÁLIDO: dentro das strings use \\n pra quebra de linha, escape aspas, e NUNCA coloque cercas ``` dentro de `say`/`description` (pra citar caminho, label ou trecho use `crase simples`). Nada de texto fora do bloco json."#;

const TRACKER_AI_PROMPT: &str = r#"Você configura a conexão do Starfork com um painel/tracker de issues a partir da DOCUMENTAÇÃO da API dele. Responda SOMENTE um JSON válido (sem markdown, sem comentários) neste formato:
{
 "name": "nome curto do painel",
 "baseUrl": "https://…",
 "headers": {"x-api-key": "{{secret.NOME_DA_CHAVE}}"},
 "secrets": [{"name": "NOME_DA_CHAVE", "hint": "onde o humano acha essa chave"}],
 "vars": [{"name": "team", "label": "Time", "value": "valor padrão da doc, se houver", "perUser": false}, {"name": "email", "label": "Seu e-mail no tracker", "value": "", "perUser": true}],
 "ops": {
  "list": {"method": "GET", "path": "/…", "query": {"team": "{{team}}", "limit": "{{limit}}", "offset": "{{offset}}"}, "body": null, "itemsPath": "caminho.ate.o.array", "totalPath": "total ou null", "pageSize": 100},
  "create": {"method": "POST", "path": "/…", "body": {"title": "{{title}}", "description": "{{description}}"}, "resultPath": "objeto da issue criada ou vazio"},
  "updateStatus": {"method": "POST", "path": "/…", "body": {"code": "{{code}}", "status": "{{status}}", "block_reason": "{{reason}}"}},
  "assign": {"method": "POST", "path": "/…", "body": {"code": "{{code}}", "assignee_email": "{{assignee}}"}},
  "comments": null,
  "addComment": null,
  "addChild": {"method": "POST", "path": "/…/{{parent}}/…", "body": {"child": "{{child}}"}},
  "addBlockedBy": {"method": "POST", "path": "/…/{{code}}/…", "body": {"blocker": "{{blocker}}"}}
 },
 "fields": {"id": "id", "code": "code", "title": "title", "description": "description", "status": "status", "assignee": "campo com o ID de quem está com a issue ou null", "assigneeName": "campo com o NOME do responsável (ex.: assignee_name) ou null", "assigneeEmail": "campo com o e-mail do responsável ou null", "createdBy": "campo com o nome/e-mail de quem criou ou null", "priority": "priority ou null", "tags": "tags ou null", "createdAt": "created_at", "updatedAt": "updated_at", "url": "campo com link web ou null", "commentCount": "campo ou null"},
 "urlTemplate": "https://…/{{code}} se a doc der um link web por issue, senão vazio",
 "statuses": [{"id": "valor exato na API", "label": "rótulo em português", "kind": "todo|doing|review|blocked|done (review = em revisão/code review, se a API tiver esse status)"}],
 "assigneeFormat": "email|id|name — o que a API espera em {{assignee}}",
 "priorities": ["valores aceitos em {{priority}}, na ordem da mais alta pra mais baixa; [] se a doc não listar"],
 "types": ["valores aceitos em {{type}} (ex.: task, bug); [] se não houver"],
 "notes": "1-3 frases: o que NÃO deu pra mapear (ex.: API não expõe comentários)"
}
Regras: (1) NUNCA escreva o valor real de uma chave, mesmo que apareça na doc — só {{secret.NOME}} (NOME em MAIÚSCULAS_COM_UNDERSCORE, use o nome que a doc usa). (2) Placeholders disponíveis: os "vars" que você declarar, e por operação — create: {{title}} {{description}} {{goal}} {{assignee}} {{priority}} {{type}} {{parent}} {{blockedBy}} (use {{assignee}}/{{priority}}/{{type}} no body do create SÓ se a doc aceitar responsável/prioridade/tipo na criação; {{parent}} = código/id da issue-mãe e {{blockedBy}} = códigos das issues que bloqueiam, separados por vírgula — SÓ se a API aceitar pai/bloqueio na criação; campo vazio é omitido do envio); addChild (vincular uma issue como FILHA de outra quando a hierarquia é uma chamada à parte — ex.: sub-issues, parent link; senão null): {{parent}} {{parentId}} {{child}} {{childId}}; addBlockedBy (marcar que UMA issue é bloqueada por outra, quando é chamada à parte; senão null): {{code}} {{id}} {{blocker}} {{blockerId}}; updateStatus: {{code}} {{id}} {{status}} {{reason}} ({{reason}} = motivo do bloqueio, só se a doc tiver); assign (trocar o responsável de UMA issue — só se a doc permitir; senão null): {{code}} {{id}} {{assignee}}; comments/addComment: {{code}} {{id}} {{text}}; list: {{limit}} {{offset}} {{page}}. Em path/query/body. (3) "ops.comments" (listar comentários de UMA issue: itemsPath + "fields":{"author","text","createdAt"}) e "ops.addComment" só se a doc tiver; senão null. (4) statuses na ORDEM do fluxo; kind: todo=não iniciada, doing=em andamento, blocked=bloqueada, done=concluída. (5) vars perUser=true para o que muda por pessoa (e-mail, usuário). (6) Não invente endpoint: o que a doc não cobre fica null. (7) "types": liste os valores exatos que a API aceita; se houver um tipo pra ÉPICO, o nome dele precisa conter "epic", "épico" ou "initiative" (o app reconhece pelo nome e publica a issue-mãe com ele; as filhas vão com o tipo que contém "story", "task" ou "tarefa"; sem match, vai sem tipo)."#;

/// Lista as skills disponíveis (pessoais em ~/.claude/skills + do projeto em
/// <repo>/.claude/skills), marcando quais estão ATIVAS pra este repo.
#[tauri::command(async)]
fn list_skills(state: State<AppState>) -> Result<serde_json::Value, String> {
    let home = home_dir_s();
    let mut items: Vec<(String, String, String)> = Vec::new();
    scan_skills_dir(&PathBuf::from(&home).join(".claude").join("skills"), "pessoal", &mut items);
    if let Ok(repo) = repo_of(&state) {
        scan_skills_dir(&repo.join(".claude").join("skills"), "projeto", &mut items);
    }
    // nomes ativos (do <repo>/.cardume/skills.json)
    let mut active: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(p) = skills_json_path(&state) {
        if let Ok(txt) = std::fs::read_to_string(&p) {
            if let Ok(serde_json::Value::Array(a)) = serde_json::from_str::<serde_json::Value>(&txt) {
                for it in a { if let Some(n) = it.get("name").and_then(|x| x.as_str()) { active.insert(n.to_string()); } }
            }
        }
    }
    items.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let arr: Vec<serde_json::Value> = items.into_iter().map(|(n, d, s)| {
        let is_active = active.contains(&n);
        serde_json::json!({ "name": n, "description": d, "source": s, "active": is_active })
    }).collect();
    Ok(serde_json::json!(arr))
}

/// Grava as skills ativas do repo (o motor injeta no contexto do agente).
#[tauri::command(async)]
fn set_active_skills(state: State<AppState>, skills: serde_json::Value) -> Result<(), String> {
    let p = skills_json_path(&state)?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&skills).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(())
}

/// Anda a árvore procurando pastas que contêm SKILL.md (cada uma é uma skill).
fn walk_skills(dir: &std::path::Path, depth: usize, out: &mut Vec<(String, String, PathBuf)>) {
    if depth > 4 { return; }
    let md = dir.join("SKILL.md");
    if md.is_file() {
        if let Some((n, d)) = parse_skill_md(&md) { out.push((n, d, dir.to_path_buf())); }
        return; // uma skill não contém outra
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() { continue; }
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if name.starts_with('.') || name == "node_modules" || name == "target" { continue; }
            walk_skills(&p, depth + 1, out);
        }
    }
}

fn skill_name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
fn skills_root() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".claude").join("skills")
}

/// Cria uma skill nova na biblioteca pessoal (~/.claude/skills/<nome>/SKILL.md).
#[tauri::command(async)]
fn create_skill(name: String, description: String, body: String) -> Result<String, String> {
    let n = name.trim().to_lowercase().replace(' ', "-");
    if !skill_name_ok(&n) { return Err("nome inválido — use letras, números e hífen".into()); }
    let dir = skills_root().join(&n);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let desc = description.trim().replace('\n', " ");
    let content = format!("---\nname: {n}\ndescription: {desc}\n---\n\n{}\n", body.trim());
    std::fs::write(dir.join("SKILL.md"), content).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Importa uma skill colando o conteúdo do SKILL.md (o nome sai do frontmatter).
#[tauri::command(async)]
fn import_skill_md(content: String) -> Result<String, String> {
    let tmp = std::env::temp_dir().join("cardume-import-skill.md");
    std::fs::write(&tmp, &content).map_err(|e| e.to_string())?;
    let name = parse_skill_md(&tmp).map(|(n, _)| n).ok_or("SKILL.md inválido (sem frontmatter name)")?;
    let _ = std::fs::remove_file(&tmp);
    let n = name.trim().to_lowercase().replace(' ', "-");
    if !skill_name_ok(&n) { return Err("nome (frontmatter) inválido".into()); }
    let dir = skills_root().join(&n);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("SKILL.md"), &content).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Clona um repo git e (a) sem `picks` → lista as skills achadas (dry-run);
/// (b) com `picks` → copia as escolhidas pra ~/.claude/skills/. Muitas skills
/// são distribuídas como repo (às vezes vários SKILL.md no mesmo repo).
#[tauri::command(async)]
fn git_skills(url: String, branch: Option<String>, subpath: Option<String>, picks: Option<Vec<String>>) -> Result<serde_json::Value, String> {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("git@")) {
        return Err("URL inválida (use https:// ou git@)".into());
    }
    let tmp = std::env::temp_dir().join(format!("cardume-skillrepo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let mut c = Command::new("git");
    c.args(["clone", "--depth", "1"]);
    if let Some(b) = branch.as_ref().filter(|s| !s.trim().is_empty()) { c.args(["-b", b.trim()]); }
    c.arg(&url).arg(&tmp);
    let out = output_timeout(c, 120)?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("git clone falhou: {}", String::from_utf8_lossy(&out.stderr).chars().take(220).collect::<String>()));
    }
    let base = match subpath.as_ref().filter(|s| !s.trim().is_empty()) {
        Some(sp) => tmp.join(sp.trim().trim_matches('/')),
        None => tmp.clone(),
    };
    // procura SKILL.md recursivamente (repos guardam em skills/<nome>/, document-skills/<nome>/, etc.)
    let mut found: Vec<(String, String, PathBuf)> = Vec::new();
    walk_skills(&base, 0, &mut found);
    let result = if let Some(ps) = picks.filter(|v| !v.is_empty()) {
        let root = skills_root();
        std::fs::create_dir_all(&root).ok();
        let mut done: Vec<String> = Vec::new();
        for (n, _d, dir) in &found {
            if !ps.contains(n) { continue; }
            let dst = root.join(n);
            let _ = std::fs::remove_dir_all(&dst);
            let mut cp = Command::new("cp");
            cp.arg("-R").arg(dir).arg(&dst);
            if output_timeout(cp, 60).map(|o| o.status.success()).unwrap_or(false) {
                let _ = std::fs::write(dst.join(".git-origin"), &url); // pra oferecer "atualizar" depois
                done.push(n.clone());
            }
        }
        serde_json::json!({ "imported": done })
    } else {
        serde_json::json!({ "found": found.iter().map(|(n, d, _)| serde_json::json!({"name": n, "description": d})).collect::<Vec<_>>() })
    };
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(result)
}

/// Preferências do app (não-segredos) em ~/.constellation/settings.json.
fn settings_path() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".constellation").join("settings.json")
}
fn setting_get(key: &str) -> Option<String> {
    let content = std::fs::read_to_string(settings_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&content).ok()?;
    match v.get(key)? {
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}
#[tauri::command(async)]
fn read_settings() -> Result<String, String> {
    Ok(std::fs::read_to_string(settings_path()).unwrap_or_else(|_| "{}".into()))
}
#[tauri::command(async)]
fn write_setting(key: String, value: String) -> Result<(), String> {
    let p = settings_path();
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let mut v: serde_json::Value = std::fs::read_to_string(&p).ok()
        .and_then(|c| serde_json::from_str(&c).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !v.is_object() { v = serde_json::json!({}); }
    if let Some(obj) = v.as_object_mut() { obj.insert(key, serde_json::Value::String(value)); }
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())).map_err(|e| e.to_string())?;
    Ok(())
}

/// Baixa um anexo do celular (Storage task-refs) pra .cardume/refs da worktree
/// da tarefa — o agente recebe o caminho e ABRE a imagem.
#[tauri::command(async)]
fn fetch_task_ref(state: State<AppState>, task_id: String, url: String, anon: String, token: String, path: String) -> Result<String, String> {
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

/// Política de obrigatoriedade DO REPO (.cardume/policy.json) — a "Definition of
/// Done" que o formulário e o motor respeitam. Sem arquivo → defaults sensatos.
/// Campos: minRequirements, proofRequired, testsRequired, docRequired, costWarn.
#[tauri::command(async)]
fn read_policy(state: State<AppState>) -> serde_json::Value {
    // devolve SÓ o que o REPO define — o JS monta a cadeia completa:
    // padrão do produto < política da ORG (nuvem) < .cardume do repo
    let mut repo_pol = serde_json::json!({});
    let mut guide = serde_json::Value::Null;
    if let Ok(repo) = repo_of(&state) {
        if let Ok(txt) = std::fs::read_to_string(PathBuf::from(&repo).join(".cardume").join("policy.json")) {
            if let Ok(user) = serde_json::from_str::<serde_json::Value>(&txt) {
                if user.is_object() { repo_pol = user; }
            }
        }
        if let Ok(g) = std::fs::read_to_string(PathBuf::from(&repo).join(".cardume").join("SPEC.md")) {
            guide = serde_json::json!(g.chars().take(1800).collect::<String>());
        }
    }
    serde_json::json!({ "repoPolicy": repo_pol, "repoGuide": guide })
}

/// Completa a SPEC da Nova demanda numa tacada só (sem conversa): pega o que o
/// humano já digitou e devolve título/objetivo/entregáveis/requisitos BEM
/// FORMADOS. Substitui o assistente lateral (frágil demais).
#[tauri::command(async)]
fn ai_spec(state: State<AppState>, title: String, objective: String, kind: String, guide: Option<String>) -> Result<serde_json::Value, String> {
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

// ---------- previsão de tempo e tokens (montar conversando) ----------
/// Haiku classifica cada requisito/entregável em P/M/G. Devolve UM item por
/// entrada, na mesma ordem; tamanho inválido/ausente → M. Falha → Err (o front
/// trata tudo como M e segue — nunca bloqueia criar a tarefa).
#[tauri::command(async)]
fn ai_estimate(state: State<AppState>, title: String, objective: String, items: Vec<String>, model: Option<String>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    if items.is_empty() {
        return Ok(serde_json::json!([]));
    }
    let list = items.iter().enumerate().map(|(i, t)| format!("{}. {}", i + 1, t.chars().take(300).collect::<String>())).collect::<Vec<_>>().join("\n");
    let prompt = format!(
        "Você estima o TAMANHO de trabalho de cada item de uma tarefa de engenharia que um agente de código (modelo {}) vai executar neste repositório. Responda só pelo texto abaixo, sem abrir arquivos.\n\
         Tamanhos: P = pequeno (1 arquivo, mudança localizada), M = médio (poucos arquivos, lógica nova moderada), G = grande (vários arquivos/camadas, lógica nova extensa ou migração).\n\
         Responda SOMENTE um objeto JSON (sem cerca de código, sem texto fora):\n\
         {{\"items\": [{{\"size\": \"P\"|\"M\"|\"G\", \"files\": number, \"why\": string}}]}}\n\
         com EXATAMENTE {} itens, na MESMA ordem da lista. files = estimativa de arquivos tocados. why = até 12 palavras em pt-BR.\n\n\
         Título: {title}\nObjetivo: {objective}\nItens:\n{list}",
        model.unwrap_or_else(|| "padrão".into()),
        items.len()
    );
    let raw = ai_once::ai_once_as("previsao", Some(std::path::Path::new(&repo)), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Rapido, claude_model: Some("claude-haiku-4-5-20251001"), claude_extra: &[], cwd: Some(&repo), secs: 45 })?;
    let s = raw.find('{').and_then(|a| raw.rfind('}').map(|b| &raw[a..=b])).ok_or("resposta sem JSON")?;
    let v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("JSON inválido da IA: {e}"))?;
    let arr = v["items"].as_array().cloned().unwrap_or_default();
    let res: Vec<serde_json::Value> = (0..items.len())
        .map(|i| {
            let x = arr.get(i).cloned().unwrap_or(serde_json::Value::Null);
            let size = x["size"].as_str().map(|s| s.trim().to_uppercase()).filter(|s| s == "P" || s == "M" || s == "G").unwrap_or_else(|| "M".into());
            let files = x["files"].as_i64().unwrap_or(0).clamp(0, 200);
            let why = x["why"].as_str().unwrap_or("").chars().take(160).collect::<String>();
            serde_json::json!({ "size": size, "files": files, "why": why })
        })
        .collect();
    Ok(serde_json::Value::Array(res))
}

/// Histórico real do repo pra calibrar a previsão: uma linha por tarefa com custo>0,
/// com quebra por papel. `points` vem da previsão salva (soma P=1/M=3/G=8), se houver.
#[tauri::command(async)]
fn estimate_history(state: State<AppState>) -> Result<serde_json::Value, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let mut stmt = conn
        .prepare("SELECT t.id, t.model, t.status, t.spec_json, c.role, SUM(c.usd), SUM(c.in_tok), SUM(c.out_tok), COALESCE(SUM(c.ms),0) FROM cost c JOIN task t ON t.id=c.task_id GROUP BY t.id, c.role")
        .or_else(|_| conn.prepare("SELECT t.id, t.model, t.status, t.spec_json, c.role, SUM(c.usd), SUM(c.in_tok), SUM(c.out_tok), 0 FROM cost c JOIN task t ON t.id=c.task_id GROUP BY t.id, c.role"))
        .map_err(|e| e.to_string())?;
    type Row = (String, Option<String>, String, Option<String>, Option<String>, f64, i64, i64, i64);
    let rows: Vec<Row> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))
        .and_then(|rows| rows.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    let mut order: Vec<String> = Vec::new();
    let mut by: std::collections::HashMap<String, serde_json::Value> = std::collections::HashMap::new();
    for (id, model, status, spec, role, usd, inp, outp, ms) in rows {
        let e = by.entry(id.clone()).or_insert_with(|| {
            order.push(id.clone());
            let sp: serde_json::Value = spec.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(serde_json::Value::Null);
            let n = sp["requirements"].as_array().map(|a| a.len()).unwrap_or(0) + sp["deliverables"].as_array().map(|a| a.len()).unwrap_or(0);
            let points = conn
                .query_row("SELECT json FROM estimate WHERE task_id=?1", params![id], |r| r.get::<_, String>(0))
                .ok()
                .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
                .and_then(|j| j["points"].as_f64())
                .map(|p| serde_json::json!(p))
                .unwrap_or(serde_json::Value::Null);
            serde_json::json!({ "taskId": id, "model": model, "status": status, "nReq": n.max(1), "points": points, "usd": 0.0, "inTok": 0, "outTok": 0, "ms": 0, "roles": [] })
        });
        e["usd"] = serde_json::json!(e["usd"].as_f64().unwrap_or(0.0) + usd);
        e["inTok"] = serde_json::json!(e["inTok"].as_i64().unwrap_or(0) + inp);
        e["outTok"] = serde_json::json!(e["outTok"].as_i64().unwrap_or(0) + outp);
        e["ms"] = serde_json::json!(e["ms"].as_i64().unwrap_or(0) + ms);
        if let Some(a) = e["roles"].as_array_mut() {
            a.push(serde_json::json!({ "role": role.unwrap_or_else(|| "builder".into()), "usd": usd, "inTok": inp, "outTok": outp, "ms": ms }));
        }
    }
    let out: Vec<serde_json::Value> = order
        .into_iter()
        .filter_map(|id| by.remove(&id))
        .filter(|t| t["usd"].as_f64().unwrap_or(0.0) > 0.0)
        .collect();
    Ok(serde_json::Value::Array(out))
}

/// Grava a previsão exibida no planner junto da tarefa recém-criada.
#[tauri::command(async)]
fn save_estimate(state: State<AppState>, task_id: String, json: String) -> Result<(), String> {
    serde_json::from_str::<serde_json::Value>(&json).map_err(|e| format!("previsão inválida: {e}"))?;
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    let _ = conn.execute("CREATE TABLE IF NOT EXISTS estimate (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, created_at INTEGER NOT NULL)", []);
    conn.execute(
        "INSERT INTO estimate(task_id,json,created_at) VALUES(?1,?2,?3) ON CONFLICT(task_id) DO UPDATE SET json=?2, created_at=?3",
        params![task_id, json, now_ms()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Previsão salva da tarefa (ou None — tarefa sem previsão → sem chip).
#[tauri::command(async)]
fn get_estimate(state: State<AppState>, task_id: String) -> Result<Option<String>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let r = conn.query_row("SELECT json FROM estimate WHERE task_id=?1", params![task_id], |row| row.get::<_, String>(0));
    Ok(r.ok())
}

// ---------- Revisão por requisito: o que VOCÊ decidiu (aceito por requisito, manter/desfazer trecho fora) ----------
// Tabela própria (não o spec_json): o orquestrador regrava o spec inteiro em alguns pontos e apagaria o aceite.
const REVIEW_STATE_SQL: &str = "CREATE TABLE IF NOT EXISTS task_review_state (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, updated_at INTEGER NOT NULL)";
fn review_state_write(conn: &Connection, task_id: &str, json: &str) -> Result<(), String> {
    if json.len() > 512 * 1024 { return Err("estado da revisão grande demais".into()); }
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("estado da revisão inválido: {e}"))?;
    if !v.is_object() { return Err("estado da revisão inválido: esperado um objeto".into()); }
    let _ = conn.execute(REVIEW_STATE_SQL, []);
    conn.execute(
        "INSERT INTO task_review_state(task_id,json,updated_at) VALUES(?1,?2,?3) ON CONFLICT(task_id) DO UPDATE SET json=?2, updated_at=?3",
        params![task_id, json, now_ms()],
    ).map_err(|e| e.to_string())?;
    Ok(())
}
fn review_state_read(conn: &Connection, task_id: &str) -> Option<String> {
    conn.query_row("SELECT json FROM task_review_state WHERE task_id=?1", params![task_id], |row| row.get::<_, String>(0)).ok()
}
/// Grava o estado da revisão da tarefa (JSON objeto: { acc: {req: {at, sig}}, out: {trecho: "keep"|"undo"} }).
#[tauri::command(async)]
fn review_state_set(state: State<AppState>, task_id: String, json: String) -> Result<(), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
    review_state_write(&conn, &task_id, &json)
}
/// Estado da revisão (None = a pessoa ainda não decidiu nada nesta tarefa; banco sem a tabela também).
#[tauri::command(async)]
fn review_state_get(state: State<AppState>, task_id: String) -> Result<Option<String>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    Ok(review_state_read(&conn, &task_id))
}

#[cfg(test)]
mod review_state_tests {
    use super::{review_state_read, review_state_write};
    use rusqlite::Connection;
    #[test]
    fn grava_le_e_recusa_lixo() {
        let c = Connection::open_in_memory().unwrap();
        assert_eq!(review_state_read(&c, "t1"), None, "sem tabela: None, sem erro");
        review_state_write(&c, "t1", r#"{"acc":{"a":{"at":1,"sig":"x"}}}"#).unwrap();
        assert_eq!(review_state_read(&c, "t1").as_deref(), Some(r#"{"acc":{"a":{"at":1,"sig":"x"}}}"#));
        review_state_write(&c, "t1", r#"{"acc":{}}"#).unwrap();
        assert_eq!(review_state_read(&c, "t1").as_deref(), Some(r#"{"acc":{}}"#), "upsert");
        assert!(review_state_write(&c, "t1", "nao é json").is_err());
        assert!(review_state_write(&c, "t1", "[1,2]").is_err(), "só objeto");
        assert_eq!(review_state_read(&c, "t2"), None);
    }
}

// ---------- APNs: push REAL pro iPhone (app fechado) ----------
// JWT ES256 assinado com a key .p8 da conta Apple (openssl faz a assinatura;
// aqui só convertemos DER→JOSE). Token cacheado por ~40min como a Apple pede.
fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 { out.push(T[(n >> 6) as usize & 63] as char); }
        if chunk.len() > 2 { out.push(T[n as usize & 63] as char); }
    }
    out
}
fn der_to_jose(der: &[u8]) -> Option<[u8; 64]> {
    // SEQUENCE { INTEGER r, INTEGER s } → r||s com 32 bytes cada
    let mut i = 2usize; // 0x30 len
    if der.first() != Some(&0x30) { return None; }
    if der[1] & 0x80 != 0 { i = 2 + (der[1] & 0x7f) as usize; }
    let mut out = [0u8; 64];
    for half in 0..2 {
        if der.get(i) != Some(&0x02) { return None; }
        let l = *der.get(i + 1)? as usize;
        let mut v = &der[i + 2..i + 2 + l];
        while v.len() > 32 && v[0] == 0 { v = &v[1..]; }
        if v.len() > 32 { return None; }
        out[half * 32 + (32 - v.len())..half * 32 + 32].copy_from_slice(v);
        i += 2 + l;
    }
    Some(out)
}
static APNS_JWT: std::sync::OnceLock<std::sync::Mutex<(String, std::time::Instant)>> = std::sync::OnceLock::new();
fn apns_jwt() -> Result<String, String> {
    let cell = APNS_JWT.get_or_init(|| std::sync::Mutex::new((String::new(), std::time::Instant::now() - std::time::Duration::from_secs(3600))));
    let mut g = cell.lock().unwrap_or_else(|e| e.into_inner());
    if !g.0.is_empty() && g.1.elapsed().as_secs() < 2400 {
        return Ok(g.0.clone());
    }
    let home = home_dir_s();
    let key = std::env::var("CONSTELLATION_APNS_KEY").unwrap_or(format!("{home}/.constellation/AuthKey_AC5R9Y7ZYS.p8"));
    let kid = std::env::var("CONSTELLATION_APNS_KID").unwrap_or("AC5R9Y7ZYS".into());
    let team = std::env::var("CONSTELLATION_APNS_TEAM").unwrap_or("SUB6889LA9".into());
    if !PathBuf::from(&key).exists() {
        return Err(format!("key APNs não encontrada em {key}"));
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let head = b64url(format!("{{\"alg\":\"ES256\",\"kid\":\"{kid}\"}}").as_bytes());
    let claims = b64url(format!("{{\"iss\":\"{team}\",\"iat\":{now}}}").as_bytes());
    let input = format!("{head}.{claims}");
    let tmp = std::env::temp_dir().join("apns-signing-input");
    std::fs::write(&tmp, &input).map_err(|e| e.to_string())?;
    let out = Command::new("openssl")
        .args(["dgst", "-sha256", "-sign", &key])
        .arg(&tmp)
        .output()
        .map_err(|e| format!("openssl: {e}"))?;
    if !out.status.success() {
        return Err(format!("assinatura APNs falhou: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let jose = der_to_jose(&out.stdout).ok_or("assinatura DER inesperada")?;
    let jwt = format!("{input}.{}", b64url(&jose));
    *g = (jwt.clone(), std::time::Instant::now());
    Ok(jwt)
}

/// Manda um push APNs pro device (sandbox por padrão; CONSTELLATION_APNS_PROD=1 → produção).
#[tauri::command(async)]
fn apns_push(token: String, title: String, body: String, category: Option<String>, task_id: Option<String>, question_id: Option<String>) -> Result<String, String> {
    let jwt = apns_jwt()?;
    let host = if std::env::var("CONSTELLATION_APNS_PROD").ok().as_deref() == Some("1") { "api.push.apple.com" } else { "api.sandbox.push.apple.com" };
    let payload = serde_json::json!({
        "aps": {
            "alert": { "title": title, "body": body },
            "sound": "default",
            "category": category.unwrap_or_default(),
            "thread-id": task_id.clone().unwrap_or_default(),
        },
        "taskId": task_id.unwrap_or_default(),
        "questionId": question_id.unwrap_or_default(),
    });
    let mut cmd = Command::new("curl");
    cmd.args([
        "-s", "-o", "/dev/null", "-w", "%{http_code}",
        "--http2", "-X", "POST",
        "-H", &format!("authorization: bearer {jwt}"),
        "-H", "apns-topic: dev.constellation.mobile",
        "-H", "apns-push-type: alert",
        "-H", "apns-priority: 10",
        "-d", &payload.to_string(),
        &format!("https://{host}/3/device/{token}"),
    ]);
    let out = output_timeout(cmd, 20)?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if code == "200" { Ok(code) } else { Err(format!("APNs respondeu {code}")) }
}

/// Instalação de DESENVOLVIMENTO (CARDUME_CLI apontando pro fonte, ou a marca
/// dev-source.json que o deploy-local.sh grava no .app)? O updater se esconde nela —
/// atualizar por cima destruiria o ambiente do Douglas — e "Publicar release" aparece.
#[tauri::command(async)]
fn is_dev_install() -> bool {
    release::dev_source().is_some()
}

/// Destino do update: instala no lugar, exceto o rename único Constellation.app →
/// Starfork.app (quando o zip traz Starfork.app e esse irmão ainda não existe).
/// Bundle id igual → dados e permissões seguem.
fn update_dest(cur_app: &std::path::Path, new_app: &std::path::Path) -> PathBuf {
    let name = |p: &std::path::Path| p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string());
    let sib = cur_app.with_file_name("Starfork.app");
    if name(cur_app).as_deref() == Some("Constellation.app")
        && name(new_app).as_deref() == Some("Starfork.app")
        && !sib.exists()
    {
        return sib;
    }
    cur_app.to_path_buf()
}

/// Plano Grátis (F1): canal PÚBLICO de atualização, pra quem está sem conta — o latest.json dos downloads da landing no
/// GitHub Releases (mesmo formato do bucket privado). Pelo Rust porque o github.com responde 302 sem CORS (o fetch do
/// WebView não segue). URL FIXA (nada vindo do front). 404/sem rede/qualquer falha → "" (o front fica em silêncio).
const UPD_PUB_MANIFEST: &str = "https://github.com/douglaspoa/multi-agents-and-branches/releases/latest/download/latest.json";
#[tauri::command(async)]
fn update_manifest_public() -> String {
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--max-time", "15", "--max-filesize", "65536", UPD_PUB_MANIFEST]);
    match output_timeout(c, 20) {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => String::new(),
    }
}

/// Auto-update estilo Claude: baixa o zip (URL assinada), troca o .app em
/// disco e relança. curl/ditto não aplicam quarantine → abre sem Gatekeeper.
#[tauri::command(async)]
fn apply_update(url: String) -> Result<(), String> {
    // E8: o pacote do canal é um .app zipado (ditto/cp -R) — só serve no Mac
    if !cfg!(target_os = "macos") {
        return Err("a atualização automática só existe no Mac por enquanto — baixe a versão nova em starfork.com.br".to_string());
    }
    if !url.starts_with("https://") {
        return Err("url inválida".to_string());
    }
    let tmp = std::env::temp_dir().join("constellation-update");
    let zip = update_download(&tmp, &url)?;
    let new_app = update_extract(&tmp, &zip)?;
    update_swap_relaunch(&tmp, &new_app)
}

/// baixa o zip pra uma pasta limpa (com teto de tempo: rede pendurada não trava o "atualizar" pra sempre)
fn update_download(tmp: &Path, url: &str) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(tmp);
    std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let zip = tmp.join("update.zip");
    let dl = Command::new("curl").args(["-fsSL", "--max-time", "900", "-o"]).arg(&zip).arg(url).output().map_err(|e| e.to_string())?;
    if !dl.status.success() {
        return Err(format!("download falhou: {}", String::from_utf8_lossy(&dl.stderr)));
    }
    Ok(zip)
}

/// descompacta e acha o .app extraído
fn update_extract(tmp: &Path, zip: &Path) -> Result<PathBuf, String> {
    let ux = Command::new("ditto").args(["-xk"]).arg(zip).arg(tmp).output().map_err(|e| e.to_string())?;
    if !ux.status.success() {
        return Err(format!("descompactação falhou: {}", String::from_utf8_lossy(&ux.stderr)));
    }
    std::fs::read_dir(tmp).map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().map(|x| x == "app").unwrap_or(false))
        .ok_or_else(|| "zip sem .app dentro".to_string())
}

/// bundle em execução: Contents/MacOS/exe → sobe 3
fn update_current_app() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cur_app = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent())
        .ok_or("não achei o bundle atual")?.to_path_buf();
    if cur_app.extension().map(|x| x != "app").unwrap_or(true) {
        return Err("instalação não-bundle — atualize manualmente".to_string());
    }
    Ok(cur_app)
}

/// troca o .app em disco (com rollback) e relança
fn update_swap_relaunch(tmp: &Path, new_app: &Path) -> Result<(), String> {
    let cur_app = update_current_app()?;
    let dest = update_dest(&cur_app, new_app);
    let backup = cur_app.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&backup);
    std::fs::rename(&cur_app, &backup).map_err(|e| format!("não consegui mover o app atual: {e}"))?;
    let cp = Command::new("cp").arg("-R").arg(new_app).arg(&dest).output().map_err(|e| e.to_string())?;
    if !cp.status.success() {
        if dest != cur_app { let _ = std::fs::remove_dir_all(&dest); }
        let _ = std::fs::rename(&backup, &cur_app); // rollback
        return Err(format!("cópia falhou: {}", String::from_utf8_lossy(&cp.stderr)));
    }
    let _ = std::fs::remove_dir_all(&backup);
    let _ = std::fs::remove_dir_all(tmp);
    if dest != cur_app {
        // caminho novo: registra no LaunchServices (best-effort, igual ao deploy-local.sh)
        let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
            .arg("-f").arg(&dest).output();
    }
    // relança a versão nova e sai
    let _ = Command::new("open").arg("-n").arg(&dest).spawn();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(600));
        std::process::exit(0);
    });
    Ok(())
}

/// Plano Grátis: o zip PÚBLICO (downloads da landing no GitHub Releases). URL constante — o front não escolhe nada.
const UPD_PUB_ZIP: &str = "https://github.com/douglaspoa/multi-agents-and-branches/releases/latest/download/Starfork-portable.zip";

/// TeamIdentifier de um bundle assinado (`codesign -dv` escreve no stderr). None = sem assinatura / "not set".
fn codesign_team(app: &Path) -> Option<String> {
    let o = Command::new("codesign").arg("-dv").arg(app).output().ok()?;
    team_from_codesign(&String::from_utf8_lossy(&o.stderr))
}
fn team_from_codesign(txt: &str) -> Option<String> {
    txt.lines().find_map(|l| l.trim().strip_prefix("TeamIdentifier="))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && t != "not set")
}
/// as checagens do zip público, em ordem: tamanho igual ao do manifesto (corrida manifesto × zip), assinatura válida e o
/// MESMO time do app que está rodando (lido do próprio bundle, nunca fixo no código)
fn update_pub_size(zip_len: u64, size: u64) -> Result<(), String> {
    if size == 0 || zip_len != size { return Err(format!("tamanho do zip ({zip_len}) diferente do manifesto ({size})")); }
    Ok(())
}
fn update_pub_check(zip_len: u64, size: u64, sig_ok: bool, team_new: Option<&str>, team_cur: Option<&str>) -> Result<(), String> {
    update_pub_size(zip_len, size)?;
    if !sig_ok { return Err("codesign --verify falhou no .app baixado".into()); }
    match (team_new, team_cur) {
        (Some(a), Some(b)) if a == b => Ok(()),
        (a, b) => Err(format!("time da assinatura não confere (baixado {:?} × atual {:?})", a, b)),
    }
}

/// Atualização do canal PÚBLICO (sem conta). Qualquer checagem que falhar: aborta EM SILÊNCIO (Ok(false)) e registra no
/// log — nada é trocado. Ok(true) = trocou e vai relançar.
#[tauri::command(async)]
fn apply_update_public(size: u64) -> Result<bool, String> {
    if !cfg!(target_os = "macos") { return Ok(false); }
    let tmp = std::env::temp_dir().join("constellation-update-pub");
    let abort = |why: String| -> Result<bool, String> {
        web_log(format!("[atualização pública] abortada: {why}"));
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("constellation-update-pub"));
        Ok(false)
    };
    let zip = match update_download(&tmp, UPD_PUB_ZIP) { Ok(z) => z, Err(e) => return abort(e) };
    let zip_len = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    if let Err(e) = update_pub_size(zip_len, size) { return abort(e); } // antes de descompactar: corrida manifesto × zip
    let new_app = match update_extract(&tmp, &zip) { Ok(a) => a, Err(e) => return abort(e) };
    let cur_app = match update_current_app() { Ok(a) => a, Err(e) => return abort(e) };
    let sig_ok = Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new_app).output().map(|o| o.status.success()).unwrap_or(false);
    let (tn, tc) = (codesign_team(&new_app), codesign_team(&cur_app));
    if let Err(e) = update_pub_check(zip_len, size, sig_ok, tn.as_deref(), tc.as_deref()) { return abort(e); }
    match update_swap_relaunch(&tmp, &new_app) { Ok(()) => Ok(true), Err(e) => abort(e) }
}
#[cfg(test)]
mod update_pub_tests {
    use super::*;
    #[test]
    fn team_do_codesign() {
        assert_eq!(team_from_codesign("Executable=/x\nIdentifier=dev.starfork\nTeamIdentifier=AB12CD34EF\nSealed Resources=none"), Some("AB12CD34EF".into()));
        assert_eq!(team_from_codesign("TeamIdentifier=not set"), None);
        assert_eq!(team_from_codesign("code object is not signed at all"), None);
    }
    #[test]
    fn checagens_do_zip_publico() {
        assert!(update_pub_check(10, 10, true, Some("T1"), Some("T1")).is_ok());
        assert!(update_pub_check(9, 10, true, Some("T1"), Some("T1")).is_err(), "corrida manifesto × zip");
        assert!(update_pub_check(10, 0, true, Some("T1"), Some("T1")).is_err(), "manifesto sem size");
        assert!(update_pub_check(10, 10, false, Some("T1"), Some("T1")).is_err(), "assinatura inválida");
        assert!(update_pub_check(10, 10, true, Some("T2"), Some("T1")).is_err(), "outro time");
        assert!(update_pub_check(10, 10, true, None, None).is_err(), "sem assinatura dos dois lados");
        assert!(UPD_PUB_ZIP.starts_with("https://github.com/douglaspoa/multi-agents-and-branches/releases/latest/download/"));
    }
}

static PROJECT_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static ORQ_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// PARA a resposta em andamento do Chat do projeto (mata o grupo do claude → PROJECT_CHAT_STOPPED).
#[tauri::command(async)]
fn project_chat_stop() -> Result<bool, String> { Ok(stop_slot(&PROJECT_CHAT_PID)) }

/// PARA a resposta em andamento da conversa com o orquestrador (→ ORQ_CHAT_STOPPED).
#[tauri::command(async)]
fn orq_chat_stop() -> Result<bool, String> { Ok(stop_slot(&ORQ_CHAT_PID)) }

/// Instruções do chat do PROJETO (sem nome de ninguém: quem fala vem de quem.rs).
const PROJECT_CHAT_SYS: &str = "Você é o copiloto do PROJETO aberto no Starfork, conversando com o dev em português. Pode e DEVE ler o código de verdade (Read/Grep/Glob, git log/show/diff) antes de afirmar qualquer coisa — nada de chutar pela memória. Você NÃO edita arquivos nem roda comandos que alterem estado: é conversa + leitura. Seja direto e específico (arquivos/linhas quando útil). Se o assunto virar trabalho concreto, diga que dá pra transformar a conversa numa tarefa pelo botão 'virar tarefa'.";
/// System prompt do chat do projeto: instruções + QUEM ESTÁ FALANDO + cérebro do projeto.
fn project_chat_sys(repo: &Path, prompt: &str) -> String { estilo::with_style(&memoria::with_memory(PROJECT_CHAT_SYS, repo, prompt)) }

/// Chat do PROJETO: conversa livre sobre o repo (arquitetura, dúvidas, ideias)
/// com leitura REAL do código — sem tarefa e sem editar nada. A conversa pode
/// virar tarefa depois (a UI pede a spec pro mesmo session).
#[tauri::command(async)]
fn project_chat(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
    chat_logged("project_chat", project_chat_inner(app, state, prompt, session_id, model))
}
fn project_chat_inner(app: tauri::AppHandle, state: State<AppState>, prompt: String, session_id: Option<String>, model: Option<String>) -> Result<AiChat, String> {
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

// ---------- revisão de arquivos da tarefa (abrir/editar/salvar) ----------
/// Tarefa que não está no state.sqlite do projeto ATIVO (apagada, de outro projeto, só na nuvem).
/// Estado legítimo: listas (arquivos/commits) devolvem vazio; o resto usa esta frase (o front não reporta).
const TASK_GONE: &str = "esta tarefa não está neste projeto (foi apagada ou pertence a outro projeto)";
/// Worktree já removida (merge/limpeza). Mandar mensagem na tarefa a recria (ensureTaskWorktree).
const WT_GONE: &str = "a cópia de trabalho desta tarefa não existe mais (já foi limpa) — mande uma mensagem na conversa da tarefa pra retomá-la e ela é recriada";
fn task_query_err(e: rusqlite::Error) -> String {
    if matches!(e, rusqlite::Error::QueryReturnedNoRows) { TASK_GONE.to_string() } else { e.to_string() }
}
fn task_wt_base(state: &State<AppState>, task_id: &str) -> Result<(PathBuf, String), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    conn.query_row("SELECT worktree, base FROM task WHERE id=?1", params![task_id], |r| {
        Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, String>(1)?))
    })
    .map_err(task_query_err)
}
/// Ponto de comparação REAL da tarefa: merge-base entre a base e o HEAD da
/// worktree, preferindo origin/<base>. Sem isso, se o agente mergear
/// origin/main na branch (ou a main local estiver defasada), o diff contra a
/// base local mostra TODOS os arquivos do merge como se fossem da tarefa.
fn merge_base_ref(dir: &PathBuf, base: &str, tip: &str) -> String {
    let clean = base.trim_start_matches("origin/");
    // Ponto de bifurcação da branch. PREFERE origin/<base>: é a referência estável.
    //  - tarefa EM ANDAMENTO (branch ainda não mergeada): merge-base = o fork real,
    //    então o diff mostra só o que a tarefa mexeu, mesmo que o main tenha avançado.
    //  - tarefa JÁ MERGEADA (HEAD == origin/base): merge-base = HEAD → diff rastreado
    //    vazio (correto: nada pendente; o trabalho novo aparece como untracked em task_files).
    // NUNCA cai no <base> LOCAL quando o origin resolve: a main local costuma estar
    // defasada e arrasta dezenas de arquivos do avanço do main como se fossem da tarefa.
    // As DUAS bases contam: fica o merge-base MAIS PERTO do HEAD (o mais novo). A main local defasada (171 commits
    // atrás, caso real) não arrasta o avanço da main; e um origin não buscado não esconde um merge feito localmente.
    let mbs: Vec<String> = [format!("origin/{clean}"), clean.to_string()].iter().filter_map(|cand| {
        let o = Command::new("git").arg("-C").arg(dir).args(["merge-base", cand, tip]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        (o.status.success() && !s.is_empty()).then_some(s)
    }).collect();
    match mbs.as_slice() {
        [] => base.to_string(),
        [one] => one.clone(),
        [a, b, ..] => {
            if a == b { return a.clone(); }
            // a é ancestral de b → b é o mais novo
            let a_old = Command::new("git").arg("-C").arg(dir).args(["merge-base", "--is-ancestor", a, b]).status().map(|s| s.success()).unwrap_or(false);
            if a_old { b.clone() } else { a.clone() }
        }
    }
}

/// Tamanho de uma tarefa integrada = o do PR no GitHub (gh `additions/deletions/changedFiles`). Só grava com números
/// de verdade (PR sem arquivos = resposta incompleta — não zera o que havia).
fn diffstat_from_pr(conn: &Connection, task_id: &str, v: &serde_json::Value) {
    let (add, del, files) = (v["additions"].as_i64().unwrap_or(0), v["deletions"].as_i64().unwrap_or(0), v["changedFiles"].as_i64().unwrap_or(0));
    if files <= 0 { return; }
    let _ = conn.execute(
        "INSERT INTO diffstat (task_id, files, additions, deletions, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(task_id) DO UPDATE SET files=excluded.files, additions=excluded.additions, deletions=excluded.deletions, updated_at=excluded.updated_at",
        params![task_id, files, add, del, now_ms()],
    );
}
fn task_diff_base(wt: &PathBuf, base: &str) -> String {
    merge_base_ref(wt, base, "HEAD")
}

/// Worktree já limpa (tarefa mergeada/encerrada): de onde ler o código dela — cache do patch, branch, merge commit
/// na base ou `gh pr diff` (ver task_code.rs). None = nada achado (o front segue mostrando vazio, como antes).
fn task_code_src(state: &State<AppState>, task_id: &str, base: &str) -> Option<(PathBuf, task_code::Fonte)> {
    let repo = repo_of(state).ok()?;
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let (branch, spec): (String, String) = open(&db).ok()?
        .query_row("SELECT branch, spec_json FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()?;
    let spec: serde_json::Value = serde_json::from_str(&spec).unwrap_or_default();
    let f = task_code::resolver(&repo, task_id, base, &branch, &spec, true)?;
    Some((repo, f))
}
/// Entregável copiado pro repo no merge: `.cardume/artifacts/<rel>` da worktree → `<repo>/.cardume/artifacts/<tarefa>/<rel>`.
fn task_artifact_in_repo(state: &State<AppState>, task_id: &str, path: &str) -> Option<PathBuf> {
    let rel = path.strip_prefix(".cardume/artifacts/")?;
    Some(repo_of(state).ok()?.join(".cardume").join("artifacts").join(task_id).join(rel)).filter(|p| p.is_file())
}
/// Diff de UM arquivo da tarefa (worktree viva ou versão integrada) — fonte única de `file_diff` e `ai_file_why`.
fn task_file_diff_text(state: &State<AppState>, task_id: &str, path: &str) -> Result<String, String> {
    let (wt, base) = task_wt_base(state, task_id)?;
    let as_added = |content: String| -> String { content.lines().map(|l| format!("+{l}\n")).collect() };
    if !wt.is_dir() {
        if let Some(p) = task_artifact_in_repo(state, task_id, path) {
            return Ok(std::fs::read_to_string(p).map(as_added).unwrap_or_default());
        }
        return Ok(task_code_src(state, task_id, &base).map(|(repo, f)| task_code::diff_arquivo(&repo, &f, path)).unwrap_or_default());
    }
    let base = task_diff_base(&wt, &base);
    let out = Command::new("git")
        .arg("-C").arg(&wt)
        .args(["diff", "--unified=3", &base, "--", path])
        .output()
        .map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    // arquivo NOVO (untracked) não aparece no diff → mostra o conteúdo como adição
    if text.trim().is_empty() {
        if let Ok(content) = std::fs::read_to_string(wt.join(path)) { text = as_added(content); }
    }
    Ok(text)
}

fn safe_rel(path: &str) -> Result<(), String> {
    if path.starts_with('/') || path.contains("..") {
        return Err("caminho inválido".to_string());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskFile {
    path: String,
    add: i64,
    del: i64,
    /// só sem worktree: de onde veio ("cache" | "branch" | "merge" | "gh") — o front pode dizer "versão integrada"
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
}

/// Artefatos de texto editáveis de uma pasta → `.cardume/artifacts/<rel>` (imagem abre pela aba Entregas).
fn walk_artifacts(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<TaskFile>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_artifacts(&p, root, out);
            } else {
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
                if ["html", "htm", "md", "txt", "json", "csv", "svg", "yaml", "yml"].contains(&ext.as_str()) {
                    if let Ok(rel) = p.strip_prefix(root) {
                        out.push(TaskFile { add: 0, del: 0, path: format!(".cardume/artifacts/{}", rel.to_string_lossy()), source: None });
                    }
                }
            }
        }
    }
}

/// Sem worktree (mergeada/limpa): arquivos da versão integrada (task_code) + entregáveis copiados pro repo
/// (`<repo>/.cardume/artifacts/<tarefa>/`). Antes: lista vazia — "volto na tarefa e não vejo o código".
fn task_files_integrated(state: &State<AppState>, task_id: &str, base: &str) -> Vec<TaskFile> {
    let mut files: Vec<TaskFile> = match task_code_src(state, task_id, base) {
        Some((repo, f)) => {
            let src = f.origem();
            task_code::arquivos(&repo, &f).into_iter().map(|(path, add, del)| TaskFile { path, add, del, source: Some(src) }).collect()
        }
        None => vec![],
    };
    if let Ok(repo) = repo_of(state) {
        let art = repo.join(".cardume").join("artifacts").join(task_id);
        if art.is_dir() { walk_artifacts(&art, &art, &mut files); }
    }
    files
}

/// Arquivos alterados pela tarefa (git diff base...HEAD na worktree).
#[tauri::command(async)]
fn task_files(state: State<AppState>, task_id: String) -> Result<Vec<TaskFile>, String> {
    // tarefa de outro projeto/apagada ou worktree já limpa (merge): nada a listar — vazio, sem erro
    let (wt, base) = match task_wt_base(&state, &task_id) {
        Ok(v) => v,
        Err(e) if e == TASK_GONE => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    if !wt.is_dir() { return Ok(task_files_integrated(&state, &task_id, &base)); }
    // diff da ÁRVORE DE TRABALHO vs base (inclui alterações NÃO-commitadas) —
    // assim os arquivos aparecem ao vivo enquanto o agente edita, antes do commit.
    let base = task_diff_base(&wt, &base);
    let out = Command::new("git")
        .arg("-C").arg(&wt)
        .args(["diff", "--numstat", &base])
        .output()
        .map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 3 {
            seen.insert(p[2].to_string());
            files.push(TaskFile { add: p[0].parse().unwrap_or(0), del: p[1].parse().unwrap_or(0), path: p[2].to_string(), source: None });
        }
    }
    // Arquivos NOVOS ainda não commitados (untracked) — para tarefas de design/criação
    // o deliverable é justamente o arquivo novo, e `git diff` NÃO lista untracked.
    // Sem isto, a árvore fica vazia mesmo com o agente tendo criado arquivos.
    if let Ok(o) = Command::new("git").arg("-C").arg(&wt)
        .args(["ls-files", "--others", "--exclude-standard"]).output() {
        for rel in String::from_utf8_lossy(&o.stdout).lines() {
            let rel = rel.trim();
            if rel.is_empty() || seen.contains(rel) { continue; }
            // conta linhas como adições (arquivo de texto); binário conta 0.
            let add = std::fs::read(wt.join(rel)).ok()
                .filter(|b| !b.contains(&0))
                .map(|b| b.iter().filter(|&&c| c == b'\n').count() as i64
                        + if b.last().map(|&c| c != b'\n').unwrap_or(false) { 1 } else { 0 })
                .unwrap_or(0);
            seen.insert(rel.to_string());
            files.push(TaskFile { add, del: 0, path: rel.to_string(), source: None });
        }
    }
    // Artefatos da worktree: .cardume/ é git-excluded e NUNCA aparece no diff —
    // sem isso, tarefa de design (que só escreve artefatos) mostra árvore vazia.
    // Só arquivos de texto editáveis (imagem abre pela aba Entregas).
    let art_dir = wt.join(".cardume").join("artifacts");
    if art_dir.is_dir() {
        walk_artifacts(&art_dir, &art_dir, &mut files);
    }
    // Anexos/referências da tarefa (mockup do design, specs) — também editáveis.
    let refs_dir = wt.join(".cardume").join("refs");
    if refs_dir.is_dir() {
        let before = files.len();
        walk_artifacts(&refs_dir, &refs_dir, &mut files);
        for f in files.iter_mut().skip(before) {
            f.path = f.path.replace(".cardume/artifacts/", ".cardume/refs/");
        }
    }
    Ok(files)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileContent {
    content: String,
    added_lines: Vec<i64>,
}

/// Conteúdo atual do arquivo na worktree + as linhas ADICIONADAS pela tarefa
/// (pra destacar no revisor).
#[tauri::command(async)]
fn read_file(state: State<AppState>, task_id: String, path: String) -> Result<FileContent, String> {
    safe_rel(&path)?;
    let (wt, base) = task_wt_base(&state, &task_id)?;
    if !wt.is_dir() {
        // worktree limpa (tarefa mergeada/encerrada): entregável copiado pro repo → versão integrada da tarefa
        // (cache/branch/merge commit, com as linhas adicionadas destacadas) → por fim branch/base no repo
        if let Some(p) = task_artifact_in_repo(&state, &task_id, &path) {
            return std::fs::read_to_string(p).map(|content| FileContent { content, added_lines: vec![] }).map_err(|e| e.to_string());
        }
        if let Some((repo, f)) = task_code_src(&state, &task_id, &base) {
            let diff = task_code::diff_arquivo(&repo, &f, &path);
            if let Some(content) = task_code::conteudo(&repo, &f, &path) {
                return Ok(FileContent { content, added_lines: task_code::linhas_adicionadas(&diff) });
            }
        }
        let repo = active_repo(&state)?;
        let branch: String = open(&state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?)?
            .query_row("SELECT branch FROM task WHERE id=?1", params![task_id], |r| r.get(0))
            .unwrap_or_default();
        let clean = base.trim_start_matches("origin/").to_string();
        for rev in [branch, format!("origin/{clean}"), clean] {
            if rev.is_empty() { continue; }
            if let Ok(o) = Command::new("git").arg("-C").arg(&repo).args(["show", &format!("{rev}:{path}")]).output() {
                if o.status.success() {
                    return Ok(FileContent { content: String::from_utf8_lossy(&o.stdout).to_string(), added_lines: vec![] });
                }
            }
        }
        return Err(WT_GONE.into());
    }
    let content = std::fs::read_to_string(wt.join(&path)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("o arquivo {path} não existe mais nesta cópia da tarefa (foi apagado ou renomeado)") } else { e.to_string() }
    })?;
    // linhas novas (do diff unified=0): parse dos hunks @@ -a,b +c,d @@
    let mut added: Vec<i64> = Vec::new();
    let base = task_diff_base(&wt, &base);
    if let Ok(out) = Command::new("git").arg("-C").arg(&wt).args(["diff", "--unified=0", &base, "--", &path]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("@@") {
                // formato: @@ -a,b +c,d @@
                if let Some(plus) = rest.split('+').nth(1) {
                    let seg = plus.split('@').next().unwrap_or("").trim();
                    let mut it = seg.split(',');
                    let start: i64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                    let count: i64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                    for l in start..start + count.max(if count == 0 { 0 } else { count }) {
                        if count > 0 {
                            added.push(l);
                        }
                    }
                }
            }
        }
    }
    Ok(FileContent { content, added_lines: added })
}

/// Corpo do PR escrito pela IA (Haiku) a partir do que REALMENTE aconteceu na
/// tarefa: spec + diário do agente + diff real. Best-effort — falhou/offline →
/// Err e o front usa o corpo padrão.
#[tauri::command(async)]
fn pr_body_ai(state: State<AppState>, task_id: String) -> Result<String, String> {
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

/// Diff unificado de UM arquivo da tarefa (tela de Revisão do redesign):
/// git diff base -- path na worktree, com contexto de 3 linhas.
#[tauri::command(async)]
fn file_diff(state: State<AppState>, task_id: String, path: String) -> Result<String, String> {
    safe_rel(&path)?;
    // sem worktree (mergeada): versão integrada — ver task_file_diff_text
    Ok(task_file_diff_text(&state, &task_id, &path)?.chars().take(200_000).collect())
}

/// "Por que este arquivo": explicação REAL do que mudou neste arquivo (funções, libs, por quê),
/// gerada pela IA a partir do diff — em vez de repetir o objetivo da tarefa. Cache por
/// (tarefa, arquivo, hash do diff) em .cardume/why/, então cada versão do diff paga uma vez.
#[tauri::command(async)]
fn ai_file_why(state: State<AppState>, task_id: String, path: String) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    safe_rel(&path)?;
    let repo = repo_of(&state)?;
    // mesmo diff da Revisão (worktree viva ou versão integrada da tarefa mergeada)
    let diff = task_file_diff_text(&state, &task_id, &path)?;
    if diff.trim().is_empty() { return Ok(String::new()); }
    let (objective, title): (String, String) = {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&db)?;
        conn.query_row("SELECT objective, title FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?
    };
    // o bloco de contexto do orquestrador não é "objetivo" — fica fora do prompt e da tela
    let objective = objective.split("[PLANO DO ORQUESTRADOR").next().unwrap_or("").trim().to_string();
    let mut hp = std::collections::hash_map::DefaultHasher::new(); path.hash(&mut hp);
    let mut hd = std::collections::hash_map::DefaultHasher::new(); diff.hash(&mut hd);
    let key = format!("{:016x}-{:016x}", hp.finish(), hd.finish());
    let dir = repo.join(".cardume").join("why").join(&task_id);
    let _ = std::fs::create_dir_all(&dir);
    let cache = dir.join(format!("{key}.md"));
    if let Ok(md) = std::fs::read_to_string(&cache) { if !md.trim().is_empty() { return Ok(md); } }
    let diff_cut: String = diff.chars().take(60_000).collect();
    let prompt = format!(
        "Você explica, para o dono do produto, O QUE FOI FEITO NESTE ARQUIVO e POR QUÊ, a partir do diff abaixo. Responda em português, SOMENTE em Markdown curto, sem título, com esta estrutura:\n\
         **O que mudou** — 3 a 7 bullets concretos: cada função/classe/método criado ou alterado (pelo nome), o que cada um faz, bibliotecas/módulos novos usados, mudanças de assinatura/comportamento.\n\
         **Por quê** — 1 a 2 frases ligando as mudanças ao objetivo da tarefa.\n\
         **Atenção** — (só se houver) riscos, TODOs ou pontos que merecem revisão.\n\
         PROIBIDO repetir o objetivo da tarefa, falar do 'plano' ou generalizar ('foram feitas melhorias'). Cite nomes reais do diff.\n\n\
         Tarefa: {title}\nObjetivo: {objective}\nArquivo: {path}\n\nDIFF:\n```\n{diff_cut}\n```",
    );
    let md = ai_once::ai_once_as("relatorios", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: Some("claude-sonnet-5"), claude_extra: &[], cwd: None, secs: 600 })?;
    let _ = std::fs::write(&cache, &md);
    Ok(md)
}

/// Apaga a explicação em cache de um arquivo (botão ↻ "gerar de novo").
#[tauri::command(async)]
fn ai_file_why_reset(state: State<AppState>, task_id: String, path: String) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    safe_rel(&path)?;
    let repo = repo_of(&state)?;
    let mut hp = std::collections::hash_map::DefaultHasher::new(); path.hash(&mut hp);
    let prefix = format!("{:016x}-", hp.finish());
    if let Ok(rd) = std::fs::read_dir(repo.join(".cardume").join("why").join(&task_id)) {
        for e in rd.flatten() { if e.file_name().to_string_lossy().starts_with(&prefix) { let _ = std::fs::remove_file(e.path()); } }
    }
    Ok(())
}

/// Renomeia a branch de uma tarefa existente (git branch -m) + atualiza o DB.
#[tauri::command(async)]
fn rename_branch(state: State<AppState>, task_id: String, name: String) -> Result<String, String> {
    let clean: String = name.trim().replace(' ', "-").chars().filter(|c| c.is_ascii_alphanumeric() || "/_.-".contains(*c)).collect();
    if clean.is_empty() || clean.contains("..") || clean.starts_with('/') || clean.ends_with('/') {
        return Err("nome de branch inválido".to_string());
    }
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let out = Command::new("git").arg("-C").arg(&wt).args(["branch", "-m", &clean]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("git branch -m: {}", String::from_utf8_lossy(&out.stderr)));
    }
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(path) = db_path_now {
        if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
            let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
            let _ = conn.execute("UPDATE task SET branch=?1 WHERE id=?2", params![clean, task_id]);
        }
    }
    Ok(clean)
}

/// Frente 2: "dispensar" um achado da guarda de segurança — grava a entrada ASSINADA (HMAC com a chave local
/// ~/.cardume/guard.key, que só o app usa) no .cardume/guard-ignore.json da worktree e rastreia o arquivo à força
/// (`.cardume/` está no exclude) pra ele ir junto na branch. Em revisão de PR de outra pessoa (kind "review") NÃO
/// rastreia: a dispensa fica só local.
#[tauri::command(async)]
fn guard_dismiss(state: State<AppState>, task_id: String, fingerprint: String, motivo: String, por: String, em: String) -> Result<(), String> {
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    if !wt.is_dir() {
        return Err("a worktree desta tarefa não existe mais".into());
    }
    let rel = guard_sign::dismiss(&wt, std::path::Path::new(&home_dir_s()), &fingerprint, &motivo, &por, &em)?;
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let kind: String = open(&path)
        .ok()
        .and_then(|c| c.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(|k| k.to_string()))
        .unwrap_or_default();
    if kind != "review" {
        let _ = Command::new("git").arg("-C").arg(&wt).args(["add", "-f", rel]).output();
    }
    Ok(())
}

/// Salva o arquivo editado na worktree.
#[tauri::command(async)]
fn write_file(state: State<AppState>, task_id: String, path: String, content: String) -> Result<(), String> {
    safe_rel(&path)?;
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let full = wt.join(&path);
    if let Some(dir) = full.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&full, content).map_err(|e| e.to_string())?;
    Ok(())
}

/// Abre um documento de referência (.cardume/refs/) — imagem/PDF como dataURL,
/// md/txt como texto.
#[tauri::command(async)]
fn read_ref(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactContent, String> {
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("nome inválido".to_string());
    }
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let path = wt.join(".cardume").join("refs").join(&name);
    if !path.is_file() {
        return Err("referência não encontrada".to_string());
    }
    let l = name.to_lowercase();
    let img = ["png", "jpg", "jpeg", "gif", "webp", "svg"].iter().any(|e| l.ends_with(&format!(".{e}")));
    if img || l.ends_with(".pdf") {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let mime = if l.ends_with(".pdf") {
            "application/pdf"
        } else if l.ends_with(".png") {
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
            kind: if l.ends_with(".pdf") { "pdf".to_string() } else { "image".to_string() },
            text: None,
            data_url: Some(format!("data:{};base64,{}", mime, base64_encode(&bytes))),
        })
    } else {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        Ok(ArtifactContent { kind: "doc".to_string(), text: Some(text), data_url: None })
    }
}

// ---------- integração com Pull Requests (GitHub via gh) ----------
fn task_branch(state: &State<AppState>, task_id: &str) -> Result<String, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    conn.query_row("SELECT branch FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())
}
/// Head que realmente tem PR: a branch atual — ou, se ela foi RENOMEADA depois
/// do push (ex.: agent/... → feat/FND-853-...), o nome remoto antigo, que
/// sobrevive no upstream. (Sem isso, PR aberto "some" da UI após o rename.)
fn pr_head(state: &State<AppState>, task_id: &str) -> Result<(PathBuf, String), String> {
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
fn pr_head_cands(repo: &PathBuf, branch: &str) -> Vec<String> {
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

fn repo_slug(repo: &PathBuf) -> Result<String, String> {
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
struct EnvCheck {
    /// "req" = sem isso a tarefa não roda · "rec" = recomendado (gh: só publicar/PR) · "opt" = opcional (túnel)
    kind: String,
    name: String,
    ok: bool,
    detail: String,
    fix: String,
}

/// Item obrigatório "Motor de IA (pelo menos um)" do Ambiente: ok se QUALQUER motor está disponível,
/// mostrando qual as chamadas auxiliares vão usar; nenhum → as 3 correções possíveis (uma por linha).
fn env_ai_item(pref: &str, av: &ai_once::Avail, codex_login: bool) -> EnvCheck {
    let name = "Motor de IA (pelo menos um)".to_string();
    match ai_once::pick_engine(pref, av) {
        // o motor em uso é o Codex mas ele está sem login: as chamadas iam falhar — não está pronto
        Some(ai_once::AiEngine::Codex) if !codex_login => EnvCheck {
            kind: "req".into(), name, ok: false,
            detail: "em uso: Codex — instalado, mas sem login (nem chave OpenAI na conta)".into(),
            fix: "codex login".into(),
        },
        Some(e) => {
            let want = ai_once::AiEngine::parse(pref).unwrap_or(ai_once::AiEngine::Claude);
            let note = if want == e { "sua IA padrão".to_string() } else { format!("sua IA padrão ({}) não está disponível — usando o que há", want.label()) };
            EnvCheck { kind: "req".into(), name, ok: true, detail: format!("em uso: {} · {note}", e.label()), fix: String::new() }
        }
        None => EnvCheck {
            kind: "req".into(), name, ok: false,
            detail: "nenhum encontrado — instale o Claude Code OU o Codex, configure um gateway da sua empresa, ou use o DeepSeek Harness (beta, open source — só a DEEPSEEK_API_KEY)".into(),
            fix: "npm install -g @anthropic-ai/claude-code && claude\nnpm install -g @openai/codex && codex login\nconfigure um gateway em Ajustes › Motores e chaves › IA da sua empresa\nnpm i -g @deepseek-ai/dsh\nconfigure a DEEPSEEK_API_KEY em Ajustes › Motores e chaves (DeepSeek, beta)".into(),
        },
    }
}

/// O app salvou/removeu uma chave (Conta → Chaves de modelo): a disponibilidade dos motores (cache de 30s) vale já.
#[tauri::command(async)]
fn ai_avail_refresh() { ai_once::clear_avail_cache(); plan_usage::clear_caches(); }

/// Painel "Sua IA": estado de CADA motor (pronto · falta instalar · falta login · falta chave) com as correções —
/// a mesma disponibilidade do ai_once/Ambiente, sem cache (o "verificar de novo" vale na hora).
#[tauri::command(async)]
fn ai_engines_status() -> Vec<ai_once::EngineStatus> { ai_once::engines_status() }
/// IAs que só rodam no TERMINAL integrado (`starfork ia gemini|opencode`): instaladas? Mesmo resolvedor único do
/// terminal (bin_resolve ≡ src/terminal.ts resolveAiBin) — Ajustes › IA e modelos mostra o estado real.
#[tauri::command(async)]
fn term_ai_bins() -> serde_json::Value {
    let f = |n: &str| {
        let r = bin_resolve::resolve_cached(n, || Some(node_bin()).filter(|x| x != "node"));
        serde_json::json!({ "id": n, "installed": r.bin.is_some(), "bin": r.bin })
    };
    serde_json::json!([f("gemini"), f("opencode")])
}

/// Barra de status do Claude Code (% real do plano no medidor): liga/desliga pelo interruptor do cartão do Claude
/// em "Sua IA". Fonte única = CLI `cardume claude-statusline install|uninstall|status` (src/claude-statusline.ts); o
/// node escolhido pelo app vai no comando da barra (`--node`). Só roda com a ação explícita da pessoa (ou o reparo do
/// boot, que só reinstala uma barra JÁ instalada). Não depende do repo aberto: motor bundlado, senão o do repo.
fn claude_statusline_cli(repo: Option<PathBuf>, sub: &str, node: Option<String>) -> Result<serde_json::Value, String> {
    let cli = engine_cli_path()
        .or_else(|| repo.as_ref().map(|r| r.join("src").join("cli.ts")).filter(|p| p.is_file()).map(|p| p.display().to_string()))
        .ok_or("não achei o motor do Starfork pra mexer na barra de status — reinstale o app ou abra um projeto")?;
    let mut args = vec!["--disable-warning=ExperimentalWarning".to_string(), cli, "claude-statusline".into(), sub.into(), "--json".into()];
    if let Some(n) = node { args.push("--node".into()); args.push(n); }
    if sub == "status" { if let Some(r) = &repo { args.push("--repo".into()); args.push(r.display().to_string()); } }
    let mut c = node_cmd();
    c.args(&args).env_remove("CARDUME_ROLE");
    let out = output_timeout(c, 30)?;
    plan_usage::parse_statusline_cli(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))
}
#[tauri::command(async)]
fn claude_statusline_set(state: State<AppState>, on: bool) -> Result<serde_json::Value, String> {
    let r = claude_statusline_cli(active_repo(&state).ok(), if on { "install" } else { "uninstall" }, on.then(node_bin));
    if r.is_ok() { plan_usage::SL_REPAIR.store(false, std::sync::atomic::Ordering::SeqCst); }
    r
}
/// Estado da barra pro cartão do Claude: node ok? o projeto aberto tem barra própria (que substitui a nossa)?
#[tauri::command(async)]
fn claude_statusline_status(state: State<AppState>) -> Result<serde_json::Value, String> {
    claude_statusline_cli(active_repo(&state).ok(), "status", None)
}
/// Boot: barra instalada com um node que sumiu (nvm removeu a versão…) → reinstala (idempotente) com o node atual;
/// falhou → o cartão do Claude mostra "a barra de status do Claude precisa ser reparada".
fn claude_statusline_boot_repair() {
    if plan_usage::statusline_node_missing(&plan_usage::claude_config_dir()).is_none() { return; }
    if let Err(e) = claude_statusline_cli(None, "install", Some(node_bin())) {
        eprintln!("[starfork] barra de status do Claude precisa ser reparada: {e}");
        plan_usage::SL_REPAIR.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Painel "Sua IA" → "testar": chamada mínima FORÇANDO o motor, prazo curto; erro humano do próprio motor.
#[tauri::command(async)]
fn ai_test(engine: String, model: Option<String>) -> Result<ai_once::AiTestOut, String> { ai_once::ai_test_run(&engine, model.as_deref()) }

/// Item opcional "DeepSeek Harness (beta)": binário + Node compatível (^22.19 ou ≥24) + DEEPSEEK_API_KEY.
fn env_dsh_item() -> EnvCheck {
    let name = "DeepSeek Harness (opcional · beta)".to_string();
    let db = ai_once::dsh_bin();
    if !ai_once::bin_exists(&db) {
        return EnvCheck { kind: "opt".into(), name, ok: false, detail: "não encontrado — opção open source pra quem não tem plano da Anthropic nem da OpenAI".into(), fix: "npm i -g @deepseek-ai/dsh".into() };
    }
    let v = ai_once::dsh_version(&db).unwrap_or_default();
    let shown = if v.is_empty() { "versão ?".to_string() } else { v.clone() };
    env_dsh_status_item(name, &format!("{shown} · {db}"), &v, ai_once::dsh_status())
}
/// Monta o item a partir do status (puro — testável): node antigo → indisponível com a correção do node;
/// versão anterior à faixa testada (≥ DSH_MIN_VERSION) → aviso (os ids dos patches de privacidade vêm dela).
fn env_dsh_status_item(name: String, found: &str, version: &str, st: Result<(), String>) -> EnvCheck {
    match st {
        Ok(()) if !version.is_empty() && !ai_once::dsh_version_ok(version) => EnvCheck {
            kind: "opt".into(), name, ok: false,
            detail: format!("{found} — aviso: versão anterior à testada (≥ {}); os ajustes de privacidade podem não valer", ai_once::DSH_MIN_VERSION),
            fix: "npm i -g @deepseek-ai/dsh@latest".into(),
        },
        Ok(()) => EnvCheck { kind: "opt".into(), name, ok: true, detail: format!("{found} — beta (developer preview)"), fix: String::new() },
        Err(e) if e.contains("Node") => EnvCheck { kind: "opt".into(), name, ok: false, detail: format!("{found} — indisponível: {e}"), fix: node_fix_hint() },
        Err(e) if e.contains("DEEPSEEK_API_KEY") => EnvCheck { kind: "opt".into(), name, ok: false, detail: format!("{found} — instalado, mas SEM a chave da DeepSeek"), fix: "configure a DEEPSEEK_API_KEY em Ajustes › Motores e chaves".into() },
        Err(e) => EnvCheck { kind: "opt".into(), name, ok: false, detail: format!("{found} — {e}"), fix: "npm i -g @deepseek-ai/dsh".into() },
    }
}

/// Itens opcionais "Simulador iOS (Xcode)", "Emulador Android (SDK + AVD)", "Maestro (fluxos de toque)" — a MESMA
/// checagem que o agente vê (`cardume mobile doctor --json`, src/mobile.ts). Motor fora do ar → sem os itens.
fn env_mobile_items(cli: &str) -> Vec<EnvCheck> {
    let mut c = node_cmd();
    c.args(["--disable-warning=ExperimentalWarning", cli, "mobile", "doctor", "--json"]);
    // o doctor roda simctl e emulador EM PARALELO (15 s cada) + a varredura: 45 s cobre com folga
    let r = output_timeout(c, 45).map(|o| env_mobile_parse(&String::from_utf8_lossy(&o.stdout), cfg!(target_os = "macos")));
    env_mobile_or_silent(r)
}
/// Sem resposta (tempo esgotado/erro/JSON vazio) → UM item "não respondeu" em vez de sumir calado.
fn env_mobile_or_silent(r: Result<Vec<EnvCheck>, String>) -> Vec<EnvCheck> {
    match r {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => vec![env_mobile_silent("a checagem não devolveu resultado")],
        Err(e) => vec![env_mobile_silent(&e)],
    }
}
fn env_mobile_silent(why: &str) -> EnvCheck {
    EnvCheck {
        kind: "opt".into(),
        name: "Provas mobile (simulador/emulador)".into(),
        ok: false,
        detail: format!("a checagem do simulador/emulador não respondeu ({})", why.chars().take(160).collect::<String>()),
        fix: "clique em \"verificar de novo\"; se persistir, rode no Terminal: cardume mobile doctor".into(),
    }
}
/// JSON do doctor → itens do Ambiente (puro — testável). Fora do macOS o item do iOS não aparece (não tem correção).
fn env_mobile_parse(stdout: &str, macos: bool) -> Vec<EnvCheck> {
    let Some(line) = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else { return Vec::new() };
    let items = v.get("items").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    items
        .iter()
        // iOS e o AXe (toque no Simulador iOS) só existem no macOS
        .filter(|it| macos || !matches!(it.get("id").and_then(|x| x.as_str()), Some("ios") | Some("axe")))
        .filter_map(|it| {
            let name = it.get("name")?.as_str()?.to_string();
            let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            Some(EnvCheck { kind: "opt".into(), name, ok: it.get("ok").and_then(|x| x.as_bool()).unwrap_or(false), detail: s("detail"), fix: s("fix") })
        })
        .collect()
}

/// Preflight do ambiente: tudo que o app precisa pra rodar tarefas, com o
/// comando de correção pronto — mata a classe "cliquei e nada" pra novatos.
#[tauri::command(async)]
fn env_check() -> Vec<EnvCheck> {
    let mut out = Vec::new();
    let ver = |bin: &str, args: &[&str]| -> Option<String> {
        let mut c = ai_once::tool_command(bin); // pasta da ferramenta + do node no PATH (app aberto pelo Finder)
        c.args(args);
        output_timeout(c, 8).ok().filter(|o| o.status.success()).map(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            s.lines().next().unwrap_or("").trim().to_string()
        })
    };
    // node >= 22.6
    let nb = node_bin();
    match ver(&nb, &["--version"]) {
        Some(v) => {
            // ok = o motor RODA (carrega node:sqlite, com a flag se preciso) — '>= 22' deixava passar o 23.2, que quebra
            let okv = node_sqlite_ok(&nb, false) || node_sqlite_ok(&nb, true);
            out.push(EnvCheck { kind: "req".into(), name: "Node.js (≥22.13)".into(), ok: okv, detail: format!("{v} · {nb}"), fix: if okv { String::new() } else { node_fix_hint() } });
        }
        None => out.push(EnvCheck { kind: "req".into(), name: "Node.js (≥22.13)".into(), ok: false, detail: "não encontrado".into(), fix: node_fix_hint() }),
    }
    // motor
    let cli = cli_path(&PathBuf::from(home_dir_s()));
    let cli_ok = std::path::Path::new(&cli).is_file();
    out.push(EnvCheck { kind: "req".into(), name: "Motor do Starfork".into(), ok: cli_ok, detail: cli.clone(), fix: if cli_ok { String::new() } else { "reinstale o app (o motor vai dentro dele)".into() } });
    // git
    match ver("git", &["--version"]) {
        Some(v) => out.push(EnvCheck { kind: "req".into(), name: "Git".into(), ok: true, detail: v, fix: String::new() }),
        None => out.push(EnvCheck { kind: "req".into(), name: "Git".into(), ok: false, detail: "não encontrado".into(), fix: "xcode-select --install".into() }),
    }
    // IA: basta UM motor (Claude Code, Codex ou gateway) — antes o Claude era obrigatório e quem só
    // tinha OpenAI/LLM da empresa não usava o produto. Cada motor aparece como opcional, com a correção.
    let cb = claude_bin();
    let claude_v = if ai_once::bin_exists(&cb) { ver(&cb, &["--version"]) } else { None };
    let xb = ai_once::codex_bin();
    let codex_v = if ai_once::bin_exists(&xb) { ver(&xb, &["--version"]) } else { None };
    let codex_login = codex_v.is_some() && ai_once::codex_logged_in(&xb);
    let gw = ai_once::gateway_cfg();
    // MESMA regra das chamadas (ai_once::availability → pick_engine)
    let av = ai_once::availability();
    let pref = ai_once::pref_engine();
    out.push(env_ai_item(&pref, &av, codex_login));
    out.push(match &claude_v {
        Some(v) => EnvCheck { kind: "opt".into(), name: "Claude Code (opcional)".into(), ok: true, detail: format!("{v} · {cb} — se a 1ª tarefa falhar por login, rode `claude` uma vez"), fix: String::new() },
        None => EnvCheck { kind: "opt".into(), name: "Claude Code (opcional)".into(), ok: false, detail: "não encontrado".into(), fix: "npm install -g @anthropic-ai/claude-code && claude".into() },
    });
    // "Codex: <caminho> · versão X (via nvm)" — o MESMO caminho que o motor usa (resolvedor único bin_resolve)
    let xres = ai_once::codex_resolution();
    let codex_where = |v: &str| format!("{xb} · versão {}{}", v.trim_start_matches("codex-cli").trim(), if xres.via.is_empty() { String::new() } else { format!(" (achado em: {})", xres.via) });
    out.push(match &codex_v {
        Some(v) if codex_login => EnvCheck { kind: "opt".into(), name: "Codex (opcional)".into(), ok: true, detail: codex_where(v), fix: String::new() },
        Some(v) => EnvCheck { kind: "opt".into(), name: "Codex (opcional)".into(), ok: false, detail: format!("{} — instalado, mas SEM login (nem chave OpenAI em Ajustes › Motores e chaves)", codex_where(v)), fix: "codex login".into() },
        None if xres.bin.is_some() => EnvCheck { kind: "opt".into(), name: "Codex (opcional)".into(), ok: false, detail: format!("achado em {xb}, mas `codex --version` não rodou (shim do npm sem node?)"), fix: "npm install -g @openai/codex".into() },
        None => EnvCheck { kind: "opt".into(), name: "Codex (opcional)".into(), ok: false, detail: format!("não encontrado — procurei em {} lugares (PATH, nvm, volta, asdf, fnm, npm, Homebrew, app ChatGPT, shell de login)", xres.searched.len()), fix: "npm install -g @openai/codex && codex login".into() },
    });
    out.push(match &gw {
        Some(g) => EnvCheck { kind: "opt".into(), name: "Gateway de IA (opcional)".into(), ok: true, detail: format!("{} · modelo {}", g.base, g.model), fix: String::new() },
        None => EnvCheck { kind: "opt".into(), name: "Gateway de IA (opcional)".into(), ok: false, detail: "não configurado".into(), fix: "configure em Ajustes › Motores e chaves › IA da sua empresa (URL, chave e modelo)".into() },
    });
    out.push(env_dsh_item());
    // provas mobile (opcionais): Simulador iOS, Emulador Android, Maestro — fonte única no motor (src/mobile.ts)
    if cli_ok { out.extend(env_mobile_items(&cli)); }
    // gh autenticado
    let gb = gh_bin();
    let mut ghc = Command::new(&gb);
    ghc.args(["auth", "status"]);
    match output_timeout(ghc, 8) {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
            let acct = s.lines().find(|l| l.contains("account")).unwrap_or("autenticado").trim().to_string();
            out.push(EnvCheck { kind: "rec".into(), name: "GitHub CLI (gh)".into(), ok: true, detail: acct, fix: String::new() });
        }
        Ok(_) => out.push(EnvCheck { kind: "rec".into(), name: "GitHub CLI (gh)".into(), ok: false, detail: "instalado mas SEM login".into(), fix: "gh auth login".into() }),
        Err(_) => out.push(EnvCheck { kind: "rec".into(), name: "GitHub CLI (gh)".into(), ok: false, detail: "não encontrado".into(), fix: "brew install gh && gh auth login".into() }),
    }
    // opcional: túnel do preview pro celular. Sem ele o app funciona 100% —
    // só o botão de abrir o preview no celular fica indisponível.
    let cf = ["/opt/homebrew/bin/cloudflared", "/opt/homebrew/opt/cloudflared/bin/cloudflared", "/usr/local/bin/cloudflared"]
        .iter()
        .any(|p| std::path::Path::new(p).is_file());
    out.push(EnvCheck {
        kind: "opt".into(),
        name: "Túnel do preview (opcional)".into(),
        ok: cf,
        detail: if cf { "cloudflared instalado — botão do celular disponível".into() } else { "sem cloudflared — o botão do celular no preview fica desativado (resto funciona normal)".into() },
        fix: if cf { String::new() } else { "brew install cloudflared".into() },
    });
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtifactRaw {
    b64: String,
    mime: String,
    size: u64,
}

/// Bytes de um artefato (base64) — pro upload de provas pro time (Storage).
#[tauri::command(async)]
fn read_artifact_raw(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactRaw, String> {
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

/// O NOME do arquivo diz que ele guarda segredo? (`.env`, `.env.homol`, chave SSH, `.p12`…) — espelho de `isSecretFile`
/// em src/git.ts. Modelos (`.env.example` e afins) passam.
fn is_secret_file(path: &str) -> bool {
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
fn unstage_secret_files(repo: &Path) -> Result<Vec<String>, String> {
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
fn push_task(state: State<AppState>, task_id: String) -> Result<String, String> {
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

/// Abre um artefato da tarefa no app padrão do sistema (ex.: mockup.html no navegador).
#[tauri::command(async)]
fn open_artifact(state: State<AppState>, task_id: String, name: String) -> Result<(), String> {
    let path = artifact_path(&state, &task_id, &name)?;
    os_open(path.as_os_str()).map_err(|e| e.to_string())?;
    Ok(())
}

/// Revela o artefato no gerenciador de arquivos (Finder no macOS), selecionando-o.
#[tauri::command(async)]
fn reveal_artifact(state: State<AppState>, task_id: String, name: String) -> Result<String, String> {
    let path = artifact_path(&state, &task_id, &name)?;
    os_reveal(&path).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Abre uma URL no navegador do sistema (o WKWebView não abre target=_blank).
#[tauri::command(async)]
fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("url inválida".to_string());
    }
    os_open(std::ffi::OsStr::new(&url)).map_err(|e| format!("falha ao abrir o link: {e}"))?;
    Ok(())
}

/// Login OAuth (Google): abre a URL de autorização no navegador e espera o
/// callback num servidor local (127.0.0.1:8788). Devolve a query string do
/// callback (ex.: "code=...&..."). Fluxo PKCE — o code é trocado por sessão no JS.
#[tauri::command(async)]
fn oauth_wait_callback(authorize_url: String) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    if !authorize_url.starts_with("https://") && !authorize_url.starts_with("http://") {
        return Err("url de autorização inválida".into());
    }
    let listener = TcpListener::bind("127.0.0.1:8788")
        .map_err(|e| format!("porta 8788 ocupada — feche outra tentativa de login e tente de novo ({e})"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    // abre o navegador na tela de login do Google (via Supabase)
    let _ = os_open(std::ffi::OsStr::new(&authorize_url));
    // espera o callback (teto de 3 min)
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let path = first.split_whitespace().nth(1).unwrap_or("");
                let query = path.split('?').nth(1).unwrap_or("").to_string();
                let body = "<!doctype html><html><head><meta charset=utf-8><title>Login</title><style>body{font:16px -apple-system,system-ui,sans-serif;background:#0e1113;color:#e6e6e6;display:grid;place-items:center;height:100vh;margin:0}</style></head><body><div style=\"text-align:center\"><div style=\"font-size:44px;color:#16a34a;line-height:1\">✓</div><h2 style=\"margin:14px 0 4px\">Login concluído</h2><p style=\"color:#94a3b8;margin:0\">Pode fechar esta aba e voltar pro Starfork.</p></div></body></html>";
                let _ = stream.write_all(
                    format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes(),
                );
                let _ = stream.flush();
                return Ok(query);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() > deadline {
                    return Err("o login expirou (3 min sem retorno) — tente de novo".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(e) => return Err(format!("erro no servidor de login: {e}")),
        }
    }
}

/// Branches candidatas a BASE do PR (remotas, sem as agent/*).
#[tauri::command(async)]
fn list_branches(state: State<AppState>) -> Result<Vec<String>, String> {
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
fn pr_compare_url(state: State<AppState>, task_id: String, base: String) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let (path, _) = github_slug_of(&repo)?;
    let branch = task_branch(&state, &task_id)?;
    let b = if base.trim().is_empty() { "main" } else { base.trim() };
    Ok(format!("https://github.com/{path}/compare/{b}...{branch}?expand=1"))
}
/// JSON da última linha do stdout do motor (o CLI imprime 1 objeto); sem JSON → erro com o stderr.
fn cli_json_line(stdout: &str, stderr: &str) -> Result<serde_json::Value, String> {
    stdout.lines().rev().map(str::trim).filter(|l| l.starts_with('{'))
        .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .ok_or_else(|| { let e = stderr.trim(); if e.is_empty() { "o motor não respondeu".to_string() } else { e.chars().take(300).collect() } })
}

/// PROVAS NO PR (src/pr-provas.ts): sobe as imagens/vídeos de prova da tarefa pro branch órfão `starfork-provas`
/// do repositório e devolve `{ links, note, needConfirm?, visibility?, setting? }`. `decide` (on|off) grava a opção do
/// projeto antes — a resposta do "repositório público: publicar os prints?". Pesado (rede): async, com teto de tempo.
#[tauri::command(async)]
fn pr_attach_proofs(state: State<AppState>, task_id: String, decide: Option<String>) -> Result<serde_json::Value, String> {
    let repo = active_repo(&state)?;
    let mut args = vec!["--disable-warning=ExperimentalWarning".to_string(), cli_path(&repo), "pr-provas".into(), task_id, "--repo".into(), repo.display().to_string()];
    if let Some(d) = decide.filter(|d| d == "on" || d == "off") { args.push("--decide".into()); args.push(d); }
    let mut c = node_cmd();
    c.args(&args).current_dir(&repo).env_remove("CARDUME_ROLE");
    let out = output_timeout(c, 300)?;
    cli_ok(cli_json_line(&String::from_utf8_lossy(&out.stdout), &String::from_utf8_lossy(&out.stderr))?)
}
/// `{ error }` do motor vira Err (a tela mostra "não consegui anexar as provas (motivo)" e tenta de novo depois).
fn cli_ok(v: serde_json::Value) -> Result<serde_json::Value, String> {
    match v.get("error").and_then(|e| e.as_str()) { Some(e) if !e.is_empty() => Err(e.to_string()), _ => Ok(v) }
}
/// Chave do .git/config com a opção do projeto — a MESMA do motor (src/pr-provas.ts PROVAS_SETTING_KEY).
const PROVAS_SETTING_KEY: &str = "starfork.provasNoPr";

/// Reescreve a seção "## Relatório Starfork" do corpo do PR aberto da tarefa (provas novas depois da abertura).
#[tauri::command(async)]
fn pr_update_report(state: State<AppState>, task_id: String, report: String, url: Option<String>) -> Result<serde_json::Value, String> {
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
fn provas_setting(state: State<AppState>, value: Option<String>) -> Result<String, String> {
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
fn open_pr(state: State<AppState>, task_id: String, base: String, title: String, body: String) -> Result<String, String> {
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
fn branch_segura(b: &str) -> bool {
    !b.is_empty() && b.len() <= 200 && !b.starts_with('-') && !b.starts_with('/') && !b.ends_with('/') && !b.contains("..")
        && b.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct PrDeBranch { url: String, ja_existia: bool, head: String, base: String }
/// PR DE UMA BRANCH QUE JÁ EXISTE pra outra base (26/11, uso real: a tarefa já tinha sido integrada na main e a pessoa
/// queria o MESMO trabalho num PR pra homol — "abrir PR" só valia pra tarefa aberta). Não mexe em tarefa nenhuma: só
/// garante a branch no GitHub e abre (ou devolve, se já existir) o PR head → base. `head` vazio = a branch da tarefa.
#[tauri::command(async)]
fn pr_de_branch(state: State<AppState>, task_id: String, head: String, base: String, title: String, body: String) -> Result<PrDeBranch, String> {
    let repo = repo_of(&state)?;
    let head = if head.trim().is_empty() { task_branch(&state, &task_id)? } else { head.trim().to_string() };
    pr_de_branch_em(&gh_bin(), &repo, head.trim(), base.trim(), title.trim(), &body)
}
fn pr_de_branch_em(gh: &str, repo: &PathBuf, head: &str, base: &str, title: &str, body: &str) -> Result<PrDeBranch, String> {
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
struct PrComment {
    path: Option<String>,
    line: Option<i64>,
    author: String,
    body: String,
    is_bot: bool,
    /// id do comentário (review inline OU conversa — este parseado da url #issuecomment-N)
    id: Option<i64>,
    /// este comentário é uma RESPOSTA a outro (thread)
    in_reply_to: Option<i64>,
    /// endereçado: thread → a última palavra começa com "✔" OU é uma RESPOSTA sua (conta do gh);
    /// conversa → um comentário POSTERIOR "✔ …" (seu/do bot, ou que cita este) fechou o assunto.
    /// Autoria sozinha nunca conta: quem revisa o próprio PR (agente commitando com a sua conta) tem os
    /// próprios comentários como pendência de verdade.
    answered: bool,
    /// thread de review marcada como resolvida no GitHub
    resolved: bool,
    /// o código comentado mudou depois (GitHub marca a thread como desatualizada)
    outdated: bool,
    /// id (node) da thread de review — resolver via GraphQL (resolveReviewThread)
    thread_id: Option<String>,
    /// autor do último comentário da thread
    last_author: String,
    /// link direto do comentário no GitHub
    url: String,
    created_at: String,
}
/// Resumo de review (APPROVED/CHANGES_REQUESTED/COMMENTED) com texto — o corpo do review.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PrReview {
    id: String,
    author: String,
    body: String,
    state: String,
    submitted_at: String,
    is_bot: bool,
    url: String,
    /// o mesmo autor deu um review decisivo DEPOIS (aprovou/pediu mudanças de novo/foi dispensado):
    /// este não vale mais — um "pediu mudanças" antigo não volta pro rework
    superseded: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PrInfo {
    exists: bool,
    number: i64,
    url: String,
    state: String,
    decision: String,
    mergeable: String,
    body: String,
    comments: Vec<PrComment>,
    reviews: Vec<PrReview>,
    is_draft: bool,
    merge_state_status: String,
    base_ref_name: String,
    checks_total: i64,
    checks_fail: i64,
    checks_pending: i64,
    /// nomes das checagens que falharam (o "pedir pro agente corrigir as checagens" da tela do PR cita quais)
    failing_checks: Vec<String>,
    /// login da conta do gh (quem "respondeu" as threads)
    gh_user: String,
    /// quando o PR foi aberto (ISO 8601 do GitHub; vazio = desconhecido) — linha do tempo e "do pedido ao PR"
    created_at: String,
    /// tamanho do PR segundo o GitHub (+/− e arquivos) — a FONTE do número de uma tarefa integrada (o diff local
    /// contra uma main defasada contava o avanço inteiro da main: "+132189 −3107 · 924 arquivos")
    additions: i64,
    deletions: i64,
    changed_files: i64,
    /// commit da ponta do PR (headRefOid) — o vigia do CI (83-verificacao.js) trata cada falha UMA vez por commit
    head_sha: String,
    /// ids das execuções do GitHub Actions das checagens que falharam (pra `gh run view <id> --log-failed`)
    failing_runs: Vec<String>,
}

fn pr_is_bot(a: &str) -> bool {
    let l = a.to_lowercase();
    l.contains("coderabbit") || l.contains("[bot]")
}

/// "Respondido" (thread de review) = a última palavra começa com ✔ (padrão das respostas do agente) OU é
/// uma RESPOSTA da sua conta. Um comentário sozinho seu NÃO está respondido: quando o agente usa a sua
/// conta e você revisa o PR dele, o seu próprio comentário é pendência (antes nascia "tratado").
fn pr_thread_answered(n_comments: usize, last_author: &str, last_body: &str, me: &str) -> bool {
    last_body.trim_start().starts_with('✔') || (n_comments > 1 && !me.is_empty() && last_author.eq_ignore_ascii_case(me))
}

/// Conversa do PR (issue comments, lista plana e cronológica): um comentário está respondido quando um
/// comentário POSTERIOR começa com "✔" E cita este (link, #id ou @autor) — o agente é instruído a colar o link. O próprio "✔ …" é resposta, não pendência. Autoria sozinha não conta.
fn pr_mark_conv_answered(conv: &mut [PrComment], me: &str) {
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
fn pr_parse_reviews(arr: &serde_json::Value, url: &str) -> Vec<PrReview> {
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
fn pr_cmt_key(c: &PrComment) -> String {
    match c.id {
        Some(id) => id.to_string(),
        None => format!("{}:{}", c.author, c.body.chars().take(40).collect::<String>()),
    }
}

/// gh pr view falhou porque NÃO HÁ PR (ou o repo não tem GitHub) — isso é "sem PR", não erro de rede.
fn gh_says_no_pr(stderr: &str) -> bool {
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
fn gh_no_repo_access(stderr: &str) -> Option<String> {
    let i = stderr.find("Could not resolve to a Repository")?;
    let rest = &stderr[i..];
    let name = rest.split('\'').nth(1).unwrap_or("").trim();
    Some(if name.is_empty() { "este repositório".to_string() } else { name.to_string() })
}

/// statusCheckRollup → (total, falhando, pendentes). CheckRun usa status/conclusion; StatusContext usa state.
/// nomes das checagens que falharam no statusCheckRollup (CheckRun.name / StatusContext.context)
fn pr_failing_checks(rollup: &serde_json::Value) -> Vec<String> {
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
fn pr_checks_summary(rollup: &serde_json::Value) -> (i64, i64, i64) {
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
fn pr_parse_review_threads(v: &serde_json::Value, me: &str) -> Vec<PrComment> {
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
fn gh_user_login(repo: &PathBuf) -> String {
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
fn pr_status(state: State<AppState>, task_id: String) -> Result<PrInfo, String> {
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
fn parse_pr_link(url: &str) -> Option<(String, u64)> {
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
fn task_set_pr(state: &State<AppState>, task_id: &str, url: &str, number: u64) {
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

fn task_unset_pr(state: &State<AppState>, task_id: &str) {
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
fn task_unmerge(state: &State<AppState>, task_id: &str) -> bool {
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
fn pr_sync_task(state: State<AppState>, task_id: String, base: Option<String>, force: Option<bool>) -> Result<pr_real::PrSync, String> {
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
fn pr_link_task(state: State<AppState>, task_id: String, url: String) -> Result<String, String> {
    let (slug, n) = parse_pr_link(&url).ok_or("isso não parece um link de PR do GitHub (ex.: https://github.com/dono/repo/pull/12)")?;
    let clean = format!("https://github.com/{slug}/pull/{n}");
    task_set_pr(&state, &task_id, &clean, n);
    Ok(clean)
}

/// "Reabrir" o PR fechado sem integrar (a branch ficou). PR já aberto = ok.
#[tauri::command(async)]
fn reopen_pr(state: State<AppState>, task_id: String) -> Result<String, String> {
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
fn pr_failing_runs(rollup: &serde_json::Value) -> Vec<String> {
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
fn tail_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.trim_end().lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// "[[dd-]hh:]mm:ss" do `ps -o etime=` → segundos.
fn parse_etime(e: &str) -> Option<i64> {
    let e = e.trim();
    let (days, rest) = match e.split_once('-') { Some((d, r)) => (d.parse::<i64>().ok()?, r), None => (0, e) };
    let parts: Vec<i64> = rest.split(':').map(|p| p.parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
    let (h, m, s) = match parts.as_slice() { [m, s] => (0, *m, *s), [h, m, s] => (*h, *m, *s), _ => return None };
    Some(days * 86400 + h * 3600 + m * 60 + s)
}
/// O processo `pid` ainda é o que começou em `start_ms`? (pid reaproveitado pelo sistema não conta; tolerância 5 s)
fn same_process(pid: i32, start_ms: i64) -> bool {
    if start_ms <= 0 || cfg!(windows) { return false; }
    let Ok(o) = Command::new("ps").args(["-o", "etime=", "-p", &pid.to_string()]).output() else { return false };
    match parse_etime(&String::from_utf8_lossy(&o.stdout)) { Some(secs) => ((now_ms() - secs * 1000) - start_ms).abs() < 5_000, None => false }
}
/// Pid da verificação de SEGUNDO PLANO desta worktree (`.cardume/verify.lock` com bg:true), se o dono confere (pid +
/// horário de início). Lock morto ou pid reaproveitado → None (ninguém leva sinal).
fn verify_bg_pid(wt: &Path) -> Option<i32> {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(wt.join(".cardume").join("verify.lock")).ok()?).ok()?;
    if j["bg"].as_bool() != Some(true) { return None; }
    let pid = j["pid"].as_i64().filter(|p| *p > 0)? as i32;
    if !same_process(pid, j["start"].as_i64().unwrap_or(0)) { return None; }
    Some(pid)
}
/// Motivo do "entregar sem esperar os testes" (aparado; curto demais não vale).
fn tests_skip_reason(reason: &str) -> Result<String, String> {
    let r: String = reason.trim().chars().take(500).collect();
    if r.chars().filter(|c| c.is_alphanumeric()).count() < 3 { return Err("escreva o motivo de entregar sem esperar os testes".into()); }
    Ok(r)
}
/// Grava o "sem esperar" em TRANSAÇÃO (lê → funde → grava, como o patchSpec do motor: o motor grava no mesmo spec).
fn tests_skip_write(conn: &Connection, task_id: &str, reason: &str, head: &str) -> Result<(), String> {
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
fn tests_skip(state: State<AppState>, task_id: String, reason: String) -> Result<(), String> {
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
fn pr_ci_log(state: State<AppState>, run_id: String) -> Result<String, String> {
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
struct RepoCheck {
    name: String,
    ok: bool,
    detail: String,
}

// ---------- Gate de verificação: checagens do projeto (testes, lint, tipos, build) ----------
// O projeto declara as checagens em <repo>/.cardume/checks.json (Preferências do projeto →
// "Checagens antes de aprovar"). Sem arquivo, vale o que for DETECTADO na cópia da tarefa
// (package.json, Cargo.toml, pytest, go.mod). Cada checagem roda NA WORKTREE da tarefa, num
// grupo de processo próprio (detach_new_group) com tempo-limite (signal_group mata a árvore),
// e devolve exit code, duração e as últimas ~200 linhas do log — não um .txt que o agente escreveu.

#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
struct CheckDef {
    id: String,
    label: String,
    cmd: String,
    #[serde(default)]
    on: bool,
    /// de onde veio: "package.json", "Cargo.toml", "pytest", "go.mod" ou "custom"
    #[serde(default)]
    source: String,
    /// por que o comando é este (ex.: "bun.lock pede bun, que não está instalado — usando npm"; "comando editado")
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

/// Gerenciador de pacotes do projeto JS (o lockfile pede um; a pessoa pode escolher outro em "checagens").
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
struct PmInfo {
    /// o que o lockfile pede (npm sem lockfile de outro)
    lock: String,
    /// o que as checagens usam de fato
    used: String,
    /// escolha salva do projeto (.cardume/checks.json › pm), se houver
    #[serde(skip_serializing_if = "Option::is_none")]
    choice: Option<String>,
    /// gerenciadores instalados neste computador (no PATH das checagens)
    available: Vec<String>,
    /// por que `used` ≠ `lock` (vazio quando é o do lockfile)
    #[serde(skip_serializing_if = "String::is_empty")]
    note: String,
}
const JS_PMS: [&str; 4] = ["npm", "pnpm", "yarn", "bun"];
/// Qual gerenciador rodar. Ordem: escolha do projeto → o do lockfile, se instalado → senão o primeiro instalado
/// (npm, pnpm, yarn, bun) — 28/10: bun.lock sem bun no computador virava "exit 127" e bloqueava a aprovação em loop.
/// Nada instalado → o do lockfile (o "não rodou: X não está instalado" explica).
fn pick_pm(dir: &Path, choice: Option<&str>, has: &dyn Fn(&str) -> bool) -> PmInfo {
    let lock = if dir.join("pnpm-lock.yaml").is_file() { "pnpm" }
        else if dir.join("yarn.lock").is_file() { "yarn" }
        else if dir.join("bun.lockb").is_file() || dir.join("bun.lock").is_file() { "bun" }
        else { "npm" };
    let available: Vec<String> = JS_PMS.iter().filter(|p| has(p)).map(|p| p.to_string()).collect();
    let choice = choice.map(str::trim).filter(|c| JS_PMS.contains(c)).map(String::from);
    let (used, note) = if let Some(c) = &choice {
        (c.clone(), if c != lock { format!("{c} escolhido pra este projeto (o lockfile pede {lock})") } else { String::new() })
    } else if available.iter().any(|a| a == lock) {
        (lock.to_string(), String::new())
    } else if let Some(alt) = available.first() {
        (alt.clone(), format!("o lockfile pede {lock}, que não está instalado neste computador — usando {alt}"))
    } else {
        (lock.to_string(), String::new())
    };
    PmInfo { lock: lock.into(), used, choice, available, note }
}
fn pm_run(pm: &str, s: &str) -> String {
    match pm {
        "pnpm" => format!("pnpm run {s}"),
        "yarn" => format!("yarn {s}"),
        "bun" => format!("bun run {s}"),
        _ => format!("npm run {s} --silent"),
    }
}

/// Checagens que dá pra deduzir dos arquivos do projeto (com o gerenciador que EXISTE neste computador).
fn detect_checks_in(dir: &Path, cfg: &serde_json::Value) -> Vec<CheckDef> {
    let path = checks_path_env();
    detect_checks_with(dir, cfg["pm"].as_str(), &|b| bin_on_path(b, &path))
}
/// O PmInfo do projeto JS (None sem package.json) — o front oferece "usar npm" com o que existe.
fn project_pm(dir: &Path, cfg: &serde_json::Value) -> Option<PmInfo> {
    if !dir.join("package.json").is_file() { return None; }
    let path = checks_path_env();
    Some(pick_pm(dir, cfg["pm"].as_str(), &|b| bin_on_path(b, &path)))
}
/// `on` = ligada por padrão (build fica desligado: costuma ser lento e o typecheck já pega o grosso).
/// `has(bin)` = o binário existe no PATH das checagens (puro pra teste).
fn detect_checks_with(dir: &Path, pm_choice: Option<&str>, has: &dyn Fn(&str) -> bool) -> Vec<CheckDef> {
    let mut out: Vec<CheckDef> = vec![];
    let def = |id: &str, label: &str, cmd: String, on: bool, source: &str| CheckDef { id: id.into(), label: label.into(), cmd, on, source: source.into(), note: String::new() };
    if let Ok(txt) = std::fs::read_to_string(dir.join("package.json")) {
        if let Ok(j) = serde_json::from_str::<serde_json::Value>(&txt) {
            let pm = pick_pm(dir, pm_choice, has);
            let run = |s: &str| pm_run(&pm.used, s);
            let js = |id: &str, label: &str, s: &str, on: bool| CheckDef { note: pm.note.clone(), ..def(id, label, run(s), on, "package.json") };
            let scripts = &j["scripts"];
            let has_s = |s: &str| scripts[s].as_str().map(|v| !v.trim().is_empty()).unwrap_or(false);
            if has_s("lint") { out.push(js("npm:lint", "Linter", "lint", true)); }
            if let Some(tc) = ["typecheck", "type-check", "check-types", "tsc"].iter().find(|s| has_s(s)) {
                out.push(js("npm:typecheck", "Tipos (typecheck)", tc, true));
            }
            // o "test" que o `npm init` cria ("no test specified && exit 1") não é teste
            if has_s("test") && !scripts["test"].as_str().unwrap_or("").contains("no test specified") {
                out.push(js("npm:test", "Testes", "test", true));
            }
            if has_s("build") { out.push(js("npm:build", "Build", "build", false)); }
        }
    }
    if dir.join("Cargo.toml").is_file() {
        out.push(def("cargo:test", "Testes (Rust)", "cargo test".into(), true, "Cargo.toml"));
    }
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let pytest = dir.join("pytest.ini").is_file()
        || dir.join("conftest.py").is_file()
        || read("pyproject.toml").contains("pytest")
        || read("setup.cfg").contains("[tool:pytest]")
        || read("tox.ini").contains("[pytest]");
    if pytest {
        let py = if cfg!(windows) { "python" } else { "python3" };
        out.push(def("py:pytest", "Testes (Python)", format!("{py} -m pytest -q"), true, "pytest"));
    }
    if dir.join("go.mod").is_file() {
        out.push(def("go:test", "Testes (Go)", "go test ./...".into(), true, "go.mod"));
    }
    out
}

/// Detectadas + configuração do projeto → lista final (com `on` resolvido).
/// cfg = { "enabled": { "<id>": bool }, "cmd": { "<id>": "comando editado" }, "pm": "npm"|"pnpm"|"yarn"|"bun",
///         "custom": [{ id?, label, cmd, on? }], "timeoutMin": n }
fn effective_checks(detected: &[CheckDef], cfg: &serde_json::Value) -> Vec<CheckDef> {
    let mut out: Vec<CheckDef> = detected
        .iter()
        .map(|d| {
            // comando editado em "checagens" (cfg.cmd.<id>) vale na próxima rodada — o detectado fica na nota
            let edited = cfg["cmd"][&d.id].as_str().map(str::trim).filter(|c| !c.is_empty() && *c != d.cmd);
            let (cmd, note) = match edited { Some(c) => (c.to_string(), format!("comando editado em checagens (o detectado era `{}`)", d.cmd)), None => (d.cmd.clone(), d.note.clone()) };
            CheckDef { on: cfg["enabled"][&d.id].as_bool().unwrap_or(d.on), cmd, note, ..d.clone() }
        })
        .collect();
    if let Some(arr) = cfg["custom"].as_array() {
        for (i, c) in arr.iter().enumerate() {
            let cmd = c["cmd"].as_str().unwrap_or("").trim().to_string();
            if cmd.is_empty() { continue; }
            let id = c["id"].as_str().filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| format!("custom:{i}"));
            let label = c["label"].as_str().map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(&cmd).to_string();
            out.push(CheckDef { id, label, cmd, on: c["on"].as_bool().unwrap_or(true), source: "custom".into(), note: String::new() });
        }
    }
    out
}

fn checks_cfg_path(repo: &Path) -> PathBuf { repo.join(".cardume").join("checks.json") }
fn read_checks_cfg(repo: &Path) -> serde_json::Value {
    std::fs::read_to_string(checks_cfg_path(repo))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}
fn checks_timeout_secs(cfg: &serde_json::Value) -> u64 {
    cfg["timeoutMin"].as_u64().filter(|m| *m >= 1 && *m <= 120).unwrap_or(10) * 60
}

/// Últimas N linhas do log, sem cores ANSI e com cada linha limitada — memória
/// constante mesmo com teste que cospe megabytes.
struct LineTail {
    max_lines: usize,
    max_cols: usize,
    lines: std::collections::VecDeque<String>,
    total: usize,
}
impl LineTail {
    fn new(max_lines: usize, max_cols: usize) -> Self { LineTail { max_lines, max_cols, lines: Default::default(), total: 0 } }
    fn push(&mut self, raw: &str) {
        let mut s = strip_ansi(raw.trim_end_matches(['\r', '\n']));
        if s.chars().count() > self.max_cols {
            s = s.chars().take(self.max_cols).collect::<String>() + "…";
        }
        self.total += 1;
        self.lines.push_back(s);
        while self.lines.len() > self.max_lines { self.lines.pop_front(); }
    }
    fn text(&self) -> String {
        let cut = self.total.saturating_sub(self.lines.len());
        let head = if cut > 0 { format!("… ({cut} linhas antes cortadas)\n") } else { String::new() };
        head + &self.lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                while let Some(&n) = it.peek() { it.next(); if ('@'..='~').contains(&n) { break; } }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// FNV-1a 64 (estável entre versões do app — vai pro cache do front).
fn fnv64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts { for b in p.iter() { h ^= *b as u64; h = h.wrapping_mul(0x0100_0000_01b3); } }
    h
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct TaskFingerprint {
    fingerprint: String,
    head: String,
    dirty: bool,
}
/// "Versão" do código da tarefa: HEAD + (se houver) hash das mudanças não commitadas.
/// Mudou → as checagens anteriores ficam desatualizadas. `.cardume/` fica de fora
/// (relatório/prints do agente não invalidam teste).
fn wt_fingerprint(wt: &Path) -> Result<TaskFingerprint, String> {
    let git = |args: &[&str]| -> Result<Vec<u8>, String> {
        let o = Command::new("git").arg("-C").arg(wt).args(args).output().map_err(|e| e.to_string())?;
        if !o.status.success() { return Err(String::from_utf8_lossy(&o.stderr).trim().to_string()); }
        Ok(o.stdout)
    };
    let head = String::from_utf8_lossy(&git(&["rev-parse", "HEAD"])?).trim().to_string();
    let st = git(&["status", "--porcelain=v1", "--untracked-files=all", "--", ".", ":(exclude).cardume"])?;
    let dirty = !st.iter().all(|b| b.is_ascii_whitespace());
    let short: String = head.chars().take(12).collect();
    if !dirty {
        return Ok(TaskFingerprint { fingerprint: short, head, dirty });
    }
    let diff = git(&["diff", "HEAD", "--", ".", ":(exclude).cardume"]).unwrap_or_default();
    // untracked: o diff não mostra o conteúdo — tamanho + mtime bastam pra perceber a mudança
    let mut extra = String::new();
    for line in String::from_utf8_lossy(&st).lines() {
        if let Some(p) = line.strip_prefix("?? ") {
            if let Ok(m) = std::fs::metadata(wt.join(p.trim_matches('"'))) {
                let mt = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
                extra.push_str(&format!("{p}:{}:{mt}\n", m.len()));
            }
        }
    }
    let h = fnv64(&[&st, &diff, extra.as_bytes()]);
    Ok(TaskFingerprint { fingerprint: format!("{short}+{h:016x}"), head, dirty })
}

fn task_worktree(state: &State<AppState>, task_id: &str) -> Result<PathBuf, String> {
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("sem projeto aberto")?;
    let conn = open(&db)?;
    let wt: String = conn
        .query_row("SELECT worktree FROM task WHERE id=?1", params![task_id], |r| r.get(0))
        .map_err(task_query_err)?;
    let p = PathBuf::from(&wt);
    if wt.is_empty() || !p.is_dir() {
        return Err(WT_GONE.into());
    }
    Ok(p)
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct CheckResult {
    id: String,
    label: String,
    cmd: String,
    ok: bool,
    exit_code: Option<i32>,
    duration_ms: u64,
    timed_out: bool,
    stopped: bool,
    log: String,
    /// "não rodou": a ferramenta do comando não está instalada (exit 127) — o front mostra "não rodou", não "falhou"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    not_found: Option<String>,
}

/// pid do grupo da checagem em andamento por tarefa (pra "parar") + tarefas canceladas.
static CHECK_PIDS: std::sync::OnceLock<Mutex<HashMap<String, i32>>> = std::sync::OnceLock::new();
static CHECK_STOPS: std::sync::OnceLock<Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
fn check_pids() -> &'static Mutex<HashMap<String, i32>> { CHECK_PIDS.get_or_init(|| Mutex::new(HashMap::new())) }
fn check_stops() -> &'static Mutex<std::collections::HashSet<String>> { CHECK_STOPS.get_or_init(|| Mutex::new(Default::default())) }

/// PATH pras checagens: app aberto pelo Finder tem PATH mínimo (/usr/bin:/bin…) — junta o node resolvido e as
/// pastas de toolchain do usuário do resolvedor único (bin_resolve: nvm, fnm, volta, asdf, mise, npm global,
/// Homebrew, /usr/local/bin, ~/.local/bin, pnpm, ~/.bun/bin) + cargo e go. Só pastas que existem.
fn checks_path_env() -> String {
    let home = home_opt().unwrap_or_default();
    let node = Some(node_bin()).filter(|x| x != "node");
    let ctx = bin_resolve::live_ctx("checks", node);
    let mut dirs: Vec<PathBuf> = ctx.node_dirs.clone();
    let mut extra: Vec<PathBuf> = bin_resolve::candidate_dirs("checks", &ctx).into_iter().filter(|(_, l)| *l != "PATH").map(|(d, _)| d).collect();
    extra.push(PathBuf::from("/usr/local/go/bin"));
    if !home.is_empty() { extra.push(PathBuf::from(format!("{home}/.cargo/bin"))); extra.push(PathBuf::from(format!("{home}/go/bin"))); }
    for d in extra { if d.is_dir() && !dirs.contains(&d) { dirs.push(d); } }
    let sep = if cfg!(windows) { ";" } else { ":" };
    let cur = std::env::var("PATH").unwrap_or_default();
    let mut parts: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
    for p in cur.split(sep).filter(|p| !p.is_empty()) { if !parts.iter().any(|x| x == p) { parts.push(p.to_string()); } }
    parts.join(sep)
}
/// O binário existe em alguma pasta deste PATH? (Windows: .cmd/.exe também)
fn bin_on_path(name: &str, path: &str) -> bool {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let names: Vec<String> = if cfg!(windows) { vec![format!("{name}.cmd"), format!("{name}.exe"), name.to_string()] } else { vec![name.to_string()] };
    path.split(sep).filter(|d| !d.is_empty()).any(|d| names.iter().any(|n| Path::new(d).join(n).is_file()))
}
/// Exit 127 (Windows 9009) com o shell dizendo que o PRIMEIRO comando não existe = "não deu pra rodar", não teste
/// vermelho: devolve o nome da ferramenta que falta (bun, pnpm…). Um binário que falta DENTRO do script (eslint sem
/// `npm install`) continua sendo falha comum — o log diz qual.
fn missing_tool(cmd: &str, exit: Option<i32>, log: &str) -> Option<String> {
    if !(exit == Some(127) || (cfg!(windows) && exit == Some(9009))) { return None; }
    // pula atribuições de ambiente (CI=1 bun run …)
    let first = cmd.split_whitespace().find(|w| !w.contains('='))?;
    let first = first.rsplit(['/', '\\']).next().unwrap_or(first).trim_end_matches(".exe").trim_end_matches(".cmd");
    if first.is_empty() { return None; }
    let says = log.lines().any(|l| {
        let low = l.to_lowercase();
        (low.contains("not found") || low.contains("não encontrado") || low.contains("is not recognized") || low.contains("no such file"))
            && l.split(|c: char| c == ':' || c.is_whitespace() || c == '\'' || c == '"').any(|w| w == first)
    });
    says.then(|| first.to_string())
}

/// Roda UMA checagem no diretório, num grupo próprio; tempo-limite → mata a árvore.
fn run_one_check(task_id: &str, dir: &Path, def: &CheckDef, secs: u64) -> CheckResult {
    use std::io::BufRead;
    let started = std::time::Instant::now();
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(format!("{} 2>&1", def.cmd));
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(format!("exec 2>&1\n{}", def.cmd));
        c
    };
    // CI=1: vitest/jest/etc. rodam uma vez (sem modo watch); sem cor no log
    cmd.current_dir(dir).env("PATH", checks_path_env()).env("CI", "1").env("FORCE_COLOR", "0").env("NO_COLOR", "1");
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    detach_new_group(&mut cmd);
    let fail = |msg: String, started: std::time::Instant| CheckResult {
        id: def.id.clone(), label: def.label.clone(), cmd: def.cmd.clone(), ok: false, exit_code: None,
        duration_ms: started.elapsed().as_millis() as u64, timed_out: false, stopped: false, log: msg, not_found: None,
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("não consegui rodar o comando: {e}"), started),
    };
    let pid = child.id() as i32;
    check_pids().lock().unwrap_or_else(|e| e.into_inner()).insert(task_id.to_string(), pid);
    let tail = Arc::new(Mutex::new(LineTail::new(200, 400)));
    if let Some(out) = child.stdout.take() {
        let t2 = tail.clone();
        // a thread pode ficar presa se um neto escapar do grupo e segurar o pipe — por isso
        // NÃO é joinada: o resultado lê o que já chegou.
        std::thread::spawn(move || {
            let mut r = std::io::BufReader::new(out);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match r.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => t2.lock().unwrap_or_else(|e| e.into_inner()).push(&String::from_utf8_lossy(&buf)),
                }
            }
        });
    }
    let deadline = started + std::time::Duration::from_secs(secs);
    let (mut timed_out, mut stopped) = (false, false);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if check_stops().lock().unwrap_or_else(|e| e.into_inner()).contains(task_id) {
            stopped = true;
            signal_group(pid, procsig::KILL);
            break child.wait().ok();
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            signal_group(pid, procsig::KILL);
            break child.wait().ok();
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    };
    // sobras em segundo plano (servidor de teste etc.) morrem junto com o grupo
    signal_group(pid, procsig::KILL);
    check_pids().lock().unwrap_or_else(|e| e.into_inner()).remove(task_id);
    std::thread::sleep(std::time::Duration::from_millis(150)); // últimas linhas do pipe
    let mut log = tail.lock().unwrap_or_else(|e| e.into_inner()).text();
    if timed_out { log.push_str(&format!("\n⏱ passou de {} min — a checagem foi interrompida", secs / 60)); }
    if stopped { log.push_str("\n■ interrompida por você"); }
    let exit_code = status.and_then(|s| s.code());
    let not_found = if timed_out || stopped { None } else { missing_tool(&def.cmd, exit_code, &log) };
    if let Some(tool) = &not_found {
        log.push_str(&format!("\n— {tool} não está instalado neste computador (ou não está no PATH do app): a checagem não rodou"));
    }
    CheckResult {
        id: def.id.clone(), label: def.label.clone(), cmd: def.cmd.clone(),
        ok: !timed_out && !stopped && exit_code == Some(0),
        exit_code, duration_ms: started.elapsed().as_millis() as u64, timed_out, stopped, log, not_found,
    }
}

/// Roda as checagens LIGADAS na worktree, em ordem; `on_step(i, Some(res))` depois de cada uma.
fn run_checks_in(task_id: &str, wt: &Path, defs: &[CheckDef], secs: u64, on_step: impl FnMut(&CheckDef, Option<&CheckResult>)) -> Vec<CheckResult> {
    run_checks_in_with(task_id, wt, defs, secs, on_step, |_| None)
}
/// Igual ao run_checks_in, mas `decide` pode devolver o resultado SEM rodar o comando (o selo do motor, onda 1.1).
fn run_checks_in_with(task_id: &str, wt: &Path, defs: &[CheckDef], secs: u64, mut on_step: impl FnMut(&CheckDef, Option<&CheckResult>), mut decide: impl FnMut(&CheckDef) -> Option<CheckResult>) -> Vec<CheckResult> {
    check_stops().lock().unwrap_or_else(|e| e.into_inner()).remove(task_id);
    let mut out = vec![];
    for d in defs.iter().filter(|d| d.on) {
        if check_stops().lock().unwrap_or_else(|e| e.into_inner()).contains(task_id) { break; }
        on_step(d, None);
        let r = match decide(d) { Some(r) => r, None => run_one_check(task_id, wt, d, secs) };
        on_step(d, Some(&r));
        out.push(r);
    }
    check_stops().lock().unwrap_or_else(|e| e.into_inner()).remove(task_id);
    out
}


// ---------- Onda 1.1: o portão de checagens (FT-5) lê o SELO do motor pros testes ----------
// O motor (src/test-runner.ts + test-plan.ts) já roda a suíte e grava spec.verification com o HEAD. Pra checagem de
// TESTES, o FT-5 usa esse selo quando ele é da MESMA versão (HEAD igual, sem mudança solta), espera a verificação do
// motor que estiver rodando pra esse HEAD e respeita "entregue sem esperar os testes". Lint/tipos/build e comandos
// que não são de teste rodam como sempre.

/// A checagem é de TESTES (o que o motor cobre)? Os ids detectados (npm:test, cargo:test, py:pytest, go:test) ou um
/// comando próprio que é o runner de testes.
fn is_test_check(d: &CheckDef) -> bool {
    if matches!(d.id.as_str(), "npm:test" | "cargo:test" | "py:pytest" | "go:test") { return true; }
    let c = d.cmd.trim();
    ["npm test", "npm run test", "pnpm test", "pnpm run test", "yarn test", "bun run test", "cargo test", "go test", "pytest", "python -m pytest", "python3 -m pytest", "swift test"]
        .iter().any(|p| c == *p || c.starts_with(&format!("{p} ")))
}

#[derive(Debug, PartialEq)]
enum SealUse { Use(bool, String, u64), Wait, Run }

/// O selo do motor é desta checagem? Id detectado → o runner do selo tem de ser o mesmo (npm:test ↔ npm/pnpm/yarn/bun,
/// cargo:test ↔ cargo, py:pytest ↔ pytest, go:test ↔ go). Comando próprio → só se for IDÊNTICO à linha que o motor
/// rodou (um comando mais rigoroso, -race/--all-features/tests/integration, roda sempre).
fn seal_matches(d: &CheckDef, t: &serde_json::Value) -> bool {
    let kind = t["kind"].as_str().unwrap_or("");
    match d.id.as_str() {
        "npm:test" => matches!(kind, "npm" | "pnpm" | "yarn" | "bun"),
        "cargo:test" => kind == "cargo",
        "py:pytest" => kind == "pytest",
        "go:test" => kind == "go",
        _ => t["cmdLine"].as_str().map(|c| c.trim() == d.cmd.trim() && !c.trim().is_empty()).unwrap_or(false),
    }
}

/// O que fazer com uma checagem de testes, pelo selo do motor (spec) e pela versão atual da worktree.
fn seal_decision(d: &CheckDef, spec: &serde_json::Value, head: &str, dirty: bool, now: i64) -> SealUse {
    if head.is_empty() || dirty { return SealUse::Run; }
    let skip = &spec["testsSkip"];
    if let Some(r) = skip["reason"].as_str().filter(|r| !r.trim().is_empty()) {
        if skip["sha"].as_str() == Some(head) { return SealUse::Use(true, format!("entregue sem esperar os testes: {r}"), 0); }
    }
    let v = &spec["verification"];
    if let Some(since) = v["running"]["since"].as_i64() {
        let sha = v["running"]["sha"].as_str().unwrap_or("");
        if now - since < 30 * 60_000 && (sha.is_empty() || sha == head) { return SealUse::Wait; }
    }
    let t = &v["tests"];
    if v["sha"].as_str() != Some(head) || t["ran"].as_bool() != Some(true) || t["timedOut"].as_bool() == Some(true) { return SealUse::Run; }
    if !seal_matches(d, t) { return SealUse::Run; }
    let afetados = t["scope"].as_str() == Some("afetados");
    // só os afetados (ou o testFast) SEM CI não substitui a suíte completa: o "aprovar e abrir PR" roda ela aqui
    if afetados && t["ci"].as_bool() != Some(true) { return SealUse::Run; }
    let base_warn = t["baseWarn"].as_str().unwrap_or("");
    let ok = t["ok"].as_bool() == Some(true) || !base_warn.is_empty();
    let nums = match (t["passed"].as_i64(), t["failed"].as_i64()) { (Some(p), Some(f)) => format!(" {p}/{}", p + f), _ => String::new() };
    let short: String = head.chars().take(7).collect();
    let mut log = format!("resultado do selo do motor (mesma versão, {short}): {}{nums} {}", if afetados { "testes afetados" } else { "testes" }, if t["ok"].as_bool() == Some(true) { "passaram" } else { "falharam" });
    if afetados { log.push_str(" · a suíte completa roda no CI"); }
    if !base_warn.is_empty() { log.push_str(&format!(" · {base_warn} (não reprova)")); }
    if let Some(r) = t["runner"].as_str().filter(|r| !r.is_empty()) { log.push_str(&format!(" · {r}")); }
    SealUse::Use(ok, log, t["durationMs"].as_u64().unwrap_or(0))
}

fn task_spec_json(db: &Path, task_id: &str) -> serde_json::Value {
    let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return serde_json::json!({}) };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(3000));
    conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}))
}

/// As checagens do projeto com os TESTES vindos do selo do motor (mesma versão) — o FT-5 do "aprovar e abrir PR" e o
/// repo_checks do celular. `waiting(d, segundos)` avisa a tela enquanto espera a verificação do motor.
fn run_checks_sealed(db: Option<PathBuf>, task_id: &str, wt: &Path, defs: &[CheckDef], secs: u64, fp: &TaskFingerprint, on_step: impl FnMut(&CheckDef, Option<&CheckResult>), mut waiting: impl FnMut(&CheckDef, u64)) -> Vec<CheckResult> {
    let tid = task_id.to_string();
    run_checks_in_with(task_id, wt, defs, secs, on_step, move |d| {
        if !is_test_check(d) { return None; }
        let db = db.as_ref()?;
        let t0 = now_ms();
        loop {
            match seal_decision(d, &task_spec_json(db, &tid), &fp.head, fp.dirty, now_ms()) {
                SealUse::Run => return None,
                SealUse::Use(ok, log, ms) => return Some(CheckResult { id: d.id.clone(), label: d.label.clone(), cmd: d.cmd.clone(), ok, exit_code: Some(if ok { 0 } else { 1 }), duration_ms: ms, timed_out: false, stopped: false, log, not_found: None }),
                SealUse::Wait => {
                    let waited = ((now_ms() - t0) / 1000) as u64;
                    if waited >= secs || check_stops().lock().unwrap_or_else(|e| e.into_inner()).contains(&tid) { return None; }
                    waiting(d, waited);
                    std::thread::sleep(std::time::Duration::from_millis(1000));
                }
            }
        }
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChecksConfig {
    detected: Vec<CheckDef>,
    effective: Vec<CheckDef>,
    cfg: serde_json::Value,
    file: String,
    dir: String,
    /// gerenciador de pacotes (projeto JS): o do lockfile, o usado, os instalados — pra "usar npm" quando falta o bun
    #[serde(skip_serializing_if = "Option::is_none")]
    pm: Option<PmInfo>,
}
/// Checagens do projeto: detectadas (na cópia da tarefa, se `task_id`; senão no repo)
/// + a configuração salva. O front mostra/edita; `run_checks` usa a mesma conta.
#[tauri::command(async)]
fn checks_config(state: State<AppState>, task_id: Option<String>) -> Result<ChecksConfig, String> {
    let repo = repo_of(&state)?;
    let dir = task_id.as_deref().filter(|s| !s.is_empty()).and_then(|t| task_worktree(&state, t).ok()).unwrap_or_else(|| repo.clone());
    let cfg = read_checks_cfg(&repo);
    let detected = detect_checks_in(&dir, &cfg);
    let effective = effective_checks(&detected, &cfg);
    let pm = project_pm(&dir, &cfg);
    Ok(ChecksConfig { detected, effective, cfg, file: checks_cfg_path(&repo).display().to_string(), dir: dir.display().to_string(), pm })
}

#[tauri::command(async)]
fn checks_save(state: State<AppState>, cfg: serde_json::Value) -> Result<String, String> {
    if !cfg.is_object() { return Err("configuração inválida".into()); }
    let repo = repo_of(&state)?;
    let p = checks_cfg_path(&repo);
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(p.display().to_string())
}

#[tauri::command(async)]
fn task_fingerprint(state: State<AppState>, task_id: String) -> Result<TaskFingerprint, String> {
    wt_fingerprint(&task_worktree(&state, &task_id)?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChecksRun {
    fingerprint: String,
    head: String,
    dirty: bool,
    at: i64,
    results: Vec<CheckResult>,
}
/// Roda as checagens ligadas do projeto na worktree da tarefa. Progresso sai no
/// evento `checks-progress` ({ taskId, id, label, phase: "start"|"done", result }).
#[tauri::command(async)]
fn run_checks(app: tauri::AppHandle, state: State<AppState>, task_id: String) -> Result<ChecksRun, String> {
    use tauri::Emitter;
    let repo = repo_of(&state)?;
    let wt = task_worktree(&state, &task_id)?;
    if check_pids().lock().unwrap_or_else(|e| e.into_inner()).contains_key(&task_id) {
        return Err("as checagens desta tarefa já estão rodando".into());
    }
    let cfg = read_checks_cfg(&repo);
    let defs = effective_checks(&detect_checks_in(&wt, &cfg), &cfg);
    let fp = wt_fingerprint(&wt)?; // ANTES de rodar: é esta versão que foi verificada
    let tid = task_id.clone();
    let tid2 = task_id.clone();
    let app2 = app.clone();
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // testes: o selo do motor da MESMA versão vale (não roda de novo); verificação do motor rodando = espera ela
    let results = run_checks_sealed(db, &task_id, &wt, &defs, checks_timeout_secs(&cfg), &fp, |d, r| {
        let _ = app.emit("checks-progress", serde_json::json!({ "taskId": tid, "id": d.id, "label": d.label, "phase": if r.is_some() { "done" } else { "start" }, "result": r }));
    }, |d, secs| {
        let _ = app2.emit("checks-progress", serde_json::json!({ "taskId": tid2, "id": d.id, "label": format!("{} — esperando a verificação do motor · {secs} s", d.label), "phase": "start" }));
    });
    Ok(ChecksRun { fingerprint: fp.fingerprint, head: fp.head, dirty: fp.dirty, at: now_ms(), results })
}

#[tauri::command(async)]
fn run_checks_stop(task_id: String) -> bool {
    check_stops().lock().unwrap_or_else(|e| e.into_inner()).insert(task_id.clone());
    let pid = check_pids().lock().unwrap_or_else(|e| e.into_inner()).get(&task_id).copied();
    if let Some(p) = pid { signal_group(p, procsig::KILL); true } else { false }
}

/// "Aprovar mesmo assim": registra o motivo no projeto (.cardume/checks-overrides.jsonl).
#[tauri::command(async)]
fn checks_override_log(state: State<AppState>, task_id: String, reason: String, fingerprint: String, failing: Vec<String>) -> Result<(), String> {
    use std::io::Write;
    let repo = repo_of(&state)?;
    let p = repo.join(".cardume").join("checks-overrides.jsonl");
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let line = serde_json::json!({ "at": now_ms(), "taskId": task_id, "reason": reason, "fingerprint": fingerprint, "failing": failing });
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&p).map_err(|e| e.to_string())?;
    writeln!(f, "{line}").map_err(|e| e.to_string())
}

/// Checagens pré-PR (modal "Preparando o PR" antigo e aprovação pelo celular): agora usa
/// as MESMAS checagens do projeto (detectadas + .cardume/checks.json). Sem nenhuma → lista vazia.
#[tauri::command(async)]
fn repo_checks(state: State<AppState>, task_id: String) -> Result<Vec<RepoCheck>, String> {
    let repo = repo_of(&state)?;
    let wt = task_worktree(&state, &task_id)?;
    let cfg = read_checks_cfg(&repo);
    let defs = effective_checks(&detect_checks_in(&wt, &cfg), &cfg);
    let fp = wt_fingerprint(&wt)?;
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let res = run_checks_sealed(db, &task_id, &wt, &defs, checks_timeout_secs(&cfg), &fp, |_, _| {}, |_, _| {});
    Ok(res
        .into_iter()
        .map(|r| {
            let detail = if r.ok { "passou".to_string() } else {
                let lines: Vec<&str> = r.log.lines().collect();
                let tail = lines[lines.len().saturating_sub(8)..].join("\n");
                if let Some(tool) = &r.not_found {
                    format!("não rodou: {tool} não está instalado neste computador — escolha outro gerenciador em checagens")
                } else if tail.contains("os error 2") || tail.contains("not found") && r.exit_code == Some(127) {
                    format!("comando não encontrado nesta máquina ({}) — veja Ajustes › Verificação", r.cmd)
                } else { tail.chars().take(600).collect() }
            };
            RepoCheck { name: r.label, ok: r.ok, detail }
        })
        .collect())
}

// ---------- Entrega sem código: salvar os entregáveis numa pasta do usuário ----------
/// Pasta do usuário em qualquer SO — a mesma que o motor enxerga (Node os.homedir()): no Windows
/// USERPROFILE primeiro; no macOS/Linux HOME. Antes, 11 lugares liam só o HOME: no Windows o cofre
/// (llm.env), settings.json, skills e o catálogo global caíam numa pasta RELATIVA ao diretório atual.
fn home_dir_s() -> String {
    home_opt().unwrap_or_else(|| {
        // nunca em silêncio: sem pasta do usuário, cofre/configurações iriam pra pasta atual
        eprintln!("[starfork] pasta do usuário não encontrada (HOME/USERPROFILE vazios) — usando a pasta atual");
        ".".into()
    })
}
fn home_opt() -> Option<String> {
    home_from(std::env::var("HOME").ok(), std::env::var("USERPROFILE").ok(), cfg!(windows))
}
fn home_from(home: Option<String>, profile: Option<String>, windows: bool) -> Option<String> {
    let home = home.filter(|h| !h.trim().is_empty());
    let profile = profile.filter(|p| !p.trim().is_empty());
    if windows { profile.or(home) } else { home.or(profile) }
}
/// Pasta padrão das entregas: ~/Documents/Starfork/Entregas
#[tauri::command(async)]
fn deliverables_default_dir() -> String {
    PathBuf::from(home_dir_s()).join("Documents").join("Starfork").join("Entregas").display().to_string()
}
/// Um nome de pasta seguro (sem barra, dois-pontos, ..; no máx. 80 caracteres).
fn safe_dir_component(s: &str) -> String {
    let c: String = s.chars().map(|ch| if matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() { ' ' } else { ch }).collect();
    let c = c.split_whitespace().collect::<Vec<_>>().join(" ");
    let c = c.trim_matches('.').trim().chars().take(80).collect::<String>();
    if c.is_empty() { "entrega".into() } else { c }
}
/// Caminho livre: "x.pdf" já existe → "x (2).pdf".
fn free_path(p: PathBuf) -> PathBuf {
    if !p.exists() { return p; }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    for i in 2..1000 {
        let c = dir.join(format!("{stem} ({i}){ext}"));
        if !c.exists() { return c; }
    }
    p
}
/// Copia os artefatos da tarefa pra <base>/<sub…>/ (sub = "projeto/2026-09-27 título",
/// cada parte higienizada). Devolve a pasta final.
#[tauri::command(async)]
fn save_deliverables(state: State<AppState>, task_id: String, names: Vec<String>, base: Option<String>, sub: String) -> Result<String, String> {
    let base = base.map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).unwrap_or_else(deliverables_default_dir);
    let base = if let Some(rest) = base.strip_prefix("~/") { PathBuf::from(home_dir_s()).join(rest) } else { PathBuf::from(&base) };
    if !base.is_absolute() { return Err("escolha uma pasta com o caminho completo".into()); }
    let mut dest = base;
    for part in sub.split('/').filter(|p| !p.trim().is_empty()) { dest.push(safe_dir_component(part)); }
    std::fs::create_dir_all(&dest).map_err(|e| format!("não consegui criar a pasta {}: {e}", dest.display()))?;
    let mut n = 0;
    for name in names.iter().filter(|n| n.as_str() != "requirements.json") {
        let src = artifact_path(&state, &task_id, name)?;
        let fname = Path::new(name).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "arquivo".into());
        std::fs::copy(&src, free_path(dest.join(fname))).map_err(|e| format!("falhou copiar {name}: {e}"))?;
        n += 1;
    }
    if n == 0 { return Err("nenhum entregável pra salvar".into()); }
    Ok(dest.display().to_string())
}
/// Abre uma pasta no Finder/gerenciador de arquivos.
#[tauri::command(async)]
fn open_folder(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.is_dir() { return Err("pasta não encontrada".into()); }
    os_open(p.as_os_str()).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod checks_tests {
    use super::*;
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sf-checks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn detecta_scripts_do_package_json_e_ignora_test_placeholder() {
        let d = tmp("pkg");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"lint":"eslint .","typecheck":"tsc --noEmit","test":"echo \"Error: no test specified\" && exit 1","build":"vite build"}}"#).unwrap();
        let c = detect_checks_with(&d, None, &|_| true);
        let ids: Vec<&str> = c.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, vec!["npm:lint", "npm:typecheck", "npm:build"]);
        assert_eq!(c[0].cmd, "npm run lint --silent");
        assert!(!c[2].on, "build desligado por padrão");
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        let c = detect_checks_with(&d, None, &|_| true);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].cmd, "pnpm run test");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn detecta_cargo_pytest_e_go() {
        let d = tmp("multi");
        std::fs::write(d.join("Cargo.toml"), "[package]\nname='x'").unwrap();
        std::fs::write(d.join("pyproject.toml"), "[tool.pytest.ini_options]\n").unwrap();
        std::fs::write(d.join("go.mod"), "module x").unwrap();
        let ids: Vec<String> = detect_checks_with(&d, None, &|_| true).into_iter().map(|x| x.id).collect();
        assert_eq!(ids, vec!["cargo:test", "py:pytest", "go:test"]);
        let vazio = tmp("vazio");
        assert!(detect_checks_with(&vazio, None, &|_| true).is_empty());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&vazio);
    }
    #[test]
    fn config_liga_desliga_e_soma_comandos_proprios() {
        let det = vec![
            CheckDef { id: "npm:lint".into(), label: "Linter".into(), cmd: "npm run lint".into(), on: true, source: "package.json".into(), ..Default::default() },
            CheckDef { id: "npm:build".into(), label: "Build".into(), cmd: "npm run build".into(), on: false, source: "package.json".into(), ..Default::default() },
        ];
        let cfg = serde_json::json!({ "enabled": { "npm:lint": false, "npm:build": true }, "custom": [ { "label": "E2E", "cmd": "npx playwright test" }, { "cmd": "  " } ] });
        let e = effective_checks(&det, &cfg);
        assert_eq!(e.len(), 3);
        assert!(!e[0].on && e[1].on);
        assert_eq!((e[2].id.as_str(), e[2].label.as_str(), e[2].on, e[2].source.as_str()), ("custom:0", "E2E", true, "custom"));
        assert_eq!(checks_timeout_secs(&cfg), 600);
        assert_eq!(checks_timeout_secs(&serde_json::json!({ "timeoutMin": 3 })), 180);
    }
    #[test]
    fn log_guarda_so_as_ultimas_linhas_sem_cor_e_cortadas() {
        let mut t = LineTail::new(200, 10);
        for i in 0..250 { t.push(&format!("linha {i}\n")); }
        let s = t.text();
        assert!(s.starts_with("… (50 linhas antes cortadas)"));
        assert!(s.ends_with("linha 249"));
        assert_eq!(s.lines().count(), 201);
        let mut t = LineTail::new(5, 10);
        t.push("\u{1b}[31mFALHOU\u{1b}[0m um teste bem comprido");
        assert_eq!(t.text(), "FALHOU um …");
    }
    #[cfg(unix)]
    #[test]
    fn roda_checagem_com_exit_code_e_mata_no_tempo_limite() {
        let d = tmp("run");
        let ok = CheckDef { id: "a".into(), label: "A".into(), cmd: "echo oi; echo erro >&2; exit 0".into(), on: true, source: "custom".into(), ..Default::default() };
        let r = run_one_check("t-test-a", &d, &ok, 30);
        assert!(r.ok);
        assert_eq!(r.exit_code, Some(0));
        assert!(r.log.contains("oi") && r.log.contains("erro"), "stderr vai junto no log: {}", r.log);
        let bad = CheckDef { cmd: "echo quebrou; exit 3".into(), ..ok.clone() };
        let r = run_one_check("t-test-b", &d, &bad, 30);
        assert!(!r.ok);
        assert_eq!(r.exit_code, Some(3));
        let slow = CheckDef { cmd: "sleep 30".into(), ..ok.clone() };
        let t0 = std::time::Instant::now();
        let r = run_one_check("t-test-c", &d, &slow, 1);
        assert!(r.timed_out && !r.ok);
        assert!(t0.elapsed().as_secs() < 10);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn lockfile_do_bun_sem_bun_instalado_cai_pro_npm_e_lembra_a_escolha() {
        let d = tmp("bun");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"lint":"eslint .","test":"vitest run"}}"#).unwrap();
        std::fs::write(d.join("bun.lock"), "{}").unwrap();
        // bun instalado: o do lockfile
        let c = detect_checks_with(&d, None, &|b| b == "bun" || b == "npm");
        assert_eq!(c[0].cmd, "bun run lint");
        assert!(c[0].note.is_empty());
        // sem bun, com npm: npm, com a nota dizendo por quê (antes: exit 127 e aprovação bloqueada em loop)
        let c = detect_checks_with(&d, None, &|b| b == "npm");
        assert_eq!((c[0].cmd.as_str(), c[1].cmd.as_str()), ("npm run lint --silent", "npm run test --silent"));
        assert!(c[0].note.contains("bun") && c[0].note.contains("usando npm"), "{}", c[0].note);
        // escolha do projeto (checks.json › pm) vale mesmo com bun instalado
        let c = detect_checks_with(&d, Some("pnpm"), &|_| true);
        assert_eq!(c[0].cmd, "pnpm run lint");
        assert!(c[0].note.contains("escolhido"));
        // nada instalado: fica o do lockfile (o "não rodou" explica)
        let c = detect_checks_with(&d, None, &|_| false);
        assert_eq!(c[0].cmd, "bun run lint");
        let pm = pick_pm(&d, None, &|b| b == "npm" || b == "yarn");
        assert_eq!((pm.lock.as_str(), pm.used.as_str(), pm.available.clone()), ("bun", "npm", vec!["npm".to_string(), "yarn".to_string()]));
        assert_eq!(pick_pm(&d, Some("lixo"), &|b| b == "npm").used, "npm", "escolha inválida é ignorada");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn comando_editado_em_checagens_vale_na_proxima_rodada() {
        let det = vec![CheckDef { id: "npm:test".into(), label: "Testes".into(), cmd: "bun run test".into(), on: true, source: "package.json".into(), ..Default::default() }];
        let e = effective_checks(&det, &serde_json::json!({ "cmd": { "npm:test": "npm test" } }));
        assert_eq!(e[0].cmd, "npm test");
        assert!(e[0].note.contains("bun run test"));
        assert_eq!(effective_checks(&det, &serde_json::json!({ "cmd": { "npm:test": "  " } }))[0].cmd, "bun run test");
    }
    #[test]
    fn exit_127_do_proprio_comando_e_nao_rodou_nao_falha() {
        assert_eq!(missing_tool("bun run lint", Some(127), "sh: bun: command not found"), Some("bun".into()));
        assert_eq!(missing_tool("bun run test", Some(127), "sh: 1: bun: not found"), Some("bun".into()));
        assert_eq!(missing_tool("CI=1 pnpm run test", Some(127), "zsh:1: command not found: pnpm"), Some("pnpm".into()));
        // binário que falta DENTRO do script: falha comum (faltou npm install), não "não rodou"
        assert_eq!(missing_tool("npm run lint --silent", Some(127), "sh: eslint: command not found"), None);
        assert_eq!(missing_tool("bun run lint", Some(1), "sh: bun: command not found"), None);
        assert!(bin_on_path("sh", "/nao/existe:/bin:/usr/bin") || cfg!(windows));
        assert!(!bin_on_path("sf-nao-existe-xyz", "/bin:/usr/bin"));
    }
    #[cfg(unix)]
    #[test]
    fn roda_comando_inexistente_e_marca_nao_rodou() {
        let d = tmp("nf");
        let c = CheckDef { id: "npm:lint".into(), label: "Linter".into(), cmd: "sf-bun-fake-xyz run lint".into(), on: true, source: "package.json".into(), ..Default::default() };
        let r = run_one_check("t-test-nf", &d, &c, 30);
        assert!(!r.ok);
        assert_eq!(r.exit_code, Some(127));
        assert_eq!(r.not_found.as_deref(), Some("sf-bun-fake-xyz"), "log: {}", r.log);
        assert!(r.log.contains("não está instalado"));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn path_das_checagens_inclui_as_pastas_de_toolchain_que_existem() {
        let p = checks_path_env();
        let cur = std::env::var("PATH").unwrap_or_default();
        for d in cur.split(if cfg!(windows) { ';' } else { ':' }).filter(|x| !x.is_empty()) { assert!(p.contains(d), "PATH herdado vai junto: {d}"); }
        if let Some(h) = home_opt() {
            let bun = format!("{h}/.bun/bin");
            if Path::new(&bun).is_dir() { assert!(p.contains(&bun)); }
        }
    }
    #[test]
    fn nome_de_pasta_seguro() {
        assert_eq!(safe_dir_component("Relatório: agosto/2026?"), "Relatório agosto 2026");
        assert_eq!(safe_dir_component(".."), "entrega");
        assert_eq!(safe_dir_component("  "), "entrega");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjTaskLite {
    id: String,
    title: String,
    status: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjOverview {
    path: String,
    name: String,
    active: i64,
    review: i64,
    tasks: Vec<ProjTaskLite>,
    /// F4: o repositório tem remote (GitHub)? false = "só neste computador · publicar" na tela Projetos
    has_remote: bool,
}

/// remote configurado no .git/config da pasta (sem rodar git; pasta sem git = false)
fn repo_has_remote_cfg(p: &str) -> bool {
    std::fs::read_to_string(PathBuf::from(p).join(".git").join("config")).map(|c| c.contains("[remote \"")).unwrap_or(false)
}

/// Visão de TODOS os projetos salvos (sidebar por projeto do redesign):
/// conta sessões ativas/review lendo o state.sqlite de cada repo. Best-effort.
#[tauri::command(async)]
fn projects_overview() -> Vec<ProjOverview> {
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AllTask {
    id: String,
    title: String,
    status: String,
    stage: String,
    agent: String,
    flag: Option<String>,
    engine: String,
    created_at: i64,
    /// data de conclusão (último evento) — a Central ordena/filtra Concluídas por ela
    finished_at: i64,
    sort_order: Option<i64>,
    repo: String,
    proj: String,
    /// L12 (mesa-bugs-2): sem estes a Central tratava PR aberto de OUTRO projeto como "pronta pra revisar" e o
    /// filtro Tipo errava (o tipo sai da branch/kind) — os mesmos campos do snapshot do projeto aberto
    branch: String,
    kind: String,
    pr_url: Option<String>,
}

/// kind / prUrl saem do spec_json PELO SQLITE (json_extract) — sem desserializar o spec inteiro de cada tarefa de
/// cada projeto. spec quebrado (json_valid=0) vira NULL em vez de derrubar a consulta do projeto todo.
const ALL_TASK_SPEC_SQL: &str = "CASE WHEN json_valid(spec_json) THEN json_extract(spec_json,'$.kind') END, \
     CASE WHEN json_valid(spec_json) THEN json_extract(spec_json,'$.prUrl') END";
/// normaliza o que veio do SQL: sem kind = 'build' (o padrão do snapshot); prUrl vazio = None
fn all_task_spec_norm(kind: Option<String>, pr: Option<String>) -> (String, Option<String>) {
    (kind.filter(|k| !k.is_empty()).unwrap_or_else(|| "build".to_string()), pr.filter(|s| !s.is_empty()))
}
/// kind / prUrl de um spec_json — a MESMA regra, pela mesma consulta (usada nos testes e onde não há conexão aberta)
#[cfg(test)]
fn all_task_spec(spec_json: &str) -> (String, Option<String>) {
    let c = Connection::open_in_memory().expect("sqlite em memória");
    c.query_row(&format!("SELECT {} FROM (SELECT ?1 AS spec_json)", ALL_TASK_SPEC_SQL), params![spec_json], |r| {
        Ok(all_task_spec_norm(r.get::<_, Option<String>>(0).unwrap_or(None), r.get::<_, Option<String>>(1).unwrap_or(None)))
    }).expect("consulta do spec")
}
#[cfg(test)]
mod all_task_spec_tests {
    use super::*;
    #[test]
    fn le_kind_e_pr_do_spec() {
        let (k, pr) = all_task_spec(r#"{"kind":"review","prUrl":"https://github.com/o/r/pull/7"}"#);
        assert_eq!(k, "review");
        assert_eq!(pr.as_deref(), Some("https://github.com/o/r/pull/7"));
    }
    #[test]
    fn spec_vazio_ou_quebrado_cai_no_padrao() {
        for raw in ["", "{}", "não é json", r#"{"prUrl":""}"#] {
            let (k, pr) = all_task_spec(raw);
            assert_eq!(k, "build");
            assert!(pr.is_none(), "{raw}");
        }
    }
}

/// Tarefas de TODOS os projetos salvos (board integrado). Lê o state.sqlite de
/// cada repo em read-only, best-effort — um projeto ilegível é só pulado.
#[tauri::command(async)]
fn list_all_tasks() -> Vec<AllTask> {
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DoneTask {
    id: String,
    title: String,
    objective: String,
    status: String,
    flag: Option<String>,
    branch: String,
    kind: String,
    pr_url: Option<String>,
    summary: Option<String>,
    docs: Vec<String>,
    created_at: i64,
    finished_at: i64,
    repo: String,
    proj: String,
}

/// Tarefas JÁ FEITAS de todos os projetos (entregues/mergeadas/finalizadas) — alimenta o
/// "/" da Nova demanda pra referenciar trabalho anterior. `finished_at` = último evento.
/// Best-effort como o list_all_tasks: projeto ilegível é pulado.
#[tauri::command(async)]
fn list_done_tasks() -> Vec<DoneTask> {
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

// ---------- higiene do .cardume: aprendizados ficam, entregáveis são opcionais, o resto é lixo ----------
// O que mora em <repo>/.cardume/:
//   aprendizados/estado  MEMORY.md HISTORY.md RUNBOOK.md SPEC.md PREFS.md policy.json skills.json
//                        issue.json orchestrations/ state.sqlite      → NUNCA são apagados aqui
//   entregáveis          artifacts/<tarefa>/                          → limpeza opcional (tarefas finalizadas)
//   worktrees            worktrees/<tarefa>/ reviews/<pr>/            → removidas ao mergear; as de
//                        tarefas finalizadas (merged/cancelled/aborted) e as órfãs são lixo
//   temporários          logs/ why/ tmp/                              → lixo
const CARDUME_KEEP: [&str; 11] = ["MEMORY.md", "HISTORY.md", "RUNBOOK.md", "SPEC.md", "PREFS.md", "AMBIENTE.md", "policy.json", "skills.json", "issue.json", "setup.sh", "orchestrations"];
const TASK_FINISHED: [&str; 3] = ["merged", "cancelled", "aborted"];

/// Tamanho de uma pasta (não segue symlinks — node_modules de worktree tem vários).
fn dir_size(p: &Path) -> u64 {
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
fn remove_worktree_dir(repo: &Path, wt: &Path) -> bool {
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
fn remove_task_worktree(repo: &Path, conn: &Connection, task_id: &str) {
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
struct UsageItem { id: String, title: String, status: String, path: String, bytes: u64, stale: bool }

fn task_rows(state: &State<AppState>) -> Result<Vec<(String, String, String, String)>, String> {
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
fn workspace_usage(state: State<AppState>) -> Result<serde_json::Value, String> {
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
fn workspace_clean(state: State<AppState>, worktrees: bool, temp: bool, artifacts: bool) -> Result<serde_json::Value, String> {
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

/// O merge do PR aconteceu? Sucesso do `gh pr merge`, OU falha com o PR já MERGED no GitHub
/// (a falha foi só na limpeza da branch local).
fn pr_merge_landed(gh_ok: bool, state_after: Option<&str>) -> bool {
    gh_ok || state_after.map(|s| s.trim().eq_ignore_ascii_case("MERGED")).unwrap_or(false)
}

/// Mergeia o PR (gh) e marca a tarefa como merged localmente.
#[tauri::command(async)]
fn merge_pr(state: State<AppState>, task_id: String, method: String) -> Result<String, String> {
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
fn pr_close_already(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("already closed") || s.contains("already merged") || s.contains("can't be closed because it was already merged")
}

/// "Encerrar sem entregar" (80-aprovar): fecha o PR da tarefa no GitHub com o motivo como comentário.
/// A branch FICA (sem --delete-branch): dá pra retomar depois. PR já fechado = ok.
#[tauri::command(async)]
fn close_pr(state: State<AppState>, task_id: String, comment: Option<String>) -> Result<String, String> {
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
fn pr_open_review_asks<'a>(info: &'a PrInfo, ign: &std::collections::HashSet<String>) -> Vec<&'a PrReview> {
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
fn rework_from_pr(state: State<AppState>, task_id: String, ignored: Option<Vec<String>>) -> Result<(), String> {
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
fn pr_resolve_thread(state: State<AppState>, thread_id: String) -> Result<(), String> {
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
fn resolve_conflict(state: State<AppState>, task_id: String) -> Result<(), String> {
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
fn merge_task(state: State<AppState>, task_id: String) -> Result<String, String> {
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
async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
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
async fn pick_ref_files(app: tauri::AppHandle) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter("Documentos", &["pdf", "md", "markdown", "txt", "png", "jpg", "jpeg", "gif", "webp", "svg"])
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

/// Anexo IMPORTADO pro chat: o arquivo é copiado pra dentro do projeto
/// (.cardume/refs da worktree quando há tarefa; .cardume/attachments do repo
/// nos chats sem tarefa), o texto vem inteiro pra entrar na mensagem e a
/// imagem vem como dataURL pra miniatura. Antes só o CAMINHO ia pro chat.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    name: String,
    path: String,
    rel: String,
    kind: String,
    size: u64,
    text: Option<String>,
    truncated: bool,
    data_url: Option<String>,
}

/// Pasta de destino dos anexos: .cardume/refs da worktree (com tarefa) ou
/// .cardume/attachments do repo (chats sem tarefa).
fn attachment_dir(state: &State<AppState>, task_id: Option<&str>) -> Result<(PathBuf, String), String> {
    match task_id.filter(|s| !s.is_empty()) {
        Some(tid) => {
            let (wt, _) = task_wt_base(state, tid)?;
            Ok((wt.join(".cardume").join("refs"), ".cardume/refs".to_string()))
        }
        None => Ok((repo_of(state)?.join(".cardume").join("attachments"), ".cardume/attachments".to_string())),
    }
}

/// Nome seguro e sem colisão dentro da pasta (slug do stem + extensão original).
fn attachment_name(dir: &PathBuf, base: &str) -> String {
    let (stem, ext) = match base.rfind('.') {
        Some(i) if i > 0 => (base[..i].to_string(), base[i..].to_lowercase()),
        _ => (base.to_string(), String::new()),
    };
    let mut safe = slug_raw(&stem);
    if safe.is_empty() {
        safe = "anexo".into();
    }
    let mut name = format!("{safe}{ext}");
    let mut n = 1;
    while dir.join(&name).exists() {
        n += 1;
        name = format!("{safe}-{n}{ext}");
    }
    name
}

/// Descreve um anexo já gravado em `dest`: tipo, tamanho, texto integral
/// (texto até 60k chars) e dataURL (imagem até 6 MB, pra miniatura).
fn describe_attachment(dest: &PathBuf, name: String, rel: String) -> Result<Attachment, String> {
    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    let ext_l = name.rsplit('.').next().map(|e| e.to_lowercase()).filter(|e| e != &name.to_lowercase()).unwrap_or_default();
    let kind = if ["png", "jpg", "jpeg", "gif", "webp", "svg"].contains(&ext_l.as_str()) {
        "image"
    } else if ext_l == "pdf" {
        "pdf"
    } else if ["md", "markdown", "txt", "json", "yaml", "yml", "csv", "ts", "tsx", "js", "mjs", "py", "rs", "sql", "html", "css", "sh", "toml", "log", "xml", "env", "ini", "conf"].contains(&ext_l.as_str()) {
        "text"
    } else {
        "file"
    };
    let mut text = None;
    let mut truncated = false;
    let mut data_url = None;
    if kind == "text" && size <= 2_000_000 {
        if let Ok(s) = std::fs::read_to_string(dest) {
            const MAX: usize = 60_000;
            if s.chars().count() > MAX {
                text = Some(s.chars().take(MAX).collect());
                truncated = true;
            } else {
                text = Some(s);
            }
        }
    }
    if kind == "image" && size <= 6_000_000 {
        let bytes = std::fs::read(dest).map_err(|e| e.to_string())?;
        let mime = match ext_l.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "image/svg+xml",
        };
        data_url = Some(format!("data:{mime};base64,{}", base64_encode(&bytes)));
    }
    Ok(Attachment { rel, path: dest.display().to_string(), name, kind: kind.to_string(), size, text, truncated, data_url })
}

/// Anexo a partir de um ARQUIVO do disco (botão "anexar").
#[tauri::command(async)]
fn import_attachment(state: State<AppState>, path: String, task_id: Option<String>) -> Result<Attachment, String> {
    let src = PathBuf::from(&path);
    if !src.is_file() {
        return Err(format!("arquivo não encontrado: {path}"));
    }
    let (dir, rel_dir) = attachment_dir(&state, task_id.as_deref())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "anexo".into());
    let name = attachment_name(&dir, &base);
    let dest = dir.join(&name);
    std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    describe_attachment(&dest, name.clone(), format!("{rel_dir}/{name}"))
}

/// Grava um arquivo de REFERÊNCIA gerado pelo app (ex.: EPIC.md compilado) com o nome exato, numa pasta
/// própria em .cardume/tmp/refs/ (ignorada pelo git), e devolve o caminho absoluto pra ir em `refs` do new_task.
/// Diferente dos anexos, o nome não é slugificado — o prompt cita ".cardume/refs/EPIC.md" literalmente.
#[tauri::command(async)]
fn write_ref_file(state: State<AppState>, name: String, text: String) -> Result<String, String> {
    let repo = repo_of(&state)?;
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    if safe.is_empty() || safe.starts_with('.') { return Err("nome de referência inválido".into()); }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = repo.join(".cardume").join("tmp").join("refs").join(stamp.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&safe);
    std::fs::write(&dest, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(dest.display().to_string())
}

/// Anexo a partir de BYTES (Ctrl+V de um print, arrastar um arquivo pro chat) —
/// o webview não tem o caminho, manda o conteúdo em base64.
#[tauri::command(async)]
fn import_attachment_data(state: State<AppState>, name: String, data_b64: String, task_id: Option<String>) -> Result<Attachment, String> {
    let bytes = base64_decode(&data_b64).ok_or("base64 inválido")?;
    if bytes.is_empty() {
        return Err("anexo vazio".into());
    }
    if bytes.len() > 25_000_000 {
        return Err("anexo maior que 25 MB".into());
    }
    let (dir, rel_dir) = attachment_dir(&state, task_id.as_deref())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = if name.trim().is_empty() { "anexo".to_string() } else { name.trim().to_string() };
    let name = attachment_name(&dir, &base);
    let dest = dir.join(&name);
    std::fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
    describe_attachment(&dest, name.clone(), format!("{rel_dir}/{name}"))
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let mut n: u32 = 0;
        let mut pad = 0;
        for (i, &c) in chunk.iter().enumerate() {
            if c == b'=' {
                pad += 1;
                n <<= 6;
            } else {
                n = (n << 6) | val(c)?;
            }
            let _ = i;
        }
        for _ in chunk.len()..4 {
            n <<= 6;
            pad += 1;
        }
        let b = n.to_be_bytes();
        out.push(b[1]);
        if pad < 2 {
            out.push(b[2]);
        }
        if pad < 1 {
            out.push(b[3]);
        }
    }
    Some(out)
}

#[tauri::command]
async fn import_agent_files(app: tauri::AppHandle) -> Vec<serde_json::Value> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter("Markdown", &["md", "markdown"])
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
                if let Ok(content) = std::fs::read_to_string(&pb) {
                    let name = pb
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    out.push(serde_json::json!({ "filename": name, "content": content }));
                }
            }
        }
    }
    out
}

#[tauri::command(async)]
fn remove_task(state: State<AppState>, task_id: String) -> Result<(), String> {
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

/// Caminho do log do webview: no Mac fica /tmp/constellation-web.log (scripts e o time leem ali);
/// no Windows/Linux, a pasta temporária do sistema (E10 — o /tmp fixo não existe no Windows).
fn web_log_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        PathBuf::from("/tmp/constellation-web.log")
    } else {
        std::env::temp_dir().join("constellation-web.log")
    }
}
/// Espelha o console do webview no log acima — sem isso,
/// erro de JS nos ticks é invisível e vira caça às cegas.
#[tauri::command(async)]
fn web_log(line: String) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(web_log_path()) {
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{ts} {}", line.chars().take(600).collect::<String>());
    }
}

/// Notificação NATIVA com clique útil. macOS: UNUserNotificationCenter (notif_mac.rs)
/// com o id da tarefa no userInfo — o clique volta pelo delegate como evento
/// "notif-open". Erro (sem permissão, fora do .app) volta pro front, que cai no
/// tauri-plugin-notification. Linux/Windows: plugin direto (sem roteamento do clique).
#[tauri::command(async)]
async fn notify_native(app: tauri::AppHandle, title: String, body: String, task_id: Option<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        notif_mac::post(title, body, task_id).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = task_id;
        app.notification().builder().title(title).body(body).show().map_err(|e| e.to_string())
    }
}

/// Permissão de notificação do app: authorized · denied · notDetermined ·
/// provisional · unsupported (fora do macOS, ou binário fora do .app — o front
/// então usa a checagem do plugin).
#[tauri::command(async)]
async fn notif_status() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        notif_mac::status().await
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok("unsupported".to_string())
    }
}

/// Abre Ajustes do Sistema › Notificações (URL fixa — o open_url só aceita http/https).
/// Abre os Ajustes do Sistema na privacidade de ARQUIVOS (bug 21/10: pasta do projeto bloqueada pelo macOS).
/// `kind`: "files" (Arquivos e Pastas) ou "full" (Acesso Total ao Disco). URL fixa — o front não escolhe o destino.
#[tauri::command(async)]
fn open_privacy_settings(kind: Option<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let url = if kind.as_deref() == Some("full") { "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles" } else { "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders" };
        os_open(std::ffi::OsStr::new(url)).map_err(|e| format!("não consegui abrir os Ajustes do Sistema: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        Err("disponível só no macOS".to_string())
    }
}

#[tauri::command(async)]
fn notif_open_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        os_open(std::ffi::OsStr::new("x-apple.systempreferences:com.apple.Notifications-Settings.extension"))
            .map_err(|e| format!("não consegui abrir os Ajustes do Sistema: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("disponível só no macOS".to_string())
    }
}

// ===================== PREVIEW: "o app caiu → subir de novo" =====================
// O agente sobe o servidor de preview DENTRO do grupo de processos dele — quando o turno
// acaba, o motor mata o grupo e o link anunciado ('PREVIEW: http://127.0.0.1:PORTA/…')
// morre junto. Aqui o app (1) sabe se o preview está no ar (preview_alive), (2) sabe COMO
// subir (preview_info: .cardume/preview.json gravado pelo agente, ou um palpite pelo
// package.json/manage.py) e (3) sobe num grupo PRÓPRIO, que sobrevive ao fim do turno
// (preview_start/preview_stop/preview_log_tail). Só roda com clique explícito do humano.

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct PreviewInfo {
    cmd: String,
    cwd: String,
    url: Option<String>,
    env: HashMap<String, String>,
    guessed: bool,
}

/// Saída de um preview que o app subiu e que JÁ terminou (task_id → código), pra UI
/// distinguir "subindo" de "morreu no caminho".
static PREVIEW_EXITS: std::sync::OnceLock<Mutex<HashMap<String, Option<i32>>>> = std::sync::OnceLock::new();
fn preview_exits() -> &'static Mutex<HashMap<String, Option<i32>>> { PREVIEW_EXITS.get_or_init(|| Mutex::new(HashMap::new())) }

/// host:porta de uma URL de preview — SÓ loopback (127.0.0.1 / localhost / [::1]) e http(s).
/// Qualquer outro host é recusado: o app nunca sonda/abre máquina de terceiros por aqui.
fn preview_host_port(url: &str) -> Result<(String, u16), String> {
    let u = url.trim();
    let (rest, def_port) = if let Some(r) = u.strip_prefix("http://") { (r, 80u16) }
        else if let Some(r) = u.strip_prefix("https://") { (r, 443u16) }
        else { return Err("preview precisa ser http(s)".into()) };
    let auth = rest.split(|c| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    if auth.is_empty() || auth.contains('@') { return Err("url de preview inválida".into()); }
    let (host, port) = if let Some(r) = auth.strip_prefix('[') {
        let end = r.find(']').ok_or("url de preview inválida")?;
        let h = &r[..end];
        let tail = &r[end + 1..];
        let p = if let Some(p) = tail.strip_prefix(':') { p.parse::<u16>().map_err(|_| "porta inválida")? } else if tail.is_empty() { def_port } else { return Err("url de preview inválida".into()) };
        (h.to_string(), p)
    } else {
        match auth.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().map_err(|_| "porta inválida")?),
            None => (auth.to_string(), def_port),
        }
    };
    let h = host.to_ascii_lowercase();
    if !matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err("só dá pra checar preview local (127.0.0.1 / localhost)".into());
    }
    if port == 0 { return Err("porta inválida".into()); }
    Ok((h, port))
}

/// TCP connect com teto curto. `localhost` tenta 127.0.0.1 e ::1 (Node 17+ às vezes só escuta no ::1).
fn preview_alive_url(url: &str, timeout_ms: u64) -> Result<bool, String> {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
    let (host, port) = preview_host_port(url)?;
    let ips: Vec<IpAddr> = match host.as_str() {
        "127.0.0.1" => vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        "::1" => vec![IpAddr::V6(Ipv6Addr::LOCALHOST)],
        _ => vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)],
    };
    let to = std::time::Duration::from_millis(timeout_ms);
    Ok(ips.into_iter().any(|ip| TcpStream::connect_timeout(&SocketAddr::new(ip, port), to).is_ok()))
}

/// Lê .cardume/preview.json da worktree (gravado pelo agente quando sobe o servidor).
fn preview_read_json(wt: &Path) -> Option<PreviewInfo> {
    let raw = std::fs::read_to_string(wt.join(".cardume").join("preview.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let cmd = v.get("cmd").and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())?;
    let cwd = v.get("cwd").and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| ".".into());
    let url = v.get("url").and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| preview_host_port(s).is_ok());
    let mut env = HashMap::new();
    if let Some(o) = v.get("env").and_then(|x| x.as_object()) {
        for (k, val) in o {
            // PATH do projeto não substitui o do app (senão some o node/npm) — o resto passa
            if k.eq_ignore_ascii_case("PATH") || k.is_empty() { continue; }
            let s = match val { serde_json::Value::String(s) => s.clone(), serde_json::Value::Null => continue, other => other.to_string() };
            env.insert(k.clone(), s);
        }
    }
    Some(PreviewInfo { cmd, cwd, url, env, guessed: false })
}

/// Palpite quando o agente não gravou o preview.json (tarefas antigas): scripts do
/// package.json (dev → start, com o gerenciador do lockfile), vite/next soltos, Django
/// (manage.py) e FastAPI óbvio (main.py com FastAPI()). Procura na raiz e em pastas
/// de front comuns.
fn preview_guess(wt: &Path) -> Option<PreviewInfo> {
    let dirs = [".", "frontend", "web", "app", "client", "ui"];
    for d in dirs {
        let dir = if d == "." { wt.to_path_buf() } else { wt.join(d) };
        let pj = dir.join("package.json");
        let Ok(raw) = std::fs::read_to_string(&pj) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
        let has = |f: &str| dir.join(f).is_file() || wt.join(f).is_file();
        let pm = if has("pnpm-lock.yaml") { "pnpm" } else if has("yarn.lock") { "yarn" } else if has("bun.lockb") || has("bun.lock") { "bun" } else { "npm" };
        let scripts = v.get("scripts").and_then(|s| s.as_object());
        let script = |n: &str| scripts.and_then(|s| s.get(n)).and_then(|x| x.as_str()).is_some();
        let cmd = if script("dev") {
            match pm { "npm" => "npm run dev".to_string(), "bun" => "bun run dev".to_string(), p => format!("{p} dev") }
        } else if script("start") {
            match pm { "bun" => "bun run start".to_string(), p => format!("{p} start") }
        } else {
            let dep = |n: &str| ["dependencies", "devDependencies"].iter().any(|k| v.get(k).and_then(|o| o.get(n)).is_some());
            if dep("vite") { "npx vite".to_string() } else if dep("next") { "npx next dev".to_string() } else { continue }
        };
        return Some(PreviewInfo { cmd, cwd: d.to_string(), url: None, env: HashMap::new(), guessed: true });
    }
    let py = if cfg!(windows) { "python" } else { "python3" };
    if wt.join("manage.py").is_file() {
        return Some(PreviewInfo { cmd: format!("{py} manage.py runserver 127.0.0.1:8000"), cwd: ".".into(), url: None, env: HashMap::new(), guessed: true });
    }
    for (file, module) in [("main.py", "main:app"), ("app/main.py", "app.main:app")] {
        if let Ok(src) = std::fs::read_to_string(wt.join(file)) {
            if src.contains("FastAPI(") {
                return Some(PreviewInfo { cmd: format!("{py} -m uvicorn {module} --host 127.0.0.1 --port 8000"), cwd: ".".into(), url: None, env: HashMap::new(), guessed: true });
            }
        }
    }
    None
}

/// preview.json → senão palpite. A URL anunciada no chat (se houver) completa o palpite.
fn preview_info_for(wt: &Path, url: Option<String>) -> Option<PreviewInfo> {
    let announced = url.filter(|u| preview_host_port(u).is_ok());
    if let Some(mut i) = preview_read_json(wt) {
        if i.url.is_none() { i.url = announced; }
        return Some(i);
    }
    preview_guess(wt).map(|mut i| { i.url = announced; i })
}

/// Pasta de trabalho do preview DENTRO da worktree (sem '..', sem caminho absoluto fora dela).
fn preview_cwd(wt: &Path, cwd: &str) -> Result<PathBuf, String> {
    let rel = Path::new(cwd.trim());
    if rel.is_absolute() || rel.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_) | std::path::Component::RootDir)) {
        return Err(format!("pasta do preview fora da tarefa: {cwd}"));
    }
    let p = if cwd.trim().is_empty() || cwd.trim() == "." { wt.to_path_buf() } else { wt.join(rel) };
    if !p.is_dir() { return Err(format!("a pasta do preview não existe: {cwd}")); }
    Ok(p)
}

fn preview_log_path(wt: &Path) -> PathBuf { wt.join(".cardume").join("logs").join("preview.log") }

/// Mata o preview rastreado da tarefa (se houver). true = havia um.
fn preview_kill(procs: &Arc<Mutex<HashMap<String, i32>>>, task_id: &str) -> bool {
    let pid = procs.lock().ok().and_then(|mut m| m.remove(&format!("preview:{task_id}")));
    if let Some(p) = pid {
        signal_group(p, procsig::TERM);
        std::thread::sleep(std::time::Duration::from_millis(300));
        if pid_alive(p) { signal_group(p, procsig::KILL); }
        true
    } else { false }
}

/// Sobe o preview num grupo PRÓPRIO (não morre com o turno do agente); stdout+stderr no
/// .cardume/logs/preview.log (zerado a cada subida). Devolve o pid do líder do grupo.
fn preview_spawn(procs: &Arc<Mutex<HashMap<String, i32>>>, task_id: &str, wt: &Path, info: &PreviewInfo) -> Result<i32, String> {
    use std::io::Write;
    preview_kill(procs, task_id);
    let dir = preview_cwd(wt, &info.cwd)?;
    let logp = preview_log_path(wt);
    if let Some(d) = logp.parent() { std::fs::create_dir_all(d).map_err(|e| format!("não criei a pasta de log: {e}"))?; }
    let mut log = std::fs::File::create(&logp).map_err(|e| format!("não abri o log do preview: {e}"))?;
    let _ = writeln!(log, "$ {}   (em {})", info.cmd, if info.cwd.is_empty() { "." } else { &info.cwd });
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(&info.cmd);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(&info.cmd);
        c
    };
    // PATH do app (node/nvm/homebrew) + binários locais do projeto (.venv, node_modules/.bin)
    let sep = if cfg!(windows) { ";" } else { ":" };
    let bin = if cfg!(windows) { "Scripts" } else { "bin" };
    let mut local: Vec<String> = vec![];
    for base in [dir.clone(), wt.to_path_buf()] {
        for sub in [base.join("node_modules").join(".bin"), base.join(".venv").join(bin)] {
            if sub.is_dir() { let s = sub.display().to_string(); if !local.contains(&s) { local.push(s); } }
        }
    }
    let path = if local.is_empty() { checks_path_env() } else { format!("{}{sep}{}", local.join(sep), checks_path_env()) };
    cmd.current_dir(&dir).env("PATH", path).env("BROWSER", "none").env("NO_COLOR", "1").env("FORCE_COLOR", "0");
    for (k, v) in &info.env { cmd.env(k, v); }
    cmd.stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::from(err));
    detach_new_group(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("não consegui rodar o comando do preview: {e}"))?;
    let pid = child.id() as i32;
    if let Ok(mut m) = procs.lock() { m.insert(format!("preview:{task_id}"), pid); }
    if let Ok(mut m) = preview_exits().lock() { m.remove(task_id); }
    let (procs2, tid) = (procs.clone(), task_id.to_string());
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        // só limpa se ainda é ESTE processo (uma nova subida pode já ter trocado o pid)
        let mine = procs2.lock().ok().map(|mut m| {
            let k = format!("preview:{tid}");
            if m.get(&k) == Some(&pid) { m.remove(&k); true } else { false }
        }).unwrap_or(false);
        if mine { if let Ok(mut m) = preview_exits().lock() { m.insert(tid, code); } }
    });
    Ok(pid)
}

/// Últimas `n` linhas do log do preview.
fn preview_tail(wt: &Path, n: usize) -> String {
    let raw = std::fs::read(preview_log_path(wt)).unwrap_or_default();
    let s = String::from_utf8_lossy(&raw);
    let lines: Vec<&str> = s.lines().collect();
    let from = lines.len().saturating_sub(n);
    lines[from..].iter().map(|l| l.chars().take(400).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// O preview está no ar? Só loopback; TCP connect com ~800ms de teto.
#[tauri::command(async)]
fn preview_alive(url: String) -> Result<bool, String> {
    preview_alive_url(&url, 800)
}

/// Saúde da Prévia ANTES de mostrar um endereço local (nunca tela branca): a pasta da tarefa existe? o servidor
/// responde algo além de 404/conexão recusada? `verdict`: ok | down (servidor parou) | gone (tarefa integrada, pasta
/// removida). `tail` = fim do log da prévia (o que o app subiu), pra tela mostrar o erro curto.
#[tauri::command(async)]
fn preview_health(state: State<AppState>, task_id: String, url: String) -> Result<serde_json::Value, String> {
    let (host, port) = preview_host_port(&url)?;
    let wt = task_worktree(&state, &task_id);
    let wt_gone = matches!(&wt, Err(e) if e == WT_GONE);
    let path = orfaos::url_path(&url);
    let status = orfaos::http_status(&host, port, &path, 1500);
    let root_status = if status == Some(404) && path != "/" { orfaos::http_status(&host, port, "/", 1500) } else { status };
    let tail = wt.as_ref().ok().map(|w| preview_tail(w, 12)).unwrap_or_default();
    // integrada de verdade (merged/done) — cancelada/abortada não diz "já foi integrada"
    let merged = (|| -> Option<bool> {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        let conn = open(&db).ok()?;
        conn.query_row("SELECT status FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)).ok().map(|s| matches!(s.as_str(), "merged" | "done"))
    })().unwrap_or(false);
    Ok(serde_json::json!({ "verdict": orfaos::verdict(wt_gone, status, root_status), "wtGone": wt_gone, "status": status, "rootStatus": root_status, "finished": merged, "tail": tail }))
}

/// Como subir o preview desta tarefa: .cardume/preview.json (do agente) ou palpite
/// (`guessed: true`). `url` = a última anunciada no chat, completa o palpite. null = não sei.
#[tauri::command(async)]
fn preview_info(state: State<AppState>, task_id: String, url: Option<String>) -> Result<Option<PreviewInfo>, String> {
    let wt = match task_worktree(&state, &task_id) { Ok(w) => w, Err(_) => return Ok(None) };
    Ok(preview_info_for(&wt, url))
}

/// Sobe o preview (clique do humano). Retorna rápido; a UI checa preview_alive até subir.
#[tauri::command(async)]
fn preview_start(state: State<AppState>, task_id: String, url: Option<String>) -> Result<PreviewInfo, String> {
    let wt = task_worktree(&state, &task_id)?;
    let info = preview_info_for(&wt, url).ok_or("não sei como subir este app — peça pro agente subir e gravar .cardume/preview.json")?;
    preview_spawn(&state.procs, &task_id, &wt, &info)?;
    web_log(format!("[preview] {task_id}: subindo `{}` em {}", info.cmd, info.cwd));
    Ok(info)
}

// ===== Prévia + modo design (spec-navegador-design; lógica em navegador.rs) =====
/// Abre (ou reaproveita) o proxy da Prévia desta tarefa pra origem de `url`. Devolve a origem do proxy (src do iframe).
#[tauri::command(async)]
fn browser_open(state: State<AppState>, task_id: String, url: String) -> Result<navegador::BrowserInfo, String> {
    let cli = match engine_cli_path() { Some(c) => c, None => cli_path(&repo_of(&state)?) };
    if !Path::new(&cli).is_file() { return Err(format!("motor do Starfork não encontrado ({cli}) — reinstale o app")); }
    navegador::open(&task_id, &url, |origin| {
        let mut c = node_cmd();
        c.args(["--disable-warning=ExperimentalWarning", &cli, "browser-proxy", "--target", origin]);
        c.env_remove("CARDUME_ROLE");
        c
    })
}

/// Derruba o proxy da Prévia da tarefa (aba fechada / tarefa terminou). true = havia um.
#[tauri::command(async)]
fn browser_close(task_id: String) -> Result<bool, String> {
    Ok(navegador::close(&task_id))
}

/// Print de um pedaço da janela (px CSS do app). `dest`: "attachment" → anexo da tarefa (.cardume/refs, volta o
/// Attachment com miniatura) · "artifact" → `.cardume/artifacts/browser-<n>.png` da worktree (prova).
#[tauri::command]
async fn browser_snapshot(app: tauri::AppHandle, state: State<'_, AppState>, task_id: String, rect: navegador::SnapRect, dest: String, name: Option<String>) -> Result<serde_json::Value, String> {
    let png = navegador::snapshot(&app, rect).await?;
    save_snapshot(&state, &task_id, png, &dest, name)
}

/// Print do Navegador de uma aba (o WKWebView filho — navexterno.rs) → prova ou anexo da demanda, igual à Prévia.
#[tauri::command]
async fn web_snapshot(app: tauri::AppHandle, state: State<'_, AppState>, task_id: String, label: String, dest: String, name: Option<String>) -> Result<serde_json::Value, String> {
    let png = navexterno::snapshot(&app, &label).await?;
    save_snapshot(&state, &task_id, png, &dest, name)
}

/// PNG → `.cardume/artifacts/browser-<n>.png` (dest "artifact", vale como prova) ou anexo da tarefa (.cardume/refs).
fn save_snapshot(state: &State<'_, AppState>, task_id: &str, png: Vec<u8>, dest: &str, name: Option<String>) -> Result<serde_json::Value, String> {
    let task_id = task_id.to_string();
    if png.is_empty() { return Err("print vazio".into()); }
    if dest == "artifact" {
        let (wt, _) = task_wt_base(&state, &task_id)?;
        let dir = wt.join(".cardume").join("artifacts");
        std::fs::create_dir_all(&dir).map_err(|e| format!("não criei a pasta de artefatos: {e}"))?;
        let n = navegador::next_artifact_name(&dir);
        std::fs::write(dir.join(&n), &png).map_err(|e| format!("não salvei o print: {e}"))?;
        web_log(format!("[navegador] {task_id}: print salvo em .cardume/artifacts/{n}"));
        return Ok(serde_json::json!({ "name": n, "rel": format!(".cardume/artifacts/{n}"), "size": png.len() }));
    }
    let (dir, rel_dir) = attachment_dir(&state, Some(&task_id))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "elemento.png".into());
    let fname = attachment_name(&dir, &base);
    std::fs::write(dir.join(&fname), &png).map_err(|e| e.to_string())?;
    let a = describe_attachment(&dir.join(&fname), fname.clone(), format!("{rel_dir}/{fname}"))?;
    serde_json::to_value(a).map_err(|e| e.to_string())
}

/// Derruba o preview que o app subiu (se houver).
#[tauri::command(async)]
fn preview_stop(state: State<AppState>, task_id: String) -> Result<bool, String> {
    Ok(preview_kill(&state.procs, &task_id))
}

/// Final do log + estado do processo que o app subiu: {log, running, exited, exitCode}.
#[tauri::command(async)]
fn preview_log_tail(state: State<AppState>, task_id: String) -> Result<serde_json::Value, String> {
    let wt = task_worktree(&state, &task_id)?;
    let pid = state.procs.lock().ok().and_then(|m| m.get(&format!("preview:{task_id}")).copied());
    let running = pid.map(pid_alive).unwrap_or(false);
    let exit = preview_exits().lock().ok().and_then(|m| m.get(&task_id).copied());
    Ok(serde_json::json!({ "log": preview_tail(&wt, 60), "running": running, "exited": exit.is_some(), "exitCode": exit.flatten() }))
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sf-pv-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn host_validation_only_loopback() {
        assert_eq!(preview_host_port("http://127.0.0.1:5173/x?y=1").unwrap(), ("127.0.0.1".into(), 5173));
        assert_eq!(preview_host_port("http://localhost:3000").unwrap(), ("localhost".into(), 3000));
        assert_eq!(preview_host_port("http://[::1]:8080/").unwrap(), ("::1".into(), 8080));
        assert_eq!(preview_host_port("https://127.0.0.1/").unwrap(), ("127.0.0.1".into(), 443));
        assert_eq!(preview_host_port("http://LOCALHOST:1/").unwrap().1, 1);
        for bad in ["http://example.com:80/", "http://10.0.0.2:3000", "http://127.0.0.1.evil.com:80/", "http://evil@127.0.0.1:80/",
                    "ftp://127.0.0.1:21", "file:///etc/passwd", "http://0.0.0.0:3000", "http://127.0.0.1:0/", "http://127.0.0.1:abc", "http://[::2]:80/", ""] {
            assert!(preview_host_port(bad).is_err(), "devia recusar {bad}");
            assert!(preview_alive_url(bad, 50).is_err());
        }
    }
    #[test]
    fn guess_from_package_json_and_python() {
        let d = tmp("guess");
        assert!(preview_guess(&d).is_none());
        std::fs::write(d.join("package.json"), r#"{"scripts":{"start":"node s.js","dev":"vite"}}"#).unwrap();
        assert_eq!(preview_guess(&d).unwrap().cmd, "npm run dev");
        std::fs::write(d.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(preview_guess(&d).unwrap().cmd, "pnpm dev");
        std::fs::remove_file(d.join("pnpm-lock.yaml")).unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts":{"start":"node s.js"}}"#).unwrap();
        std::fs::write(d.join("yarn.lock"), "").unwrap();
        assert_eq!(preview_guess(&d).unwrap().cmd, "yarn start");
        std::fs::write(d.join("package.json"), r#"{"devDependencies":{"vite":"5"}}"#).unwrap();
        assert_eq!(preview_guess(&d).unwrap().cmd, "npx vite");
        // front numa subpasta
        let d2 = tmp("guess2");
        std::fs::create_dir_all(d2.join("frontend")).unwrap();
        std::fs::write(d2.join("frontend/package.json"), r#"{"scripts":{"dev":"next dev"}}"#).unwrap();
        let g = preview_guess(&d2).unwrap();
        assert_eq!((g.cmd.as_str(), g.cwd.as_str(), g.guessed), ("npm run dev", "frontend", true));
        // python
        let d3 = tmp("guess3");
        std::fs::write(d3.join("manage.py"), "").unwrap();
        assert!(preview_guess(&d3).unwrap().cmd.contains("manage.py runserver"));
        let d4 = tmp("guess4");
        std::fs::write(d4.join("main.py"), "app = FastAPI()\n").unwrap();
        assert!(preview_guess(&d4).unwrap().cmd.contains("uvicorn main:app"));
        for x in [d, d2, d3, d4] { let _ = std::fs::remove_dir_all(x); }
    }
    #[test]
    fn json_wins_over_guess_and_cwd_is_confined() {
        let d = tmp("json");
        std::fs::write(d.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        std::fs::create_dir_all(d.join(".cardume")).unwrap();
        std::fs::write(d.join(".cardume/preview.json"), r#"{"cmd":"npm run dev -- --port 5190","cwd":".","url":"http://127.0.0.1:5190/x","env":{"A":"1","PATH":"/nope","N":2}}"#).unwrap();
        let i = preview_info_for(&d, Some("http://127.0.0.1:9/".into())).unwrap();
        assert_eq!(i.cmd, "npm run dev -- --port 5190");
        assert_eq!(i.url.as_deref(), Some("http://127.0.0.1:5190/x"));
        assert!(!i.guessed);
        assert_eq!(i.env.get("A").map(|s| s.as_str()), Some("1"));
        assert_eq!(i.env.get("N").map(|s| s.as_str()), Some("2"));
        assert!(!i.env.contains_key("PATH"));
        // url de outro host no json é ignorada; a anunciada completa
        std::fs::write(d.join(".cardume/preview.json"), r#"{"cmd":"x","url":"http://evil.com/"}"#).unwrap();
        assert_eq!(preview_info_for(&d, Some("http://127.0.0.1:9/".into())).unwrap().url.as_deref(), Some("http://127.0.0.1:9/"));
        assert!(preview_cwd(&d, "../").is_err());
        assert!(preview_cwd(&d, "/etc").is_err());
        assert!(preview_cwd(&d, "nao-existe").is_err());
        assert_eq!(preview_cwd(&d, ".").unwrap(), d);
        let _ = std::fs::remove_dir_all(d);
    }
    /// Teste FUNCIONAL de verdade: sobe um http.server (python) via preview.json, espera
    /// ficar no ar, confere o log e derruba — nada fica rodando.
    #[test]
    fn real_start_alive_stop() {
        if Command::new("python3").arg("--version").output().is_err() { eprintln!("sem python3 — pulando"); return; }
        let d = tmp("real");
        let port = { let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
        let url = format!("http://127.0.0.1:{port}/");
        std::fs::create_dir_all(d.join(".cardume")).unwrap();
        std::fs::create_dir_all(d.join("site")).unwrap();
        std::fs::write(d.join("site/index.html"), "ola").unwrap();
        std::fs::write(d.join(".cardume/preview.json"), format!(r#"{{"cmd":"python3 -m http.server {port} --bind 127.0.0.1","cwd":"site","url":"{url}"}}"#)).unwrap();
        assert_eq!(preview_alive_url(&url, 300), Ok(false));
        let procs: Arc<Mutex<HashMap<String, i32>>> = Arc::new(Mutex::new(HashMap::new()));
        let info = preview_info_for(&d, None).unwrap();
        let pid = preview_spawn(&procs, "t1", &d, &info).unwrap();
        let mut up = false;
        for _ in 0..50 { if preview_alive_url(&url, 300) == Ok(true) { up = true; break; } std::thread::sleep(std::time::Duration::from_millis(200)); }
        assert!(up, "o http.server não subiu; log:\n{}", preview_tail(&d, 60));
        assert!(pid_alive(pid));
        assert!(preview_tail(&d, 60).contains("python3 -m http.server"));
        // nova subida mata a anterior (um preview por tarefa)
        assert!(preview_kill(&procs, "t1"));
        let mut down = false;
        for _ in 0..25 { if preview_alive_url(&url, 200) == Ok(false) { down = true; break; } std::thread::sleep(std::time::Duration::from_millis(200)); }
        assert!(down, "o preview não caiu depois do stop");
        assert!(!preview_kill(&procs, "t1"));
        // comando que morre na hora → exit registrado (a UI mostra "falhou" + log)
        std::fs::write(d.join(".cardume/preview.json"), r#"{"cmd":"echo quebrou; exit 3"}"#).unwrap();
        let info2 = preview_info_for(&d, None).unwrap();
        preview_spawn(&procs, "t2", &d, &info2).unwrap();
        let mut code = None;
        for _ in 0..25 { if let Some(c) = preview_exits().lock().unwrap().get("t2").copied() { code = Some(c); break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
        assert_eq!(code, Some(Some(3)));
        assert!(preview_tail(&d, 60).contains("quebrou"));
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Túnel TLS do preview local pro CELULAR (cloudflared quick tunnel): URL
/// https aleatória e impossível de adivinhar, criptografia fim a fim da
/// Cloudflare. O processo fica rastreado como "tunnel:<task>" (parar mata).
#[tauri::command(async)]
fn tunnel_start(state: State<AppState>, task_id: String, url: String) -> Result<String, String> {
    let bin = ["/opt/homebrew/bin/cloudflared", "/opt/homebrew/opt/cloudflared/bin/cloudflared", "/usr/local/bin/cloudflared"]
        .iter()
        .find(|p| std::path::Path::new(p).is_file())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "cloudflared".to_string());
    // um túnel por tarefa: derruba o anterior se existir
    {
        let key = format!("tunnel:{task_id}");
        if let Ok(mut m) = state.procs.lock() {
            if let Some(old) = m.remove(&key) {
                signal_group(old, procsig::TERM);
            }
        }
    }
    // O --url do cloudflared precisa ser a ORIGEM (scheme://host:porta) — com
    // caminho ele registra mas não roteia (530). O caminho/subpágina volta na
    // URL pública pelo chamador. E o Host reescrito pro host local faz o Vite
    // (e afins) aceitarem a requisição sem nenhuma config no projeto.
    let rest = url.trim_start_matches("http://").trim_start_matches("https://");
    let host_header = rest.split('/').next().unwrap_or("127.0.0.1").to_string();
    let scheme = if url.starts_with("https://") { "https" } else { "http" };
    let origin = format!("{scheme}://{host_header}");
    let mut cmd = Command::new(&bin);
    // http2: o transporte QUIC dá 530 intermitente em algumas redes
    cmd.args(["tunnel", "--no-autoupdate", "--protocol", "http2", "--http-host-header", &host_header, "--url", &origin]);
    detach_new_group(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("cloudflared não encontrado ({e}). Instale com: brew install cloudflared"))?;
    let pid = child.id() as i32;
    // cloudflared loga a URL pública no stderr — lê até achar (teto ~25s)
    let stderr = child.stderr.take().ok_or("sem stderr do cloudflared")?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(m) = line.split_whitespace().find(|w| w.contains(".trycloudflare.com")) {
                let _ = tx.send(m.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':' && c != '/' && c != '.' && c != '-').to_string());
            }
            if line.contains("ERR") {
                web_log(format!("[tunnel] {}", line.chars().take(200).collect::<String>()));
            }
        }
    });
    let public = match rx.recv_timeout(std::time::Duration::from_secs(25)) {
        Ok(p) => p,
        Err(_) => {
            signal_group(pid, procsig::KILL);
            return Err("o túnel não respondeu em 25s (rede?) — tente de novo".to_string());
        }
    };
    // HEALTH-CHECK: só entrega túnel que RESPONDE (DNS + conector prontos).
    // 530/000 são estados transitórios — insiste até ~90s; persiste = mata.
    let mut healthy = false;
    for _ in 0..18 {
        if let Ok(o) = Command::new("curl")
            .args(["-s", "-o", "/dev/null", "--max-time", "8", "-w", "%{http_code}", &public])
            .output()
        {
            let code = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if code != "000" && code != "530" && code != "502" {
                healthy = true;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    if !healthy {
        signal_group(pid, procsig::KILL);
        return Err("túnel criado mas não ficou acessível (530) — tente de novo".to_string());
    }
    if let Ok(mut m) = state.procs.lock() {
        m.insert(format!("tunnel:{task_id}"), pid);
    }
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(public)
}

/// Derruba o túnel da tarefa (se houver).
#[tauri::command(async)]
fn tunnel_stop(state: State<AppState>, task_id: String) -> Result<(), String> {
    if let Ok(mut m) = state.procs.lock() {
        if let Some(pid) = m.remove(&format!("tunnel:{task_id}")) {
            signal_group(pid, procsig::TERM);
        }
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Quem notifica é o APP (UNUserNotificationCenter/plugin). As do motor via osascript saem como
    // "Editor de Script" (clicar abre o editor) e duplicam as do app: cala em TODO processo filho
    // (spawn_tracked já seta; aqui cobre qualquer outro caminho que suba o motor). Antes de qualquer thread.
    std::env::set_var("CARDUME_NOTIFY", "0");
    web_log("[rust] app iniciou".to_string());
    // GH_TOKEN/GITHUB_TOKEN herdados de quem abriu o app (ex.: um script que fez `open` com a variável exportada) TRAVAM a
    // troca de conta do GitHub ("The value of the GH_TOKEN environment variable is being used for authentication") e fazem
    // todo gh/git usar uma conta fixa. O app usa as contas guardadas no gh; quando precisa de uma conta específica, passa o
    // token só pro processo filho. 29/10: dono não conseguia trocar de conta depois de um deploy.
    for k in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if std::env::var_os(k).is_some() {
            std::env::remove_var(k);
            web_log(format!("[rust] {k} herdado do ambiente ignorado (o app usa as contas do gh)"));
        }
    }
    // RUNTIME PRÓPRIO COM FOLGA: o padrão do Tauri tem 1 thread por núcleo (10 aqui) e os comandos
    // `#[tauri::command(async)]` síncronos rodam DIRETO nessas threads. Comandos que esperam algo externo
    // (IA, OAuth, processos) ocupavam as 10 e o snapshot nem executava — sonda registrou "runtime SATURADO:
    // tarefa não rodou em 60s" logo após os "snapshot demorou >8s" (24/09). 64 threads = sem fila.
    {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(64)
            .thread_name("constellation-rt")
            .enable_all()
            .build()
            .expect("runtime do app");
        tauri::async_runtime::set(rt.handle().clone());
        std::mem::forget(rt); // vive o app inteiro
    }
    // DIAGNÓSTICO: a cada 2s agenda uma tarefa vazia no runtime e mede quanto ela espera pra rodar.
    // Espera alta = threads do runtime todas ocupadas por comandos bloqueantes (o snapshot fica na fila).
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let t0 = std::time::Instant::now();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        tauri::async_runtime::spawn(async move { let _ = tx.send(()); });
        if rx.recv_timeout(std::time::Duration::from_secs(60)).is_err() { web_log("[rust] runtime SATURADO: tarefa não rodou em 60s".to_string()); continue; }
        let ms = t0.elapsed().as_millis();
        if ms > 500 { web_log(format!("[rust] runtime ocupado: tarefa esperou {ms}ms pra rodar")); }
    });
    // túneis órfãos de instâncias anteriores (setsid sobrevive ao app): limpa
    let _ = Command::new("pkill").args(["-f", "cloudflared tunnel --no-autoupdate"]).output();
    // Mac acordado enquanto o app estiver aberto: este Mac é quem atende os
    // pedidos do iPhone (task 'requested' ficava em "aguardando mac" com o Mac
    // em repouso). -i segura só o idle sleep; -w amarra à vida do processo —
    // fechou o app, o caffeinate morre junto. Tampa fechada dorme mesmo assim.
    let _ = Command::new("caffeinate").args(["-i", "-w", &std::process::id().to_string()]).spawn();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // sobra de um fechamento brusco (o app foi morto sem passar pelo Exit): nenhum agente do Comando antigo segue vivo
            std::thread::spawn(|| { let n = comando_mata_orfaos(&comando_agente_dir()); if n > 0 { web_log(format!("[agente] ao abrir, encerrei {n} agente(s) do Comando que tinham ficado vivos")); } });
            // resolve o motor bundlado pelo resolvedor de recursos do Tauri
            // (Contents/Resources no macOS; /usr/lib/<app> no .deb/.AppImage)
            use tauri::Manager;
            if let Ok(dir) = app.path().resource_dir() {
                let cand = dir.join("engine").join("cli.mjs");
                let _ = ENGINE_RESOURCE.set(cand.is_file().then_some(cand));
            }
            // notificações: delegate (clique → tarefa; banner com o app na frente) + pedido de permissão
            #[cfg(target_os = "macos")]
            notif_mac::init(app.handle().clone());
            navegador::selftest_from_env(app.handle()); // só com STARFORK_NAV_SELFTEST (autoteste do print nativo)
            ambiente::selftest_from_env(app.handle()); // só em build de depuração com STARFORK_CANVAS_SELFTEST (medição do canvas)
            // macOS: menu do app com os atalhos da tela dividida — com o foco DENTRO de um Navegador (WKWebView filho),
            // a tecla não chega no JS da janela; pelo menu ela chega (evento "sf-key"). Sem o "Fechar janela" (⌘W fecha ABA).
            #[cfg(target_os = "macos")]
            if let Err(e) = app_menu(app) { web_log(format!("[menu] não consegui montar o menu: {e}")); }
            // "Subir ambiente": derruba o que uma instância anterior (que caiu) deixou rodando
            std::thread::spawn(ambiente::sweep_boot);
            // servidores de prévia cuja worktree já foi apagada (integrada/limpa) — a Prévia mostrava branco por eles
            {
                let mut projs = read_project_list();
                if let Ok(r) = std::env::var("CARDUME_REPO") { projs.push(r); }
                std::thread::spawn(move || orfaos::sweep_boot(projs));
            }
            // depois do ENGINE_RESOURCE: o reparo usa o motor bundlado
            std::thread::spawn(claude_statusline_boot_repair);
            // MODO TERMINAL: gerenciador dos PTYs + varredura de terminais órfãos de uma execução que caiu
            term::init(app.handle().clone());
            Ok(())
        })
        .manage(AppState::from_env())
        // VÍDEOS das provas (mobile) sem base64: sfart://<tarefa>/<artefato>, com Range e escopo nas pastas de artefatos
        .register_asynchronous_uri_scheme_protocol("sfart", |ctx, request, responder| {
            use tauri::Manager;
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
            std::thread::spawn(move || {
                let st = app.state::<AppState>();
                let (status, headers, body) = media_proto::serve(&path, range.as_deref(), |task, name| {
                    let file = artifact_path(&st, task, name).ok()?;
                    // pastas permitidas: artefatos da worktree da tarefa e a cópia coletada no repo (o `within` canoniza)
                    let mut roots = Vec::new();
                    if let Ok(wt) = task_worktree(&st, task) { roots.push(wt.join(".cardume").join("artifacts")); }
                    if let Ok(repo) = repo_of(&st) { roots.push(repo.join(".cardume").join("artifacts").join(task)); }
                    Some((file, roots))
                });
                let mut b = tauri::http::Response::builder().status(status);
                for (k, v) in headers { b = b.header(k, v); }
                responder.respond(b.body(body).unwrap_or_else(|_| tauri::http::Response::new(Vec::new())));
            });
        })
        .invoke_handler(tauri::generate_handler![
            set_repo,
            docker_mem::docker_usage,
            docker_mem::docker_stop_project,
            relatorio::relatorio_salvar,
            relatorio::relatorio_pdf,
            relatorio::relatorio_mostrar,
            learn::learn_revert,
            learn::learn_check_text,
            learn::learn_import,
            amostra::agent_sample_review,
            amostra::agent_samples,
            learn::learn_history,
            agent_revert,
            agent_restore_persona,
            agent_stats::agent_stats,
            agent_stats::agent_card,
            curador::curator_state,
            curador::curator_inputs,
            curador::curator_archived,
            curador::curator_save,
            curador::curator_archive,
            curador::curator_restore,
            padroes::skills_catalog,
            padroes::skill_set_on,
            padroes::memory_archive,
            padroes::memory_unarchive,
            padroes::memory_archived,
            padroes::memory_snapshot,
            padroes::memory_history,
            padroes::memory_usage,
            prototipos::proto_list,
            prototipos::proto_read,
            prototipos::proto_write,
            prototipos::proto_asset_put,
            prototipos::proto_asset_url,
            prototipos::proto_delete,
            prototipos::proto_export_to_task,
            quadros::quadro_list,
            quadros::quadro_read,
            quadros::quadro_write,
            quadros::quadro_asset_put,
            quadros::quadro_asset_url,
            quadros::quadro_export,
            learn::agent_forget,
            device::device_cli,
            ambiente::env_detect,
            ambiente::env_up,
            ambiente::env_down,
            ambiente::env_status,
            device::device_mirror_start,
            device::device_mirror_stop,
            plan_usage::plan_usage,
            usage_ledger::usage_report,
            usage_ledger::usage_task_detail,
            claude_statusline_set,
            claude_statusline_status,
            quem::quem_set,
            memoria::memory_list,
            memoria::memory_read,
            memoria::memory_write,
            memoria::memory_delete,
            memoria::memory_move,
            memoria::memory_graph,
            memoria::memory_set_mode,
            memoria::memory_open_obsidian,
            learn::learn_pending,
            learn::learn_accept,
            learn::learn_discard,
            mesa::mesa_ask,
            ideia::ideia_save,
            ideia::ideia_read,
            ideia::ideia_list,
            ideia::ideia_delete,
            ideia::ideia_ask,
            ideia::ideia_research_mode,
            ideia::ideia_research,
            ideia::ideia_commit_doc,
            ideia::reach_status,
            ideia::reach_install,
            ideia::reach_doctor,
            ideia::reach_remove,
            fabrica::fabrica_start,
            fabrica::fabrica_read,
            fabrica::fabrica_list,
            fabrica::fabrica_stop,
            fabrica::fabrica_discard,
            fabrica::fabrica_choose,
            mesa::mesa_stop,
            mesa::mesa_resume,
            mesa::mesa_save,
            mesa::mesa_delete,
            mesa::mesa_read,
            mesa::mesa_list,
            preview_alive,
            preview_health,
            preview_info,
            preview_start,
            preview_stop,
            preview_log_tail,
            workspace_usage,
            workspace_clean,
            coordination_metrics,
            overlap_check,
            agent_edits_pending,
            agent_edits_done,
            write_epic_context,
            epic_context_requests,
            epic_requests_pending,
            epic_request_done,
            write_team_epics,
            epic_link_cli,
            task_edit_cli,
            epic_sync_cli,
            task_agent_edit,
            resolve_conflict,
            term_takeover,
            e2e_script,
            e2e_report,
            list_projects,
            set_projects_user,
            projects_scope,
            projects_owner_audit,
            assign_project_owners,
            projects_overview,
            repo_checks,
            checks_config,
            checks_save,
            task_fingerprint,
            run_checks,
            run_checks_stop,
            checks_override_log,
            deliverables_default_dir,
            save_deliverables,
            open_folder,
            file_diff,
            pr_body_ai,
            ai_spec,
            ai_estimate,
            estimate_history,
            save_estimate,
            get_estimate,
            review_state_get,
            review_state_set,
            apns_push,
            read_policy,
            publish_release,
            repo_docs,
            repo_doc_write,
            read_llm_env,
            codex_models,
            write_llm_env,
            read_llm_env_stash,
            write_llm_env_stash,
            route_ai_ping,
            list_skills,
            set_active_skills,
            set_issue_config,
            repo_remote_of,
            repo_remote_ids,
            tracker_local_get,
            tracker_local_set,
            tracker_bind_secret,
            tracker_secret_status,
            tracker_http,
            tracker_ai_build,
            issue_chat,
            issue_chat_stop,
            project_chat_stop,
            prototipo_ia::proto_ai,
            prototipo_ia::proto_ai_stop,
            quadro_ia::quadro_ai,
            quadro_ia::quadro_ai_stop,
            orq_chat_stop,
            orq_plan_stop,
            create_skill,
            import_skill_md,
            git_skills,
            list_all_tasks,
            list_done_tasks,
            read_settings,
            write_setting,
            fetch_task_ref,
            slack_send_artifact,
            open_project,
            git_init_repo,
            create_project,
            quick_project_target,
            quick_create_project,
            clone_project,
            autopilot::autopilot_start,
            autopilot::autopilot_status,
            autopilot::autopilot_stop,
            autopilot::autopilot_resume,
            autopilot::autopilot_open_report,
            reveal_project,
            ai_orchestrate,
            ai_orchestrate_chat,
            ai_file_why,
            ai_file_why_reset,
            orch_save,
            orch_list,
            orch_delete,
            patch_task_spec,
            orch_sync_base,
            orch_integrate,
            gh_accounts,
            gh_switch_account,
            gh_login_start,
            gh_login_status,
            gh_owners,
            switch_project,
            remove_project,
            snapshot,
            snapshot_stamp,
            task_events,
            build_info,
            graph,
            resolve_pending,
            add_instruction,
            rework_task,
            config,
            new_task,
            start_task,
            rerun_task,
            deliver_artifact,
            talk_task,
            extra_stage,
            review_pr,
            save_draft,
            load_draft,
            clear_draft,
            set_task_flag,
            mark_task_status,
            pause_task,
            resume_task,
            abort_task,
            stop_task,
            loop_clear,
            reorder_tasks,
            repo_remote,
            ai_chat,
            ai_chat_stop,
            ai_title,
            project_chat,
            is_dev_install,
            apply_update,
            update_manifest_public,
            apply_update_public,
            notify_native,
            notif_status,
            notif_open_settings,
            open_privacy_settings,
            web_log,
            tunnel_start,
            tunnel_stop,
            open_url,
            publish_github,
            oauth_wait_callback,
            open_artifact,
            reveal_artifact,
            push_task,
            env_check,
            ai_avail_refresh,
            ai_engines_status,
            term_ai_bins,
            ai_test,
            read_artifact_raw,
            ai_decompose,
            comando_plan,
            comando_log,
            comando_portavoz,
            comando_agente,
            vigia::vigia_config,
            vigia::vigia_config_salvar,
            vigia::vigia_repo_conferir,
            vigia::vigia_slugs,
            vigia::vigia_listar,
            vigia::vigia_varrer,
            vigia::vigia_revisar,
            vigia::vigia_parar,
            vigia::vigia_comentar,
            comando_anexos,
            pendencias_ler,
            pendencias_gravar,
            comando_agente_stop,
            comando_ponte_ler,
            comando_ponte_responder,
            comando_pagina_foto,
            comando_fala,
            comando_portavoz_stop,
            daily_digest,
            ai_daily,
            ai_daily_report,
            save_doc,
            html_to_pdf,
            task_files,
            read_file,
            write_file,
            guard_dismiss,
            rename_branch,
            read_ref,
            list_branches,
            open_pr,
            pr_de_branch,
            pr_attach_proofs,
            pr_update_report,
            provas_setting,
            pr_compare_url,
            pr_status,
            pr_sync_task,
            pr_link_task,
            reopen_pr,
            pr_ci_log,
            tests_skip,
            pr_resolve_thread,
            merge_pr,
            close_pr,
            rework_from_pr,
            merge_task,
            remove_task,
            pick_folder,
            pick_ref_files,
            import_attachment,
            import_attachment_data,
            write_ref_file,
            ai_task_report,
            set_task_model,
            write_artifact,
            save_config,
            import_agent_files,
            commit_detail,
            ai_commit_summary,
            commit_summary_cached,
            task_commits,
            task_commit_info,
            list_artifacts,
            read_artifact,
            browser_open,
            browser_close,
            browser_snapshot,
            web_snapshot,
            navexterno::web_open,
            navexterno::web_bounds,
            navexterno::web_show,
            navexterno::web_nav,
            navexterno::web_close,
            term::term_open,
            term::term_history,
            term::term_attach,
            term::term_detach,
            term::term_write,
            term::term_resize,
            term::term_send,
            term::term_interrupt,
            term::term_kill,
            term::term_status,
            term::term_switch_ai,
            term::term_run_recommended
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o Starfork")
        .run(|_app, event| {
            // app fechando → nenhum túnel fica exposto pra trás
            if let tauri::RunEvent::Exit = event {
                term::kill_all(); // terminais das tarefas (claude/codex + o que eles subiram)
                // chats em andamento (Comando, porta-voz, planner, issues, projeto, orquestrador): rodam em grupo destacado e ficavam órfãos
                for slot in [&AGENTE_PID, &PORTAVOZ_PID, &PLANNER_PID, &ISSUE_CHAT_PID, &PROJECT_CHAT_PID, &ORQ_CHAT_PID] { let pid = slot.swap(0, std::sync::atomic::Ordering::SeqCst); if pid > 0 { signal_group(pid, procsig::KILL); } }
                navegador::kill_all(); // proxies da Prévia (spec-navegador-design)
                ambiente::kill_all(); // "Subir ambiente": supervisor + site de cada demanda (spec-canvas-workspace)
                mesa::mesa_kill_all(); // personas da mesa rodam em grupo destacado: não sobrevivem ao app
                let _ = Command::new("pkill").args(["-f", "cloudflared tunnel --no-autoupdate"]).output();
            }
        });
}

/// Menu do app (macOS): o padrão do sistema (app, editar, tela cheia, janela) + "Tela" com os atalhos do canvas.
/// ⌘W vira "Fechar aba" (o "Fechar janela" padrão fecharia o Starfork inteiro com o foco num site).
#[cfg(target_os = "macos")]
fn app_menu(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    let h = app.handle();
    let sep = || PredefinedMenuItem::separator(h);
    let app_m = Submenu::with_items(h, "Starfork", true, &[
        &PredefinedMenuItem::about(h, None, None)?, &sep()?, &PredefinedMenuItem::services(h, None)?, &sep()?,
        &PredefinedMenuItem::hide(h, None)?, &PredefinedMenuItem::hide_others(h, None)?, &PredefinedMenuItem::show_all(h, None)?, &sep()?,
        &PredefinedMenuItem::quit(h, None)?])?;
    let edit = Submenu::with_items(h, "Editar", true, &[
        &PredefinedMenuItem::undo(h, None)?, &PredefinedMenuItem::redo(h, None)?, &sep()?,
        &PredefinedMenuItem::cut(h, None)?, &PredefinedMenuItem::copy(h, None)?, &PredefinedMenuItem::paste(h, None)?, &PredefinedMenuItem::select_all(h, None)?])?;
    let tela = Submenu::with_items(h, "Tela", true, &[
        &MenuItem::with_id(h, "sf-key:\\", "Dividir a tela", true, Some("CmdOrCtrl+Backslash"))?,
        &MenuItem::with_id(h, "sf-key:1", "Painel 1", true, Some("CmdOrCtrl+1"))?,
        &MenuItem::with_id(h, "sf-key:2", "Painel 2", true, Some("CmdOrCtrl+2"))?,
        &MenuItem::with_id(h, "sf-key:3", "Painel 3", true, Some("CmdOrCtrl+3"))?, &sep()?,
        &MenuItem::with_id(h, "sf-key:w", "Fechar aba", true, Some("CmdOrCtrl+W"))?, &sep()?,
        &PredefinedMenuItem::fullscreen(h, None)?])?;
    let janela = Submenu::with_items(h, "Janela", true, &[&PredefinedMenuItem::minimize(h, None)?, &PredefinedMenuItem::maximize(h, None)?])?;
    app.set_menu(Menu::with_items(h, &[&app_m, &edit, &tela, &janela])?)?;
    app.on_menu_event(|app, ev| {
        use tauri::Emitter;
        if let Some(k) = menu_key(ev.id().as_ref()) { let _ = app.emit_to("main", "sf-key", k); }
    });
    Ok(())
}
/// id do item do menu → tecla pro front ("sf-key:1" → "1"). Puro (testado).
fn menu_key(id: &str) -> Option<&str> {
    let k = id.strip_prefix("sf-key:")?;
    matches!(k, "\\" | "1" | "2" | "3" | "w").then_some(k)
}

#[cfg(test)]
mod menu_tests {
    #[test]
    fn itens_do_menu_viram_teclas() {
        assert_eq!(super::menu_key("sf-key:1"), Some("1"));
        assert_eq!(super::menu_key("sf-key:\\"), Some("\\"));
        assert_eq!(super::menu_key("sf-key:w"), Some("w"));
        assert_eq!(super::menu_key("sf-key:q"), None);
        assert_eq!(super::menu_key("quit"), None);
    }
}

#[cfg(test)]
mod cardume_hygiene_tests {
    use super::*;
    fn sh(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git").arg("-C").arg(dir).args(args).output().expect("git");
        String::from_utf8_lossy(&o.stdout).to_string()
    }
    #[test]
    fn update_dest_rename_only_constellation_to_starfork() {
        let tmp = std::env::temp_dir().join(format!("cardume-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let new_sf = PathBuf::from("/x/Starfork.app");
        // Constellation → Starfork
        let cur = tmp.join("Constellation.app");
        assert_eq!(update_dest(&cur, &new_sf), tmp.join("Starfork.app"));
        // mesmo nome → no lugar
        let cur_sf = tmp.join("Starfork.app");
        assert_eq!(update_dest(&cur_sf, &new_sf), cur_sf);
        // nome customizado → no lugar
        let custom = tmp.join("MyApp.app");
        assert_eq!(update_dest(&custom, &new_sf), custom);
        // irmão Starfork.app já existe → no lugar
        std::fs::create_dir_all(tmp.join("Starfork.app")).unwrap();
        assert_eq!(update_dest(&cur, &new_sf), cur);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fala_casa_a_voz_do_say() {
        let lista = "Eddy (Português (Brasil)) pt_BR    # Olá, meu nome é Eddy.\nJoana               pt_PT    # Olá! Chamo-me Joana.\nLuciana             pt_BR    # Olá, meu nome é Luciana.\nLuciana (Aprimorada) pt_BR    # Olá, meu nome é Luciana.\nSamantha            en_US    # Hello!\n";
        assert_eq!(fala_voz_do_say(lista, "Luciana").as_deref(), Some("Luciana"));
        assert_eq!(fala_voz_do_say(lista, "Luciana (Enhanced)").as_deref(), Some("Luciana (Aprimorada)"));
        assert_eq!(fala_voz_do_say(lista, "Eddy (Portuguese (Brazil))").as_deref(), Some("Eddy (Português (Brasil))"));
        assert_eq!(fala_voz_do_say(lista, "Felipe"), None);
        assert_eq!(fala_voz_do_say(lista, "").as_deref(), Some("Luciana (Aprimorada)"));
        assert_eq!(fala_voz_do_say("Eddy (Português (Brasil)) pt_BR    # Olá\nLuciana             pt_BR    # Olá\n", "").as_deref(), Some("Luciana"));
        assert_eq!(fala_voz_do_say("Samantha            en_US    # Hello!\n", ""), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn fala_grava_wav_de_verdade() {
        let lista = Command::new("/usr/bin/say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let Some(voz) = lista.lines().find(|l| l.contains("pt_BR")).and_then(|l| fala_voz_do_say(&lista, l.split("pt_BR").next().unwrap_or("").trim())) else { return };
        let b64 = comando_fala("--version não é opção: é só texto.".into(), voz, 190).unwrap();
        assert!(b64.starts_with("UklGR"), "é um WAV (RIFF): {}", &b64[..12.min(b64.len())]);
        assert!(b64.len() > 20_000, "tem áudio de verdade: {}", b64.len());
        assert_eq!(comando_fala("   ".into(), "Luciana".into(), 190).unwrap_err(), "sem texto pra falar");
        assert_eq!(comando_fala("oi".into(), "VozQueNaoExiste".into(), 190).unwrap_err(), "FALA_SEM_VOZ");
    }

    #[test]
    fn segredo_novo_sai_do_commit() {
        for f in [".env", ".env.homol", "lia-back/.env", "a/id_rsa", "loja.P12"] { assert!(is_secret_file(f), "{f}"); }
        for f in [".env.example", "api/.env.sample", ".envrc", "id_rsa.pub", "src/env.ts"] { assert!(!is_secret_file(f), "{f}"); }
        let d = std::env::temp_dir().join(format!("sf-segredo-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(d.join("ncm-pro")).unwrap();
        let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&d).args(a).output().unwrap().status.success(), "{a:?}");
        g(&["init", "-q"]);
        std::fs::write(d.join("a.txt"), "x").unwrap();
        std::fs::write(d.join(".env.homol"), "SENHA=ficticia").unwrap();
        std::fs::write(d.join("ncm-pro/.env"), "TOKEN=ficticio").unwrap();
        g(&["add", "-A"]);
        let mut held = unstage_secret_files(&d).unwrap();
        held.sort();
        assert_eq!(held, vec![".env.homol".to_string(), "ncm-pro/.env".to_string()]);
        let out = Command::new("git").arg("-C").arg(&d).args(["diff", "--cached", "--name-only"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "a.txt");
        assert!(d.join(".env.homol").exists(), "continua no disco");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remove_worktree_dir_only_inside_cardume() {
        let tmp = std::env::temp_dir().join(format!("cardume-hyg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        sh(&tmp, &["init", "-q", "-b", "main"]);
        sh(&tmp, &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "--allow-empty", "-m", "base"]);
        let wt = tmp.join(".cardume").join("worktrees").join("t1");
        sh(&tmp, &["worktree", "add", "-q", "-b", "t1", wt.to_str().unwrap()]);
        std::fs::write(wt.join("sujeira.txt"), "x").unwrap(); // worktree suja: --force cobre
        std::fs::create_dir_all(wt.join(".cardume").join("tmp")).unwrap();
        assert!(wt.exists());
        assert!(dir_size(&wt) > 0);
        // guardas: nunca o repo, nunca fora de .cardume/{worktrees,reviews}
        assert!(!remove_worktree_dir(&tmp, &tmp));
        assert!(!remove_worktree_dir(&tmp, &tmp.join("src")));
        assert!(!remove_worktree_dir(&tmp, &tmp.join(".cardume").join("artifacts")));
        assert!(tmp.exists());
        // remoção real: some do disco e do registro do git
        assert!(remove_worktree_dir(&tmp, &wt));
        assert!(!wt.exists());
        assert_eq!(sh(&tmp, &["worktree", "list"]).lines().count(), 1);
        // órfã (pasta sem registro no git) também sai
        let orphan = tmp.join(".cardume").join("worktrees").join("orfa");
        std::fs::create_dir_all(orphan.join("node_modules")).unwrap();
        std::fs::write(orphan.join("node_modules").join("a.js"), "1").unwrap();
        assert!(remove_worktree_dir(&tmp, &orphan));
        assert!(!orphan.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod pr_status_tests {
    use super::*;
    #[test]
    fn gh_sem_acesso_ao_repo_devolve_o_nome() {
        let e = "GraphQL: Could not resolve to a Repository with the name 'market4u-ti/loja'. (repository)";
        assert_eq!(gh_no_repo_access(e).as_deref(), Some("market4u-ti/loja"));
        assert_eq!(gh_no_repo_access("no pull requests found"), None);
    }
    #[test]
    fn review_threads_flatten_and_mark_answered_resolved() {
        let v = serde_json::json!({"data":{"viewer":{"login":"eu"},"repository":{"pullRequest":{"reviewThreads":{"nodes":[
            {"id":"PRRT_1","isResolved":false,"isOutdated":false,"comments":{"nodes":[
                {"databaseId":10,"author":{"login":"coderabbitai[bot]"},"body":"troque X","path":"a.rs","line":3,"originalLine":3,"createdAt":"t","url":"u10"},
                {"databaseId":11,"author":{"login":"EU"},"body":"feito","path":"a.rs","line":null,"originalLine":3,"createdAt":"t","url":"u11"}]}},
            {"id":"PRRT_2","isResolved":true,"isOutdated":true,"comments":{"nodes":[
                {"databaseId":20,"author":{"login":"ana"},"body":"e isso?","path":"b.rs","line":null,"originalLine":7,"createdAt":"t","url":"u20"}]}},
            {"id":"PRRT_3","isResolved":false,"isOutdated":false,"comments":{"nodes":[
                {"databaseId":30,"author":{"login":"ana"},"body":"ok?","path":"c.rs","line":1,"originalLine":1,"createdAt":"t","url":"u30"},
                {"databaseId":31,"author":{"login":"bot"},"body":"✔ ajustado","path":"c.rs","line":1,"originalLine":1,"createdAt":"t","url":"u31"}]}},
            {"id":"PRRT_4","isResolved":false,"isOutdated":false,"comments":{"nodes":[
                {"databaseId":40,"author":{"login":"ana"},"body":"pendente","path":"d.rs","line":2,"originalLine":2,"createdAt":"t","url":"u40"}]}}
        ]}}}}});
        let cs = pr_parse_review_threads(&v, "eu");
        assert_eq!(cs.len(), 6);
        let root = |id: i64| cs.iter().find(|c| c.id == Some(id)).unwrap();
        assert!(root(10).answered && root(10).is_bot && root(10).in_reply_to.is_none());
        assert_eq!(root(11).in_reply_to, Some(10));
        assert_eq!(root(11).line, Some(3)); // line nulo cai no originalLine
        assert!(root(20).resolved && root(20).outdated && !root(20).answered);
        assert!(root(30).answered); // última começa com ✔
        assert!(!root(40).answered && !root(40).resolved);
        assert_eq!(root(40).thread_id.as_deref(), Some("PRRT_4"));
        assert_eq!(root(40).url, "u40");
    }
    #[test]
    fn own_lone_comment_is_not_answered() {
        // agente commitando com a SUA conta e você revisando o PR dele: seu comentário sozinho é pendência
        let v = serde_json::json!({"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[
            {"id":"T1","isResolved":false,"isOutdated":false,"comments":{"nodes":[
                {"databaseId":50,"author":{"login":"eu"},"body":"renomeie isto","path":"x.rs","line":1,"createdAt":"t","url":"u50"}]}},
            {"id":"T2","isResolved":false,"isOutdated":false,"comments":{"nodes":[
                {"databaseId":60,"author":{"login":"eu"},"body":"e aqui?","path":"y.rs","line":2,"createdAt":"t","url":"u60"},
                {"databaseId":61,"author":{"login":"eu"},"body":"ajustei","path":"y.rs","line":2,"createdAt":"t","url":"u61"}]}}
        ]}}}}});
        let cs = pr_parse_review_threads(&v, "eu");
        let root = |id: i64| cs.iter().find(|c| c.id == Some(id)).unwrap();
        assert!(!root(50).answered, "comentário solitário do próprio usuário não pode nascer respondido");
        assert!(root(60).answered, "resposta da sua conta na thread fecha");
        assert!(pr_thread_answered(1, "ana", "✔ feito", "eu"));
        assert!(!pr_thread_answered(1, "eu", "pendente", "eu"));
    }
    fn conv(id: i64, author: &str, body: &str, at: &str) -> PrComment {
        PrComment { id: Some(id), author: author.into(), body: body.into(), created_at: at.into(), is_bot: pr_is_bot(author),
            url: format!("https://github.com/o/r/pull/1#issuecomment-{id}"), ..Default::default() }
    }
    #[test]
    fn conversation_answered_only_by_later_check_comment() {
        let mut cs = vec![
            conv(1, "eu", "faltou o teste", "2026-01-01T10:00:00Z"),
            conv(2, "ana", "e a doc?", "2026-01-01T10:05:00Z"),
            conv(3, "eu", "✔ https://github.com/o/r/pull/1#issuecomment-1 adicionei o teste", "2026-01-01T11:00:00Z"),
            conv(4, "ana", "mais uma coisa", "2026-01-01T12:00:00Z"),
            conv(5, "bia", "✔ @ana doc feita", "2026-01-01T09:00:00Z"), // ANTES do comentário da ana: não fecha
        ];
        pr_mark_conv_answered(&mut cs, "eu");
        assert!(cs[0].answered, "✔ posterior que cita o link fecha");
        assert!(!cs[1].answered, "✔ que cita OUTRO comentário não fecha este (o da ana segue aberto)");
        assert!(cs[2].answered, "o próprio ✔ não é pendência");
        assert!(!cs[3].answered, "sem ✔ depois → aberto");
        let mut solo = vec![conv(7, "eu", "meu comentário", "2026-01-01T10:00:00Z")];
        pr_mark_conv_answered(&mut solo, "eu");
        assert!(!solo[0].answered, "autoria sozinha não marca respondido");
        // ✔ de terceiro só fecha se citar o comentário
        let mut cit = vec![conv(8, "ana", "x", "2026-01-01T10:00:00Z"), conv(9, "bia", "✔ @ana resolvido", "2026-01-01T11:00:00Z"),
            conv(10, "caio", "y", "2026-01-01T10:30:00Z")];
        pr_mark_conv_answered(&mut cit, "eu");
        assert!(cit[0].answered && !cit[2].answered);
    }
    #[test]
    fn reviews_superseded_and_open_asks() {
        let r = serde_json::json!([
            {"id":"R1","author":{"login":"ana"},"body":"mude X","state":"CHANGES_REQUESTED","submittedAt":"2026-01-01T10:00:00Z"},
            {"id":"R2","author":{"login":"ana"},"body":"","state":"APPROVED","submittedAt":"2026-01-02T10:00:00Z"},
            {"id":"R3","author":{"login":"bia"},"body":"mude Y","state":"CHANGES_REQUESTED","submittedAt":"2026-01-01T10:00:00Z"},
            {"id":"R4","author":{"login":"bia"},"body":"obs","state":"COMMENTED","submittedAt":"2026-01-03T10:00:00Z"},
            {"id":"R5","author":{"login":"caio"},"body":"ok","state":"APPROVED","submittedAt":"2026-01-01T10:00:00Z"}
        ]);
        let rs = pr_parse_reviews(&r, "u");
        assert_eq!(rs.len(), 4); // R2 sem texto fica de fora
        let get = |id: &str| rs.iter().find(|x| x.id == id).unwrap();
        assert!(get("R1").superseded, "aprovou depois → pedido antigo não vale");
        assert!(!get("R3").superseded, "COMMENTED depois não derruba o pedido de mudanças");
        let mk = |decision: &str| PrInfo {
            exists: true, number: 1, url: "u".into(), state: "OPEN".into(), decision: decision.into(), mergeable: String::new(), body: String::new(),
            comments: vec![], reviews: rs.clone(), is_draft: false, merge_state_status: String::new(), base_ref_name: String::new(),
            checks_total: 0, checks_fail: 0, checks_pending: 0, failing_checks: vec![], gh_user: String::new(), created_at: String::new(),
            additions: 0, deletions: 0, changed_files: 0, head_sha: String::new(), failing_runs: vec![],
        };
        let none = std::collections::HashSet::new();
        let info = mk("CHANGES_REQUESTED");
        let asks: Vec<&str> = pr_open_review_asks(&info, &none).iter().map(|r| r.id.as_str()).collect();
        assert_eq!(asks, vec!["R3"]);
        let ign: std::collections::HashSet<String> = ["R3".to_string()].into_iter().collect();
        assert!(pr_open_review_asks(&info, &ign).is_empty(), "ignorado na UI não vai pro agente");
        assert!(pr_open_review_asks(&mk("APPROVED"), &none).is_empty(), "PR aprovado → nada a reenviar");
        let c = PrComment { id: None, author: "ana".into(), body: "abc".into(), ..Default::default() };
        assert_eq!(pr_cmt_key(&c), "ana:abc");
    }
    #[test]
    fn checks_summary_counts_fail_and_pending() {
        let r = serde_json::json!([
            {"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS"},
            {"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE"},
            {"__typename":"CheckRun","name":"e2e","status":"IN_PROGRESS","conclusion":""},
            {"__typename":"StatusContext","context":"ci/lint","state":"PENDING"},
            {"__typename":"StatusContext","context":"vercel","state":"ERROR"}
        ]);
        assert_eq!(pr_checks_summary(&r), (5, 2, 2));
        assert_eq!(pr_failing_checks(&r), vec!["test".to_string(), "vercel".to_string()]);
        assert!(pr_failing_checks(&serde_json::Value::Null).is_empty());
        assert_eq!(pr_checks_summary(&serde_json::Value::Null), (0, 0, 0));
    }
    #[test]
    fn ci_runs_que_falharam_e_cauda_do_log() {
        let r = serde_json::json!([
            {"__typename":"CheckRun","name":"build","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/o/r/actions/runs/11/job/1"},
            {"__typename":"CheckRun","name":"test","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/o/r/actions/runs/222/job/9"},
            {"__typename":"CheckRun","name":"lint","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/o/r/actions/runs/222/job/10"},
            {"__typename":"StatusContext","context":"vercel","state":"ERROR","targetUrl":"https://vercel.com/x"}
        ]);
        assert_eq!(pr_failing_runs(&r), vec!["222".to_string()], "só as que falharam, sem repetir; fora do Actions não tem log");
        assert!(pr_failing_runs(&serde_json::Value::Null).is_empty());
        let log: String = (1..=100).map(|i| format!("linha {i}\n")).collect();
        let t = tail_lines(&log, 60);
        assert_eq!(t.lines().count(), 60);
        assert!(t.starts_with("linha 41") && t.ends_with("linha 100"));
        assert_eq!(tail_lines("a\nb", 60), "a\nb");
    }
    #[test]
    fn entregar_sem_esperar_motivo_e_pid_do_segundo_plano() {
        assert!(tests_skip_reason("  ").is_err());
        assert!(tests_skip_reason("ok").is_err());
        assert_eq!(tests_skip_reason("  hotfix urgente ").unwrap(), "hotfix urgente");
        let d = std::env::temp_dir().join(format!("sf-vlock-{}", std::process::id()));
        std::fs::create_dir_all(d.join(".cardume")).unwrap();
        // o dono CONFERE (pid + horário de início): este processo, com o início certo
        let me = std::process::id() as i32;
        let started = Command::new("ps").args(["-o", "etime=", "-p", &me.to_string()]).output().ok().and_then(|o| parse_etime(&String::from_utf8_lossy(&o.stdout))).map(|s| now_ms() - s * 1000).unwrap_or(0);
        std::fs::write(d.join(".cardume").join("verify.lock"), format!(r#"{{"pid":{me},"start":{started},"bg":true,"sha":"a"}}"#)).unwrap();
        if !cfg!(windows) { assert_eq!(verify_bg_pid(&d), Some(me)); }
        std::fs::write(d.join(".cardume").join("verify.lock"), format!(r#"{{"pid":{me},"start":{},"bg":true}}"#, started - 3_600_000)).unwrap();
        assert_eq!(verify_bg_pid(&d), None, "pid reaproveitado (início não bate): nunca sinaliza");
        std::fs::write(d.join(".cardume").join("verify.lock"), r#"{"pid":4242,"bg":true}"#).unwrap();
        assert_eq!(verify_bg_pid(&d), None, "sem horário de início: trava morta");
        std::fs::write(d.join(".cardume").join("verify.lock"), format!(r#"{{"pid":{me},"start":{started},"bg":false}}"#)).unwrap();
        assert_eq!(verify_bg_pid(&d), None, "a verificação da entrega (síncrona) não é cancelada");
        assert_eq!(parse_etime("01:02"), Some(62));
        assert_eq!(parse_etime("1-02:03:04"), Some(86400 + 7384));
        assert_eq!(parse_etime("lixo"), None);
        // gravação em transação: funde no spec do banco (o que o motor gravou continua lá)
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE task (id TEXT, spec_json TEXT); CREATE TABLE event (task_id TEXT, agent TEXT, ts INTEGER, type TEXT, text TEXT, ok INTEGER); INSERT INTO task VALUES ('t', '{\"guard\":{\"x\":1},\"verification\":{\"running\":{\"since\":1}}}');").unwrap();
        tests_skip_write(&conn, "t", "hotfix urgente", "h1").unwrap();
        let sp: serde_json::Value = serde_json::from_str(&conn.query_row("SELECT spec_json FROM task", [], |r| r.get::<_, String>(0)).unwrap()).unwrap();
        assert_eq!(sp["testsSkip"]["sha"], "h1");
        assert_eq!(sp["guard"]["x"], 1);
        assert!(sp["verification"]["running"].is_null());
        assert_eq!(conn.query_row("SELECT text FROM event", [], |r| r.get::<_, String>(0)).unwrap(), "entregue sem esperar os testes: hotfix urgente");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn ft5_le_o_selo_do_motor_pros_testes() {
        let now = 1_000_000_i64;
        let def = |id: &str, cmd: &str| CheckDef { id: id.into(), label: "x".into(), cmd: cmd.into(), on: true, source: "custom".into(), ..Default::default() };
        let npm = def("npm:test", "npm run test --silent");
        let sealed = serde_json::json!({ "verification": { "sha": "abc1234", "tests": { "ran": true, "ok": true, "passed": 12, "failed": 0, "scope": "afetados", "ci": true, "durationMs": 8000, "runner": "vitest related", "kind": "npm" } } });
        match seal_decision(&npm, &sealed, "abc1234", false, now) {
            SealUse::Use(ok, log, ms) => { assert!(ok); assert_eq!(ms, 8000); assert!(log.contains("testes afetados 12/12 passaram"), "{log}"); assert!(log.contains("suíte completa roda no CI")); }
            o => panic!("esperava usar o selo: {o:?}"),
        }
        assert_eq!(seal_decision(&npm, &sealed, "outro99", false, now), SealUse::Run, "HEAD diferente: roda");
        assert_eq!(seal_decision(&npm, &sealed, "abc1234", true, now), SealUse::Run, "mudança solta: roda");
        // B1: só os afetados (ou testFast) SEM CI não substitui a suíte completa
        let sem_ci = serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": true, "scope": "afetados", "kind": "npm" } } });
        assert_eq!(seal_decision(&npm, &sem_ci, "h", false, now), SealUse::Run, "afetados sem CI: o FT-5 roda a suíte");
        // B2: o selo é de UM runner — só vale na checagem dele
        let cargo = serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": true, "scope": "inteira", "kind": "cargo" } } });
        assert!(matches!(seal_decision(&def("cargo:test", "cargo test"), &cargo, "h", false, now), SealUse::Use(true, _, _)));
        for other in ["npm:test", "py:pytest", "go:test"] { assert_eq!(seal_decision(&def(other, "x"), &cargo, "h", false, now), SealUse::Run, "{other} não é do selo cargo"); }
        assert_eq!(seal_decision(&npm, &serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": true } } }), "h", false, now), SealUse::Run, "selo sem runner: roda");
        // I6: comando próprio só se IDÊNTICO à linha que o motor rodou
        let go = serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": true, "scope": "inteira", "kind": "go", "cmdLine": "go test -v ./..." } } });
        assert!(matches!(seal_decision(&def("custom:0", "go test -v ./..."), &go, "h", false, now), SealUse::Use(true, _, _)));
        assert_eq!(seal_decision(&def("custom:1", "go test -race ./..."), &go, "h", false, now), SealUse::Run, "comando mais rigoroso roda sempre");
        let failing = serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": false, "passed": 8, "failed": 2, "kind": "npm" } } });
        assert!(matches!(seal_decision(&npm, &failing, "h", false, now), SealUse::Use(false, _, _)), "selo vermelho reprova sem rodar");
        let base = serde_json::json!({ "verification": { "sha": "h", "tests": { "ran": true, "ok": false, "baseWarn": "a main já tinha 2 testes falhando", "kind": "npm" } } });
        assert!(matches!(seal_decision(&npm, &base, "h", false, now), SealUse::Use(true, _, _)), "falha que já vinha da main não reprova");
        let running = serde_json::json!({ "verification": { "running": { "since": now - 5000, "sha": "h" } } });
        assert_eq!(seal_decision(&npm, &running, "h", false, now), SealUse::Wait);
        assert_eq!(seal_decision(&npm, &running, "h", false, now + 31 * 60_000), SealUse::Run, "trava velha não segura");
        let skip = serde_json::json!({ "testsSkip": { "reason": "hotfix", "sha": "h" }, "verification": { "running": { "since": now, "sha": "h" } } });
        match seal_decision(&npm, &skip, "h", false, now) { SealUse::Use(true, log, _) => assert!(log.contains("entregue sem esperar os testes: hotfix")), o => panic!("{o:?}") }
        assert_eq!(seal_decision(&npm, &skip, "h2", false, now), SealUse::Run, "o 'sem esperar' vale só pro HEAD dele");
        assert_eq!(seal_decision(&npm, &skip, "h", true, now), SealUse::Run, "o 'sem esperar' não vale com mudança solta");
        assert!(is_test_check(&def("npm:test", "npm run test --silent")));
        assert!(is_test_check(&def("custom:0", "pytest -q")));
        assert!(!is_test_check(&def("npm:lint", "npm run lint --silent")));
        assert!(!is_test_check(&def("npm:typecheck", "npm run typecheck --silent")));
        assert!(!is_test_check(&def("custom:1", "npx playwright test")), "comando que não é o runner do motor roda como sempre");
    }
    #[test]
    fn ft5_com_selo_valido_nao_chama_o_comando_de_teste_e_com_head_diferente_chama() {
        use rusqlite::Connection;
        let d = std::env::temp_dir().join(format!("sf-ft5-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        let db = d.join("state.sqlite");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, spec_json TEXT);").unwrap();
        let spec = serde_json::json!({ "verification": { "sha": "head1", "tests": { "ran": true, "ok": true, "passed": 3, "failed": 0, "scope": "inteira", "kind": "npm" } } });
        conn.execute("INSERT INTO task VALUES ('t', ?1)", params![spec.to_string()]).unwrap();
        drop(conn);
        let marker = d.join("rodou-teste");
        let lint_marker = d.join("rodou-lint");
        let sh = |f: &std::path::Path| if cfg!(windows) { format!("type nul > \"{}\"", f.display()) } else { format!("touch '{}'", f.display()) };
        let defs = vec![
            CheckDef { id: "npm:test".into(), label: "Testes".into(), cmd: sh(&marker), on: true, source: "package.json".into(), ..Default::default() },
            CheckDef { id: "npm:lint".into(), label: "Linter".into(), cmd: sh(&lint_marker), on: true, source: "package.json".into(), ..Default::default() },
        ];
        let fp = |h: &str| TaskFingerprint { fingerprint: h.into(), head: h.into(), dirty: false };
        let r = run_checks_sealed(Some(db.clone()), "t", &d, &defs, 30, &fp("head1"), |_, _| {}, |_, _| {});
        assert!(!marker.exists(), "selo válido pro HEAD: o comando de teste NÃO rodou");
        assert!(lint_marker.exists(), "lint roda como sempre");
        assert!(r[0].ok && r[0].log.contains("selo do motor"), "{}", r[0].log);
        let _ = std::fs::remove_file(&lint_marker);
        let r2 = run_checks_sealed(Some(db.clone()), "t", &d, &defs, 30, &fp("head2"), |_, _| {}, |_, _| {});
        assert!(marker.exists(), "HEAD diferente: o comando de teste rodou");
        assert!(r2[0].ok && !r2[0].log.contains("selo do motor"));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn snapshot_leva_o_selo_de_verificacao() {
        let b = task_front_spec(&serde_json::json!({"verification":{"divergente":true,"tests":{"passed":84,"failed":2}},"ciGate":{"rounds":1}})).expect("tem selo");
        assert_eq!(b["verification"]["divergente"], true);
        assert_eq!(b["ciGate"]["rounds"], 1);
    }
    #[test]
    fn no_pr_vs_network_error() {
        assert!(gh_says_no_pr("no pull requests found for branch \"x\""));
        assert!(gh_says_no_pr("none of the git remotes configured for this repository point to a known GitHub host"));
        assert!(!gh_says_no_pr("error connecting to api.github.com"));
        assert!(!gh_says_no_pr("HTTP 502: Bad Gateway"));
    }
}

#[cfg(test)]
mod motor_r7_tests {
    use super::{home_from, pr_close_already, pr_merge_landed};

    #[test]
    fn pasta_do_usuario_no_windows_usa_userprofile() {
        // macOS/Linux: HOME; sem HOME, USERPROFILE
        assert_eq!(home_from(Some("/Users/ana".into()), Some("C:\\Users\\x".into()), false).as_deref(), Some("/Users/ana"));
        assert_eq!(home_from(None, Some("C:\\Users\\ana".into()), false).as_deref(), Some("C:\\Users\\ana"));
        // Windows: USERPROFILE primeiro (igual ao os.homedir() do Node — um HOME do Git Bash não desvia o cofre)
        assert_eq!(home_from(Some("/c/Users/ana".into()), Some("C:\\Users\\ana".into()), true).as_deref(), Some("C:\\Users\\ana"));
        assert_eq!(home_from(Some("/c/Users/ana".into()), None, true).as_deref(), Some("/c/Users/ana"));
        // vazio não conta; sem nenhum → None (quem chama registra o aviso)
        assert_eq!(home_from(Some("".into()), Some("C:\\Users\\ana".into()), false).as_deref(), Some("C:\\Users\\ana"));
        assert_eq!(home_from(None, None, false), None);
    }

    #[test]
    fn merge_do_pr_vale_quando_o_github_ja_mergeou() {
        assert!(pr_merge_landed(true, None));
        // gh falhou só ao apagar a branch local (presa na worktree) — o PR está MERGED
        assert!(pr_merge_landed(false, Some("MERGED\n")));
        assert!(!pr_merge_landed(false, Some("OPEN")));
        assert!(!pr_merge_landed(false, None));
    }

    #[test]
    fn encerrar_pr_ja_fechado_nao_e_erro() {
        assert!(pr_close_already("! Pull request douglas/loja-web#12 (Cupom) is already closed"));
        assert!(pr_close_already("Pull request #12 can't be closed because it was already merged"));
        assert!(!pr_close_already("HTTP 403: Resource not accessible by integration"));
    }
}

#[cfg(test)]
mod env_mobile_tests {
    use super::*;
    #[test]
    fn itens_mobile_do_doctor() {
        // MESMO arquivo que o teste TS gera do `cardume mobile doctor --json` (src/mobile.test.ts)
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/mobile-doctor.json");
        let out = format!("aviso qualquer\n{}\n", std::fs::read_to_string(&p).unwrap().replace('\n', ""));
        let v = env_mobile_parse(&out, true);
        assert_eq!(v.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Simulador iOS (Xcode)", "Emulador Android (SDK + AVD)", "Maestro (fluxos de toque)", "AXe (tocar no Simulador iOS pelo app)"]);
        assert!(!v[3].ok && v[3].fix.contains("brew install cameroncooke/axe/axe"), "sem AXe: o painel só mostra — correção humana");
        assert!(v.iter().all(|c| c.kind == "opt"), "opcionais: não acendem pendência");
        assert!(v[0].ok && !v[1].ok && v[1].fix.contains("Android Studio") && v[1].fix.contains("cmdline-tools/latest/bin/avdmanager"));
        assert_eq!(env_mobile_parse(&out, false).len(), 2, "fora do macOS o iOS e o AXe somem");
        assert!(env_mobile_parse("lixo", true).is_empty());
        // sem resposta: um item "não respondeu" em vez de sumir
        let s = env_mobile_or_silent(Err("tempo esgotado (45s)".into()));
        assert_eq!(s.len(), 1);
        assert!(!s[0].ok && s[0].detail.contains("não respondeu") && s[0].kind == "opt");
        assert_eq!(env_mobile_or_silent(Ok(vec![])).len(), 1);
    }
    #[test]
    fn artifact_kind_video() {
        assert_eq!(artifact_kind("mobile-ios-1.mp4"), "video");
        assert_eq!(artifact_kind("demo.MOV"), "video");
        assert_eq!(artifact_kind("x.webm"), "video");
        assert_eq!(artifact_kind("mobile-ios-1.png"), "image");
        assert_eq!(artifact_kind("x.zip"), "file");
    }
}
#[cfg(test)]
mod env_ai_tests {
    use super::*;
    fn av(c: bool, x: bool, g: bool) -> ai_once::Avail { ai_once::Avail { claude: c, codex: x, gateway: g, deepseek: false } }
    #[test]
    fn ai_once_env_so_codex_ok_e_sem_nenhum_falha() {
        let so_codex = env_ai_item("codex", &av(false, true, false), true);
        assert!(so_codex.ok && so_codex.kind == "req" && so_codex.detail.contains("Codex"), "{}", so_codex.detail);
        let fallback = env_ai_item("codex", &av(true, false, false), false);
        assert!(fallback.ok && fallback.detail.contains("Claude Code") && fallback.detail.contains("não está disponível"));
        let nada = env_ai_item("claude", &av(false, false, false), false);
        assert!(!nada.ok && nada.kind == "req");
        assert_eq!(nada.fix.lines().count(), 5);
        assert!(nada.fix.contains("claude-code") && nada.fix.contains("@openai/codex") && nada.fix.contains("IA da sua empresa") && nada.fix.contains("@deepseek-ai/dsh"));
        // só o DeepSeek: é uma opção do "Motor de IA" (beta)
        let so_ds = env_ai_item("deepseek", &ai_once::Avail { claude: false, codex: false, gateway: false, deepseek: true }, false);
        assert!(so_ds.ok && so_ds.detail.contains("DeepSeek (beta)") && so_ds.detail.contains("sua IA padrão"), "{}", so_ds.detail);
        // Codex em uso sem login: não está pronto, correção = codex login
        let sem_login = env_ai_item("codex", &av(false, true, false), false);
        assert!(!sem_login.ok && sem_login.fix == "codex login");
    }
    #[test]
    fn env_dsh_item_node_antigo_e_sem_chave() {
        let n = || "DeepSeek Harness (opcional · beta)".to_string();
        let ok = env_dsh_status_item(n(), "0.2.0 · /x/dsh", "0.2.0", Ok(()));
        assert!(ok.ok && ok.kind == "opt" && ok.detail.contains("beta"));
        let antiga = env_dsh_status_item(n(), "0.1.9 · /x/dsh", "0.1.9", Ok(()));
        assert!(!antiga.ok && antiga.detail.contains("aviso") && antiga.detail.contains("0.2.0-rc.2") && antiga.fix.contains("@latest"));
        assert!(env_dsh_status_item(n(), "versão ? · /x/dsh", "", Ok(())).ok, "versão ilegível não vira aviso");
        let velho = env_dsh_status_item(n(), "0.2.0 · /x/dsh", "0.2.0", Err("O DeepSeek Harness precisa do Node 22.19+ ou 24+ (o escolhido pelo app é 22.12.0)".into()));
        assert!(!velho.ok && velho.detail.contains("indisponível") && velho.detail.contains("22.19") && velho.fix == node_fix_hint());
        let sem_chave = env_dsh_status_item(n(), "0.2.0 · /x/dsh", "0.2.0", Err(ai_once::DSH_KEY_MSG.into()));
        assert!(!sem_chave.ok && sem_chave.fix.contains("Ajustes › Motores e chaves"));
    }
    /// dsh_status() DE VERDADE (HOME temporário sem chave, dsh falso) alimentando o item do Ambiente.
    #[cfg(unix)]
    #[test]
    fn env_dsh_status_real_sem_chave() {
        let _lock = ai_once::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("starfork-envdsh-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".constellation")).unwrap();
        std::fs::write(dir.join(".constellation/llm.env"), "OPENAI_API_KEY=x\n").unwrap();
        let fake = dir.join("dsh");
        std::fs::write(&fake, "#!/bin/sh\necho 0.2.0-rc.2\n").unwrap();
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let saved: Vec<(&str, Option<std::ffi::OsString>)> = ["HOME", "CARDUME_DSH", "DEEPSEEK_API_KEY"].iter().map(|k| (*k, std::env::var_os(k))).collect();
        std::env::set_var("HOME", &dir);
        std::env::set_var("CARDUME_DSH", &fake);
        std::env::remove_var("DEEPSEEK_API_KEY");
        let st = ai_once::dsh_status();
        for (k, v) in saved { match v { Some(v) => std::env::set_var(k, v), None => std::env::remove_var(k) } }
        let err = st.clone().unwrap_err();
        let item = env_dsh_status_item("DeepSeek Harness (opcional · beta)".into(), "0.2.0-rc.2 · dsh", "0.2.0-rc.2", st);
        assert!(!item.ok);
        if err.contains("Node") { assert_eq!(item.fix, node_fix_hint(), "node do teste < 22.19: {err}"); }
        else { assert_eq!(err, ai_once::DSH_KEY_MSG); assert!(item.fix.contains("Ajustes › Motores e chaves"), "{}", item.fix); }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
