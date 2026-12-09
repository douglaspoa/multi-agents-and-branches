// SKILLS — a biblioteca de habilidades: listar, ligar e desligar, criar e importar.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Lista as skills disponíveis (pessoais em ~/.claude/skills + do projeto em
/// <repo>/.claude/skills), marcando quais estão ATIVAS pra este repo.
#[tauri::command(async)]
pub(crate) fn list_skills(state: State<AppState>) -> Result<serde_json::Value, String> {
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
pub(crate) fn set_active_skills(state: State<AppState>, skills: serde_json::Value) -> Result<(), String> {
    let p = skills_json_path(&state)?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&skills).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(())
}

/// Anda a árvore procurando pastas que contêm SKILL.md (cada uma é uma skill).
pub(crate) fn walk_skills(dir: &std::path::Path, depth: usize, out: &mut Vec<(String, String, PathBuf)>) {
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

pub(crate) fn skill_name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
pub(crate) fn skills_root() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".claude").join("skills")
}

/// Cria uma skill nova na biblioteca pessoal (~/.claude/skills/<nome>/SKILL.md).
#[tauri::command(async)]
pub(crate) fn create_skill(name: String, description: String, body: String) -> Result<String, String> {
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
pub(crate) fn import_skill_md(content: String) -> Result<String, String> {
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
pub(crate) fn git_skills(url: String, branch: Option<String>, subpath: Option<String>, picks: Option<Vec<String>>) -> Result<serde_json::Value, String> {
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
