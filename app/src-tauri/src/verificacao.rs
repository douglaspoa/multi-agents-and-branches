// VERIFICAÇÃO — o portão de checagens do projeto (testes, lint, tipos, build) e a leitura do selo do motor.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- Gate de verificação: checagens do projeto (testes, lint, tipos, build) ----------
// O projeto declara as checagens em <repo>/.cardume/checks.json (Preferências do projeto →
// "Checagens antes de aprovar"). Sem arquivo, vale o que for DETECTADO na cópia da tarefa
// (package.json, Cargo.toml, pytest, go.mod). Cada checagem roda NA WORKTREE da tarefa, num
// grupo de processo próprio (detach_new_group) com tempo-limite (signal_group mata a árvore),
// e devolve exit code, duração e as últimas ~200 linhas do log — não um .txt que o agente escreveu.

#[derive(Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CheckDef {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) cmd: String,
    #[serde(default)]
    pub(crate) on: bool,
    /// de onde veio: "package.json", "Cargo.toml", "pytest", "go.mod" ou "custom"
    #[serde(default)]
    pub(crate) source: String,
    /// por que o comando é este (ex.: "bun.lock pede bun, que não está instalado — usando npm"; "comando editado")
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) note: String,
}

/// Gerenciador de pacotes do projeto JS (o lockfile pede um; a pessoa pode escolher outro em "checagens").
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PmInfo {
    /// o que o lockfile pede (npm sem lockfile de outro)
    pub(crate) lock: String,
    /// o que as checagens usam de fato
    pub(crate) used: String,
    /// escolha salva do projeto (.cardume/checks.json › pm), se houver
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) choice: Option<String>,
    /// gerenciadores instalados neste computador (no PATH das checagens)
    pub(crate) available: Vec<String>,
    /// por que `used` ≠ `lock` (vazio quando é o do lockfile)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) note: String,
}
pub(crate) const JS_PMS: [&str; 4] = ["npm", "pnpm", "yarn", "bun"];
/// Qual gerenciador rodar. Ordem: escolha do projeto → o do lockfile, se instalado → senão o primeiro instalado
/// (npm, pnpm, yarn, bun) — 28/10: bun.lock sem bun no computador virava "exit 127" e bloqueava a aprovação em loop.
/// Nada instalado → o do lockfile (o "não rodou: X não está instalado" explica).
pub(crate) fn pick_pm(dir: &Path, choice: Option<&str>, has: &dyn Fn(&str) -> bool) -> PmInfo {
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
pub(crate) fn pm_run(pm: &str, s: &str) -> String {
    match pm {
        "pnpm" => format!("pnpm run {s}"),
        "yarn" => format!("yarn {s}"),
        "bun" => format!("bun run {s}"),
        _ => format!("npm run {s} --silent"),
    }
}

/// Checagens que dá pra deduzir dos arquivos do projeto (com o gerenciador que EXISTE neste computador).
pub(crate) fn detect_checks_in(dir: &Path, cfg: &serde_json::Value) -> Vec<CheckDef> {
    let path = checks_path_env();
    detect_checks_with(dir, cfg["pm"].as_str(), &|b| bin_on_path(b, &path))
}
/// O PmInfo do projeto JS (None sem package.json) — o front oferece "usar npm" com o que existe.
pub(crate) fn project_pm(dir: &Path, cfg: &serde_json::Value) -> Option<PmInfo> {
    if !dir.join("package.json").is_file() { return None; }
    let path = checks_path_env();
    Some(pick_pm(dir, cfg["pm"].as_str(), &|b| bin_on_path(b, &path)))
}
/// `on` = ligada por padrão (build fica desligado: costuma ser lento e o typecheck já pega o grosso).
/// `has(bin)` = o binário existe no PATH das checagens (puro pra teste).
pub(crate) fn detect_checks_with(dir: &Path, pm_choice: Option<&str>, has: &dyn Fn(&str) -> bool) -> Vec<CheckDef> {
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
pub(crate) fn effective_checks(detected: &[CheckDef], cfg: &serde_json::Value) -> Vec<CheckDef> {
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

pub(crate) fn checks_cfg_path(repo: &Path) -> PathBuf { repo.join(".cardume").join("checks.json") }
pub(crate) fn read_checks_cfg(repo: &Path) -> serde_json::Value {
    std::fs::read_to_string(checks_cfg_path(repo))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}
pub(crate) fn checks_timeout_secs(cfg: &serde_json::Value) -> u64 {
    cfg["timeoutMin"].as_u64().filter(|m| *m >= 1 && *m <= 120).unwrap_or(10) * 60
}

/// Últimas N linhas do log, sem cores ANSI e com cada linha limitada — memória
/// constante mesmo com teste que cospe megabytes.
pub(crate) struct LineTail {
    pub(crate) max_lines: usize,
    pub(crate) max_cols: usize,
    pub(crate) lines: std::collections::VecDeque<String>,
    pub(crate) total: usize,
}
impl LineTail {
    pub(crate) fn new(max_lines: usize, max_cols: usize) -> Self { LineTail { max_lines, max_cols, lines: Default::default(), total: 0 } }
    pub(crate) fn push(&mut self, raw: &str) {
        let mut s = strip_ansi(raw.trim_end_matches(['\r', '\n']));
        if s.chars().count() > self.max_cols {
            s = s.chars().take(self.max_cols).collect::<String>() + "…";
        }
        self.total += 1;
        self.lines.push_back(s);
        while self.lines.len() > self.max_lines { self.lines.pop_front(); }
    }
    pub(crate) fn text(&self) -> String {
        let cut = self.total.saturating_sub(self.lines.len());
        let head = if cut > 0 { format!("… ({cut} linhas antes cortadas)\n") } else { String::new() };
        head + &self.lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}
pub(crate) fn strip_ansi(s: &str) -> String {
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
pub(crate) fn fnv64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts { for b in p.iter() { h ^= *b as u64; h = h.wrapping_mul(0x0100_0000_01b3); } }
    h
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskFingerprint {
    pub(crate) fingerprint: String,
    pub(crate) head: String,
    pub(crate) dirty: bool,
}
/// "Versão" do código da tarefa: HEAD + (se houver) hash das mudanças não commitadas.
/// Mudou → as checagens anteriores ficam desatualizadas. `.cardume/` fica de fora
/// (relatório/prints do agente não invalidam teste).
pub(crate) fn wt_fingerprint(wt: &Path) -> Result<TaskFingerprint, String> {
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

pub(crate) fn task_worktree(state: &State<AppState>, task_id: &str) -> Result<PathBuf, String> {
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
pub(crate) struct CheckResult {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) cmd: String,
    pub(crate) ok: bool,
    pub(crate) exit_code: Option<i32>,
    pub(crate) duration_ms: u64,
    pub(crate) timed_out: bool,
    pub(crate) stopped: bool,
    pub(crate) log: String,
    /// "não rodou": a ferramenta do comando não está instalada (exit 127) — o front mostra "não rodou", não "falhou"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) not_found: Option<String>,
}

/// pid do grupo da checagem em andamento por tarefa (pra "parar") + tarefas canceladas.
pub(crate) static CHECK_PIDS: std::sync::OnceLock<Mutex<HashMap<String, i32>>> = std::sync::OnceLock::new();
pub(crate) static CHECK_STOPS: std::sync::OnceLock<Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
pub(crate) fn check_pids() -> &'static Mutex<HashMap<String, i32>> { CHECK_PIDS.get_or_init(|| Mutex::new(HashMap::new())) }
pub(crate) fn check_stops() -> &'static Mutex<std::collections::HashSet<String>> { CHECK_STOPS.get_or_init(|| Mutex::new(Default::default())) }

/// PATH pras checagens: app aberto pelo Finder tem PATH mínimo (/usr/bin:/bin…) — junta o node resolvido e as
/// pastas de toolchain do usuário do resolvedor único (bin_resolve: nvm, fnm, volta, asdf, mise, npm global,
/// Homebrew, /usr/local/bin, ~/.local/bin, pnpm, ~/.bun/bin) + cargo e go. Só pastas que existem.
pub(crate) fn checks_path_env() -> String {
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
pub(crate) fn bin_on_path(name: &str, path: &str) -> bool {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let names: Vec<String> = if cfg!(windows) { vec![format!("{name}.cmd"), format!("{name}.exe"), name.to_string()] } else { vec![name.to_string()] };
    path.split(sep).filter(|d| !d.is_empty()).any(|d| names.iter().any(|n| Path::new(d).join(n).is_file()))
}
/// Exit 127 (Windows 9009) com o shell dizendo que o PRIMEIRO comando não existe = "não deu pra rodar", não teste
/// vermelho: devolve o nome da ferramenta que falta (bun, pnpm…). Um binário que falta DENTRO do script (eslint sem
/// `npm install`) continua sendo falha comum — o log diz qual.
pub(crate) fn missing_tool(cmd: &str, exit: Option<i32>, log: &str) -> Option<String> {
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
pub(crate) fn run_one_check(task_id: &str, dir: &Path, def: &CheckDef, secs: u64) -> CheckResult {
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
/// Igual ao run_checks_in, mas `decide` pode devolver o resultado SEM rodar o comando (o selo do motor, onda 1.1).
pub(crate) fn run_checks_in_with(task_id: &str, wt: &Path, defs: &[CheckDef], secs: u64, mut on_step: impl FnMut(&CheckDef, Option<&CheckResult>), mut decide: impl FnMut(&CheckDef) -> Option<CheckResult>) -> Vec<CheckResult> {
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
pub(crate) fn is_test_check(d: &CheckDef) -> bool {
    if matches!(d.id.as_str(), "npm:test" | "cargo:test" | "py:pytest" | "go:test") { return true; }
    let c = d.cmd.trim();
    ["npm test", "npm run test", "pnpm test", "pnpm run test", "yarn test", "bun run test", "cargo test", "go test", "pytest", "python -m pytest", "python3 -m pytest", "swift test"]
        .iter().any(|p| c == *p || c.starts_with(&format!("{p} ")))
}

#[derive(Debug, PartialEq)]
pub(crate) enum SealUse { Use(bool, String, u64), Wait, Run }

/// O selo do motor é desta checagem? Id detectado → o runner do selo tem de ser o mesmo (npm:test ↔ npm/pnpm/yarn/bun,
/// cargo:test ↔ cargo, py:pytest ↔ pytest, go:test ↔ go). Comando próprio → só se for IDÊNTICO à linha que o motor
/// rodou (um comando mais rigoroso, -race/--all-features/tests/integration, roda sempre).
pub(crate) fn seal_matches(d: &CheckDef, t: &serde_json::Value) -> bool {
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
pub(crate) fn seal_decision(d: &CheckDef, spec: &serde_json::Value, head: &str, dirty: bool, now: i64) -> SealUse {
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

pub(crate) fn task_spec_json(db: &Path, task_id: &str) -> serde_json::Value {
    let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return serde_json::json!({}) };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(3000));
    conn.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}))
}

/// As checagens do projeto com os TESTES vindos do selo do motor (mesma versão) — o FT-5 do "aprovar e abrir PR" e o
/// repo_checks do celular. `waiting(d, segundos)` avisa a tela enquanto espera a verificação do motor.
pub(crate) fn run_checks_sealed(db: Option<PathBuf>, task_id: &str, wt: &Path, defs: &[CheckDef], secs: u64, fp: &TaskFingerprint, on_step: impl FnMut(&CheckDef, Option<&CheckResult>), mut waiting: impl FnMut(&CheckDef, u64)) -> Vec<CheckResult> {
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
pub(crate) struct ChecksConfig {
    pub(crate) detected: Vec<CheckDef>,
    pub(crate) effective: Vec<CheckDef>,
    pub(crate) cfg: serde_json::Value,
    pub(crate) file: String,
    pub(crate) dir: String,
    /// gerenciador de pacotes (projeto JS): o do lockfile, o usado, os instalados — pra "usar npm" quando falta o bun
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pm: Option<PmInfo>,
}
/// Checagens do projeto: detectadas (na cópia da tarefa, se `task_id`; senão no repo)
/// + a configuração salva. O front mostra/edita; `run_checks` usa a mesma conta.
#[tauri::command(async)]
pub(crate) fn checks_config(state: State<AppState>, task_id: Option<String>) -> Result<ChecksConfig, String> {
    let repo = repo_of(&state)?;
    let dir = task_id.as_deref().filter(|s| !s.is_empty()).and_then(|t| task_worktree(&state, t).ok()).unwrap_or_else(|| repo.clone());
    let cfg = read_checks_cfg(&repo);
    let detected = detect_checks_in(&dir, &cfg);
    let effective = effective_checks(&detected, &cfg);
    let pm = project_pm(&dir, &cfg);
    Ok(ChecksConfig { detected, effective, cfg, file: checks_cfg_path(&repo).display().to_string(), dir: dir.display().to_string(), pm })
}

#[tauri::command(async)]
pub(crate) fn checks_save(state: State<AppState>, cfg: serde_json::Value) -> Result<String, String> {
    if !cfg.is_object() { return Err("configuração inválida".into()); }
    let repo = repo_of(&state)?;
    let p = checks_cfg_path(&repo);
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(p.display().to_string())
}

#[tauri::command(async)]
pub(crate) fn task_fingerprint(state: State<AppState>, task_id: String) -> Result<TaskFingerprint, String> {
    wt_fingerprint(&task_worktree(&state, &task_id)?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChecksRun {
    pub(crate) fingerprint: String,
    pub(crate) head: String,
    pub(crate) dirty: bool,
    pub(crate) at: i64,
    pub(crate) results: Vec<CheckResult>,
}
/// Roda as checagens ligadas do projeto na worktree da tarefa. Progresso sai no
/// evento `checks-progress` ({ taskId, id, label, phase: "start"|"done", result }).
#[tauri::command(async)]
pub(crate) fn run_checks(app: tauri::AppHandle, state: State<AppState>, task_id: String) -> Result<ChecksRun, String> {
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
pub(crate) fn run_checks_stop(task_id: String) -> bool {
    check_stops().lock().unwrap_or_else(|e| e.into_inner()).insert(task_id.clone());
    let pid = check_pids().lock().unwrap_or_else(|e| e.into_inner()).get(&task_id).copied();
    if let Some(p) = pid { signal_group(p, procsig::KILL); true } else { false }
}

/// "Aprovar mesmo assim": registra o motivo no projeto (.cardume/checks-overrides.jsonl).
#[tauri::command(async)]
pub(crate) fn checks_override_log(state: State<AppState>, task_id: String, reason: String, fingerprint: String, failing: Vec<String>) -> Result<(), String> {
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
pub(crate) fn repo_checks(state: State<AppState>, task_id: String) -> Result<Vec<RepoCheck>, String> {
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
