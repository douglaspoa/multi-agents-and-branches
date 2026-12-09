// AMBIENTE E IAs — o que está instalado nesta máquina (claude, codex, gh…), o teste de conexão e a statusline.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Item obrigatório "Motor de IA (pelo menos um)" do Ambiente: ok se QUALQUER motor está disponível,
/// mostrando qual as chamadas auxiliares vão usar; nenhum → as 3 correções possíveis (uma por linha).
pub(crate) fn env_ai_item(pref: &str, av: &ai_once::Avail, codex_login: bool) -> EnvCheck {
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
pub(crate) fn ai_avail_refresh() { ai_once::clear_avail_cache(); plan_usage::clear_caches(); }

/// Painel "Sua IA": estado de CADA motor (pronto · falta instalar · falta login · falta chave) com as correções —
/// a mesma disponibilidade do ai_once/Ambiente, sem cache (o "verificar de novo" vale na hora).
#[tauri::command(async)]
pub(crate) fn ai_engines_status() -> Vec<ai_once::EngineStatus> { ai_once::engines_status() }
/// IAs que só rodam no TERMINAL integrado (`starfork ia gemini|opencode`): instaladas? Mesmo resolvedor único do
/// terminal (bin_resolve ≡ src/terminal.ts resolveAiBin) — Ajustes › IA e modelos mostra o estado real.
#[tauri::command(async)]
pub(crate) fn term_ai_bins() -> serde_json::Value {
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
pub(crate) fn claude_statusline_cli(repo: Option<PathBuf>, sub: &str, node: Option<String>) -> Result<serde_json::Value, String> {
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
pub(crate) fn claude_statusline_set(state: State<AppState>, on: bool) -> Result<serde_json::Value, String> {
    let r = claude_statusline_cli(active_repo(&state).ok(), if on { "install" } else { "uninstall" }, on.then(node_bin));
    if r.is_ok() { plan_usage::SL_REPAIR.store(false, std::sync::atomic::Ordering::SeqCst); }
    r
}
/// Estado da barra pro cartão do Claude: node ok? o projeto aberto tem barra própria (que substitui a nossa)?
#[tauri::command(async)]
pub(crate) fn claude_statusline_status(state: State<AppState>) -> Result<serde_json::Value, String> {
    claude_statusline_cli(active_repo(&state).ok(), "status", None)
}
/// Boot: barra instalada com um node que sumiu (nvm removeu a versão…) → reinstala (idempotente) com o node atual;
/// falhou → o cartão do Claude mostra "a barra de status do Claude precisa ser reparada".
pub(crate) fn claude_statusline_boot_repair() {
    if plan_usage::statusline_node_missing(&plan_usage::claude_config_dir()).is_none() { return; }
    if let Err(e) = claude_statusline_cli(None, "install", Some(node_bin())) {
        eprintln!("[starfork] barra de status do Claude precisa ser reparada: {e}");
        plan_usage::SL_REPAIR.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Painel "Sua IA" → "testar": chamada mínima FORÇANDO o motor, prazo curto; erro humano do próprio motor.
#[tauri::command(async)]
pub(crate) fn ai_test(engine: String, model: Option<String>) -> Result<ai_once::AiTestOut, String> { ai_once::ai_test_run(&engine, model.as_deref()) }

/// Item opcional "DeepSeek Harness (beta)": binário + Node compatível (^22.19 ou ≥24) + DEEPSEEK_API_KEY.
pub(crate) fn env_dsh_item() -> EnvCheck {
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
pub(crate) fn env_dsh_status_item(name: String, found: &str, version: &str, st: Result<(), String>) -> EnvCheck {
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
pub(crate) fn env_mobile_items(cli: &str) -> Vec<EnvCheck> {
    let mut c = node_cmd();
    c.args(["--disable-warning=ExperimentalWarning", cli, "mobile", "doctor", "--json"]);
    // o doctor roda simctl e emulador EM PARALELO (15 s cada) + a varredura: 45 s cobre com folga
    let r = output_timeout(c, 45).map(|o| env_mobile_parse(&String::from_utf8_lossy(&o.stdout), cfg!(target_os = "macos")));
    env_mobile_or_silent(r)
}
/// Sem resposta (tempo esgotado/erro/JSON vazio) → UM item "não respondeu" em vez de sumir calado.
pub(crate) fn env_mobile_or_silent(r: Result<Vec<EnvCheck>, String>) -> Vec<EnvCheck> {
    match r {
        Ok(v) if !v.is_empty() => v,
        Ok(_) => vec![env_mobile_silent("a checagem não devolveu resultado")],
        Err(e) => vec![env_mobile_silent(&e)],
    }
}
pub(crate) fn env_mobile_silent(why: &str) -> EnvCheck {
    EnvCheck {
        kind: "opt".into(),
        name: "Provas mobile (simulador/emulador)".into(),
        ok: false,
        detail: format!("a checagem do simulador/emulador não respondeu ({})", why.chars().take(160).collect::<String>()),
        fix: "clique em \"verificar de novo\"; se persistir, rode no Terminal: cardume mobile doctor".into(),
    }
}
/// JSON do doctor → itens do Ambiente (puro — testável). Fora do macOS o item do iOS não aparece (não tem correção).
pub(crate) fn env_mobile_parse(stdout: &str, macos: bool) -> Vec<EnvCheck> {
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
pub(crate) fn env_check() -> Vec<EnvCheck> {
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
