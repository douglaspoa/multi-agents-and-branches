// SISTEMA — apagar uma tarefa, o log da janela (web_log) e os atalhos pros Ajustes do macOS.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Caminho do log do webview: no Mac fica /tmp/constellation-web.log (scripts e o time leem ali);
/// no Windows/Linux, a pasta temporária do sistema (E10 — o /tmp fixo não existe no Windows).
pub(crate) fn web_log_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        PathBuf::from("/tmp/constellation-web.log")
    } else {
        std::env::temp_dir().join("constellation-web.log")
    }
}
/// Espelha o console do webview no log acima — sem isso,
/// erro de JS nos ticks é invisível e vira caça às cegas.
#[tauri::command(async)]
pub(crate) fn web_log(line: String) {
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
pub(crate) async fn notify_native(app: tauri::AppHandle, title: String, body: String, task_id: Option<String>) -> Result<(), String> {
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
pub(crate) async fn notif_status() -> Result<String, String> {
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
pub(crate) fn open_privacy_settings(kind: Option<String>) -> Result<(), String> {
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
pub(crate) fn notif_open_settings() -> Result<(), String> {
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

// ===== Painel de Issues: conexão genérica com um tracker (conector declarativo) =====
pub(crate) fn constellation_home() -> PathBuf {
    PathBuf::from(home_dir_s()).join(".constellation")
}

/// Abre uma URL no navegador do sistema (o WKWebView não abre target=_blank).
#[tauri::command(async)]
pub(crate) fn open_url(url: String) -> Result<(), String> {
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
pub(crate) fn oauth_wait_callback(authorize_url: String) -> Result<String, String> {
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

/// Momento do build (mtime do executável) — carimbo no rodapé pra saber qual
/// versão está rodando (evita depurar tela de build antiga).
#[tauri::command(async)]
pub(crate) fn build_info() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis().to_string())
        .unwrap_or_default()
}

// ---------- Entrega sem código: salvar os entregáveis numa pasta do usuário ----------
/// Pasta do usuário em qualquer SO — a mesma que o motor enxerga (Node os.homedir()): no Windows
/// USERPROFILE primeiro; no macOS/Linux HOME. Antes, 11 lugares liam só o HOME: no Windows o cofre
/// (llm.env), settings.json, skills e o catálogo global caíam numa pasta RELATIVA ao diretório atual.
pub(crate) fn home_dir_s() -> String {
    home_opt().unwrap_or_else(|| {
        // nunca em silêncio: sem pasta do usuário, cofre/configurações iriam pra pasta atual
        eprintln!("[starfork] pasta do usuário não encontrada (HOME/USERPROFILE vazios) — usando a pasta atual");
        ".".into()
    })
}
pub(crate) fn home_opt() -> Option<String> {
    home_from(std::env::var("HOME").ok(), std::env::var("USERPROFILE").ok(), cfg!(windows))
}
pub(crate) fn home_from(home: Option<String>, profile: Option<String>, windows: bool) -> Option<String> {
    let home = home.filter(|h| !h.trim().is_empty());
    let profile = profile.filter(|p| !p.trim().is_empty());
    if windows { profile.or(home) } else { home.or(profile) }
}
