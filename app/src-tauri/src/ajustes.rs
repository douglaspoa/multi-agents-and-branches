// AJUSTES — as preferências guardadas em ~/.constellation/settings.json e a política do time.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Preferências do app (não-segredos) em ~/.constellation/settings.json.
pub(crate) fn settings_path() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".constellation").join("settings.json")
}
pub(crate) fn setting_get(key: &str) -> Option<String> {
    let content = std::fs::read_to_string(settings_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&content).ok()?;
    match v.get(key)? {
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}
#[tauri::command(async)]
pub(crate) fn read_settings() -> Result<String, String> {
    Ok(std::fs::read_to_string(settings_path()).unwrap_or_else(|_| "{}".into()))
}
#[tauri::command(async)]
pub(crate) fn write_setting(key: String, value: String) -> Result<(), String> {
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

/// Política de obrigatoriedade DO REPO (.cardume/policy.json) — a "Definition of
/// Done" que o formulário e o motor respeitam. Sem arquivo → defaults sensatos.
/// Campos: minRequirements, proofRequired, testsRequired, docRequired, costWarn.
#[tauri::command(async)]
pub(crate) fn read_policy(state: State<AppState>) -> serde_json::Value {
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
