// APNs — o push de verdade pro iPhone, com o app fechado.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- APNs: push REAL pro iPhone (app fechado) ----------
// JWT ES256 assinado com a key .p8 da conta Apple (openssl faz a assinatura;
// aqui só convertemos DER→JOSE). Token cacheado por ~40min como a Apple pede.
pub(crate) fn b64url(data: &[u8]) -> String {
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
pub(crate) fn der_to_jose(der: &[u8]) -> Option<[u8; 64]> {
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
pub(crate) static APNS_JWT: std::sync::OnceLock<std::sync::Mutex<(String, std::time::Instant)>> = std::sync::OnceLock::new();
pub(crate) fn apns_jwt() -> Result<String, String> {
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
pub(crate) fn apns_push(token: String, title: String, body: String, category: Option<String>, task_id: Option<String>, question_id: Option<String>) -> Result<String, String> {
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

/// Plano Grátis (F1): canal PÚBLICO de atualização, pra quem está sem conta — o latest.json dos downloads da landing no
/// GitHub Releases (mesmo formato do bucket privado). Pelo Rust porque o github.com responde 302 sem CORS (o fetch do
/// WebView não segue). URL FIXA (nada vindo do front). 404/sem rede/qualquer falha → "" (o front fica em silêncio).
pub(crate) const UPD_PUB_MANIFEST: &str = "https://github.com/douglaspoa/multi-agents-and-branches/releases/latest/download/latest.json";
/// Plano Grátis: o zip PÚBLICO (downloads da landing no GitHub Releases). URL constante — o front não escolhe nada.
pub(crate) const UPD_PUB_ZIP: &str = "https://github.com/douglaspoa/multi-agents-and-branches/releases/latest/download/Starfork-portable.zip";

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

pub(crate) static PROJECT_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) static ORQ_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Instruções do chat do PROJETO (sem nome de ninguém: quem fala vem de quem.rs).
pub(crate) const PROJECT_CHAT_SYS: &str = "Você é o copiloto do PROJETO aberto no Starfork, conversando com o dev em português. Pode e DEVE ler o código de verdade (Read/Grep/Glob, git log/show/diff) antes de afirmar qualquer coisa — nada de chutar pela memória. Você NÃO edita arquivos nem roda comandos que alterem estado: é conversa + leitura. Seja direto e específico (arquivos/linhas quando útil). Se o assunto virar trabalho concreto, diga que dá pra transformar a conversa numa tarefa pelo botão 'virar tarefa'.";
