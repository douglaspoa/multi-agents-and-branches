// ENTREGA SEM CÓDIGO — salvar os entregáveis de uma tarefa numa pasta escolhida pela pessoa.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Pasta padrão das entregas: ~/Documents/Starfork/Entregas
#[tauri::command(async)]
pub(crate) fn deliverables_default_dir() -> String {
    PathBuf::from(home_dir_s()).join("Documents").join("Starfork").join("Entregas").display().to_string()
}
/// Um nome de pasta seguro (sem barra, dois-pontos, ..; no máx. 80 caracteres).
pub(crate) fn safe_dir_component(s: &str) -> String {
    let c: String = s.chars().map(|ch| if matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() { ' ' } else { ch }).collect();
    let c = c.split_whitespace().collect::<Vec<_>>().join(" ");
    let c = c.trim_matches('.').trim().chars().take(80).collect::<String>();
    if c.is_empty() { "entrega".into() } else { c }
}
/// Caminho livre: "x.pdf" já existe → "x (2).pdf".
pub(crate) fn free_path(p: PathBuf) -> PathBuf {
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
pub(crate) fn save_deliverables(state: State<AppState>, task_id: String, names: Vec<String>, base: Option<String>, sub: String) -> Result<String, String> {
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
pub(crate) fn open_folder(path: String) -> Result<(), String> {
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
pub(crate) struct ProjTaskLite {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) status: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjOverview {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) active: i64,
    pub(crate) review: i64,
    pub(crate) tasks: Vec<ProjTaskLite>,
    /// F4: o repositório tem remote (GitHub)? false = "só neste computador · publicar" na tela Projetos
    pub(crate) has_remote: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AllTask {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) status: String,
    pub(crate) stage: String,
    pub(crate) agent: String,
    pub(crate) flag: Option<String>,
    pub(crate) engine: String,
    pub(crate) created_at: i64,
    /// data de conclusão (último evento) — a Central ordena/filtra Concluídas por ela
    pub(crate) finished_at: i64,
    pub(crate) sort_order: Option<i64>,
    pub(crate) repo: String,
    pub(crate) proj: String,
    /// L12 (mesa-bugs-2): sem estes a Central tratava PR aberto de OUTRO projeto como "pronta pra revisar" e o
    /// filtro Tipo errava (o tipo sai da branch/kind) — os mesmos campos do snapshot do projeto aberto
    pub(crate) branch: String,
    pub(crate) kind: String,
    pub(crate) pr_url: Option<String>,
}

/// kind / prUrl saem do spec_json PELO SQLITE (json_extract) — sem desserializar o spec inteiro de cada tarefa de
/// cada projeto. spec quebrado (json_valid=0) vira NULL em vez de derrubar a consulta do projeto todo.
pub(crate) const ALL_TASK_SPEC_SQL: &str = "CASE WHEN json_valid(spec_json) THEN json_extract(spec_json,'$.kind') END, \
     CASE WHEN json_valid(spec_json) THEN json_extract(spec_json,'$.prUrl') END";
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DoneTask {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) objective: String,
    pub(crate) status: String,
    pub(crate) flag: Option<String>,
    pub(crate) branch: String,
    pub(crate) kind: String,
    pub(crate) pr_url: Option<String>,
    pub(crate) summary: Option<String>,
    pub(crate) docs: Vec<String>,
    pub(crate) created_at: i64,
    pub(crate) finished_at: i64,
    pub(crate) repo: String,
    pub(crate) proj: String,
}
