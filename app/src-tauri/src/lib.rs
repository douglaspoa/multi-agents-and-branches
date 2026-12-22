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
mod artefatos_claude;
mod modelos;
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
mod comando;
use comando::*;
mod tarefas;
use tarefas::*;
mod painel;
use painel::*;
mod snapshot;
use snapshot::*;
mod skills;
use skills::*;
mod repo_remoto;
use repo_remoto::*;
mod chat_projeto;
use chat_projeto::*;
mod catalogo;
use catalogo::*;
mod atualizacao;
use atualizacao::*;
mod ambiente_ia;
use ambiente_ia::*;
mod ajustes;
use ajustes::*;
mod projetos;
use projetos::*;
mod entrega;
use entrega::*;
mod revisao_arquivos;
use revisao_arquivos::*;
mod apns;
use apns::*;
mod tracker;
use tracker::*;
mod higiene;
use higiene::*;
mod anexos;
use anexos::*;
mod sistema;
use sistema::*;
mod verificacao;
use verificacao::*;
mod pull_requests;
use pull_requests::*;
mod artefatos;
use artefatos::*;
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

/// Artefatos do Claude citados nas falas das tarefas deste projeto (links `claude.ai/artifact/…`), do mais novo pro
/// mais antigo, um por endereço. Só leitura; o LIKE corta o grosso e `artefatos_claude::extrair` confere cada link.
#[tauri::command(async)]
fn artefatos_claude_listar(state: State<AppState>) -> Result<Vec<serde_json::Value>, String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    let rows = conn
        .prepare("SELECT task_id,agent,ts,text FROM event WHERE text LIKE '%claude.ai/%artifact%' ORDER BY id DESC LIMIT 3000")
        .map_err(|e| e.to_string())?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))
        .and_then(|it| it.collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    let mut out: Vec<serde_json::Value> = Vec::new();
    let mut pos: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (task_id, agent, ts, text) in rows {
        for a in artefatos_claude::extrair(&text) {
            match pos.get(&a.url) {
                // já visto numa fala mais nova: só aproveita o nome, se a mais nova não trouxe
                Some(&i) => { if !a.titulo.is_empty() && out[i]["title"].as_str().map_or(true, |t| t.is_empty()) { out[i]["title"] = serde_json::json!(a.titulo); } }
                None => { pos.insert(a.url.clone(), out.len()); out.push(serde_json::json!({ "url": a.url, "id": a.id, "title": a.titulo, "taskId": task_id, "agent": agent, "ts": ts })); }
            }
        }
        if out.len() >= 300 { break; }
    }
    // No terminal a fala do agente não passa pelo banco: o link está no histórico do Claude Code e nos arquivos da tarefa
    let tarefas = conn
        .prepare("SELECT id,worktree FROM task ORDER BY created_at DESC LIMIT 200")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).and_then(|it| it.collect::<Result<Vec<_>, _>>()))
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) {
        for (task_id, worktree) in tarefas {
            if worktree.trim().is_empty() { continue; }
            for f in artefatos_claude::da_tarefa(Path::new(&worktree), &home) {
                match pos.get(&f.achado.url) {
                    Some(&i) => {
                        if !f.achado.titulo.is_empty() { out[i]["title"] = serde_json::json!(f.achado.titulo); }
                        if f.resumo { out[i]["resumo"] = serde_json::json!(true); }
                        if out[i]["taskId"].as_str().map_or(true, |t| t.is_empty()) { out[i]["taskId"] = serde_json::json!(task_id); }
                    }
                    None => { pos.insert(f.achado.url.clone(), out.len()); out.push(serde_json::json!({ "url": f.achado.url, "id": f.achado.id, "title": f.achado.titulo, "taskId": task_id, "agent": "", "ts": f.ts_ms, "resumo": f.resumo })); }
                }
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a["ts"].as_i64().unwrap_or(0)));
    out.truncate(300);
    Ok(out)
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
            // escolha da PESSOA: sai a marca do automático (src/model-choice.ts) — vazio devolve a etapa pro automático
            o.remove("modelBy"); o.remove("modelWhy");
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
    if wt.is_empty() || base.is_empty() || !wt_viva(Path::new(&wt)) { return Ok("sem worktree".into()); }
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

/// Um quadro do vídeo da prova (JPEG em base64): o pedaço da janela (Prévia) ou o Navegador da aba (`label`).
#[tauri::command]
async fn prova_quadro(app: tauri::AppHandle, rect: Option<navegador::SnapRect>, label: Option<String>) -> Result<String, String> {
    let jpg = match (label, rect) {
        (Some(l), _) => navexterno::snapshot_fmt(&app, &l, true).await?,
        (None, Some(r)) => navegador::snapshot_fmt(&app, r, true).await?,
        _ => return Err("nada pra gravar".into()),
    };
    Ok(base64_encode(&jpg))
}

/// O vídeo pronto → `.cardume/artifacts/browser-<n>.mp4` da worktree: entra nas provas igual ao print.
#[tauri::command(async)]
fn prova_video_salva(state: State<'_, AppState>, task_id: String, dados: String) -> Result<serde_json::Value, String> {
    if dados.len() > navegador::VIDEO_MAX / 3 * 4 + 8 { return Err("o vídeo ficou grande demais — grave um trecho mais curto".into()); }
    let b = base64_decode(&dados).ok_or("não consegui ler o vídeo gravado")?;
    let ext = navegador::video_ext(&b)?;
    let (wt, _) = task_wt_base(&state, &task_id)?;
    let dir = wt.join(".cardume").join("artifacts");
    std::fs::create_dir_all(&dir).map_err(|e| format!("não criei a pasta de artefatos: {e}"))?;
    let n = navegador::next_artifact_name_ext(&dir, ext);
    std::fs::write(dir.join(&n), &b).map_err(|e| format!("não salvei o vídeo: {e}"))?;
    web_log(format!("[prova] {task_id}: vídeo salvo em .cardume/artifacts/{n} ({} KB)", b.len() / 1024));
    Ok(serde_json::json!({ "name": n, "rel": format!(".cardume/artifacts/{n}"), "size": b.len() }))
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
            modelos::modelos_estado,
            modelos::modelos_pesquisar,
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
            painel_progresso,
            painel_agentes,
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
            comando_rapido,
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
            vigia::vigia_relatorio_salvar,
            vigia::vigia_publicar, vigia::vigia_lido, vigia::vigia_feitos,
            vigia::vigia_comentar,
            comando_anexos,
            comando_pasta,
            comando_arquivo,
            pendencias_ler,
            pendencias_gravar,
            comando_agente_stop,
            comando_ponte_ler,
            comando_ponte_responder,
            comando_pagina_foto,
            comando_fala,
            comando_fala_neural,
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
            prova_quadro,
            prova_video_salva,
            artefatos_claude_listar,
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
    fn fala_neural_so_no_endereco_oficial_e_chave_fora_do_argv() {
        assert_eq!(fala_neural_url(" BrazilSouth ").as_deref(), Some("https://brazilsouth.tts.speech.microsoft.com/cognitiveservices/v1"));
        for r in ["", "a", "evil.com/", "evil.com#", "brazil south", "x@y"] { assert_eq!(fala_neural_url(r), None, "{r}"); }
        let x = fala_neural_ssml("a < b & \"c\"</voice>");
        assert!(x.contains("a &lt; b &amp; &quot;c&quot;&lt;/voice&gt;") && x.matches("</voice>").count() == 1, "{x}");
        assert_eq!(fala_neural_em("http://127.0.0.1:9/", "chave\nOutro: x", "oi").unwrap_err(), "FALA_CHAVE_RECUSADA");
        let servidor = |status: &'static str, corpo: Vec<u8>| {
            use std::io::{Read, Write};
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let porta = l.local_addr().unwrap().port();
            let h = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let (mut buf, mut ch) = (Vec::new(), [0u8; 4096]);
                loop { let n = s.read(&mut ch).unwrap(); if n == 0 { break; } buf.extend_from_slice(&ch[..n]); if String::from_utf8_lossy(&buf).contains("</speak>") { break; } }
                let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", corpo.len()).as_bytes());
                let _ = s.write_all(&corpo);
                String::from_utf8_lossy(&buf).to_string()
            });
            (format!("http://127.0.0.1:{porta}/v1"), h)
        };
        let mut wav = b"RIFF".to_vec(); wav.extend(vec![7u8; 4000]);
        let (u, h) = servidor("200 OK", wav.clone());
        assert_eq!(fala_neural_em(&u, "segredo-de-teste", "olá").unwrap(), wav);
        let req = h.join().unwrap();
        assert!(req.contains("Ocp-Apim-Subscription-Key: segredo-de-teste") && req.contains("riff-24khz-16bit-mono-pcm") && req.contains(FALA_NEURAL_VOZ) && req.contains("olá"), "{req}");
        for (st, e) in [("401 Unauthorized", "FALA_CHAVE_RECUSADA"), ("429 Too Many Requests", "FALA_COTA"), ("500 Erro", "FALA_HTTP_500"), ("200 OK", "FALA_SEM_AUDIO")] {
            let (u, h) = servidor(st, b"nada".to_vec());
            assert_eq!(fala_neural_em(&u, "k", "oi").unwrap_err(), e); let _ = h.join();
        }
        assert_eq!(fala_neural_em("http://127.0.0.1:9/", "k", "oi").unwrap_err(), "FALA_SEM_REDE");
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
