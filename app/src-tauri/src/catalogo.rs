// CATÁLOGO DE AGENTES — a configuração de agentes e fluxos: ler, salvar, reverter e restaurar.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Catálogo de agentes/workflows (cardume.config.json) para o modal de nova tarefa.
#[tauri::command(async)]
pub(crate) fn config(state: State<AppState>) -> Result<serde_json::Value, String> {
    let repo = repo_of(&state)?;
    let repo_cfg = match std::fs::read_to_string(repo.join("cardume.config.json")) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| e.to_string())?,
        Err(_) => serde_json::json!({ "agents": [], "workflows": [] }),
    };
    Ok(merge_global_catalog(repo_cfg))
}

/// Catálogo global do usuário (~/.cardume/agents.json) — agentes/workflows
/// disponíveis em TODO projeto. O config do repo tem precedência por id.
pub(crate) fn merge_global_catalog(mut cfg: serde_json::Value) -> serde_json::Value {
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
pub(crate) fn save_config(state: State<AppState>, config: serde_json::Value) -> Result<(), String> {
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
pub(crate) fn config_agent_changes(old: &serde_json::Value, new: &serde_json::Value) -> Vec<(String, String, String, Option<String>, String)> {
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
pub(crate) fn agent_revert(state: State<AppState>, repo: Option<String>, agent_id: String, reason: Option<String>) -> Result<serde_json::Value, String> {
    let repo = repo_or(&state, repo)?; // F5: a Memória pode estar mostrando outro projeto — o cartão manda o dele
    agent_revert_in(&repo, &agent_id, reason.as_deref().unwrap_or(""))
}
pub(crate) fn agent_revert_in(repo: &Path, agent_id: &str, reason: &str) -> Result<serde_json::Value, String> {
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
pub(crate) fn agent_restore_persona(state: State<AppState>, repo: Option<String>, agent_id: String, v: i64) -> Result<serde_json::Value, String> {
    let repo = repo_or(&state, repo)?;
    agent_restore_persona_in(&repo, &agent_id, v)
}
pub(crate) fn agent_restore_persona_in(repo: &Path, agent_id: &str, v: i64) -> Result<serde_json::Value, String> {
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
