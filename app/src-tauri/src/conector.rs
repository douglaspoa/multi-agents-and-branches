// CONECTOR MCP (11/12). Deixa a pessoa controlar o Starfork a partir do Claude (conector personalizado). O servidor é o
// conector-mcp.mjs (HTTP, só em 127.0.0.1, OAuth com PKCE); este módulo liga/desliga esse processo e é a ponta do app
// na PONTE dele (~/.constellation/conector-mcp/ponte): lê os pedidos de ferramenta e os pedidos de ACESSO, e devolve
// as respostas. Nada aqui abre porta pra fora nem cria túnel: expor o endereço é um passo à parte, que a pessoa decide.
//
// Desligado por padrão. A ponte é separada da do agente do Comando de propósito: pedido que veio de fora nunca cai na
// fila de quem está conversando dentro do app, e vice-versa.
use super::*;

pub(crate) const CONECTOR_MCP_JS: &str = include_str!("../conector-mcp.mjs");
pub(crate) const CONECTOR_PORTA: u16 = 47600;
pub(crate) static CONECTOR_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) fn conector_dir() -> PathBuf { PathBuf::from(home_dir_s()).join(".constellation").join("conector-mcp") }

/// Pedidos novos da ponte: ferramentas (cada uma é entregue UMA vez: vira .run.json) e acessos esperando o sim da pessoa
/// (ficam no lugar até serem respondidos; a tela não repete o cartão pelo id). Também marca que o app está vivo.
pub(crate) fn ponte_ler_em(ponte: &Path) -> serde_json::Value {
    let _ = std::fs::create_dir_all(ponte);
    let _ = std::fs::write(ponte.join("vivo"), b"1");
    let (mut pedidos, mut acessos) = (vec![], vec![]);
    let Ok(rd) = std::fs::read_dir(ponte) else { return serde_json::json!({ "pedidos": pedidos, "acessos": acessos }) };
    let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    files.sort();
    let agora = std::time::SystemTime::now();
    for f in files {
        let nome = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let velho = |seg: u64| f.metadata().and_then(|m| m.modified()).ok().and_then(|t| agora.duration_since(t).ok()).map(|d| d.as_secs() > seg).unwrap_or(false);
        if nome.ends_with(".req.json") {
            let Ok(txt) = std::fs::read_to_string(&f) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { let _ = std::fs::remove_file(&f); continue };
            if std::fs::rename(&f, ponte.join(nome.replace(".req.json", ".run.json"))).is_ok() { pedidos.push(v); }
        } else if nome.ends_with(".auth.json") {
            if velho(300) { let _ = std::fs::remove_file(&f); continue; } // o servidor já desistiu deste pedido
            if let Ok(v) = std::fs::read_to_string(&f).map_err(|_| ()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|_| ())) { acessos.push(v); }
        } else if (nome.ends_with(".run.json") || nome.ends_with(".res.json") || nome.ends_with(".authok.json") || nome.ends_with(".tmp")) && velho(3600) {
            let _ = std::fs::remove_file(&f); // sobra de pedido que ninguém mais espera
        }
    }
    serde_json::json!({ "pedidos": pedidos, "acessos": acessos })
}
pub(crate) fn ponte_id_remoto_ok(id: &str) -> bool { !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') }
pub(crate) fn ponte_responder_em(ponte: &Path, id: &str, texto: &str) -> Result<(), String> {
    if !ponte_id_remoto_ok(id) { return Err("id inválido".to_string()); }
    if !ponte.join(format!("{id}.run.json")).exists() { return Err("pedido desconhecido".to_string()); }
    let tmp = ponte.join(format!("{id}.res.tmp")); let fin = ponte.join(format!("{id}.res.json"));
    std::fs::write(&tmp, serde_json::json!({ "texto": texto }).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &fin).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(ponte.join(format!("{id}.run.json")));
    Ok(())
}
/// O sim (ou não) da pessoa a um pedido de acesso. Só responde pedido que existe; escopo fora da lista é descartado,
/// e "agir" nunca vai sem "ler".
pub(crate) fn acesso_responder_em(ponte: &Path, id: &str, ok: bool, agir: bool) -> Result<(), String> {
    if !ponte_id_remoto_ok(id) { return Err("id inválido".to_string()); }
    let pedido = ponte.join(format!("{id}.auth.json"));
    if !pedido.exists() { return Err("este pedido de acesso não existe mais (passou do tempo)".to_string()); }
    let escopos: Vec<&str> = if !ok { vec![] } else if agir { vec!["starfork.ler", "starfork.agir"] } else { vec!["starfork.ler"] };
    let tmp = ponte.join(format!("{id}.authok.tmp"));
    std::fs::write(&tmp, serde_json::json!({ "ok": ok, "escopos": escopos }).to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, ponte.join(format!("{id}.authok.json"))).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(pedido);
    Ok(())
}
fn conta_linhas(f: &Path) -> usize { std::fs::read_to_string(f).map(|t| t.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0) }
pub(crate) fn status_em(dir: &Path, ligado: bool) -> serde_json::Value {
    let acessos = std::fs::read_to_string(dir.join("estado.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("acessos").and_then(|a| a.as_array()).map(|a| a.iter().map(|x| serde_json::json!({ "agir": x.get("escopos").and_then(|e| e.as_array()).map(|e| e.iter().any(|s| s == "starfork.agir")).unwrap_or(false), "criado": x.get("criado").cloned().unwrap_or(serde_json::Value::Null) })).collect::<Vec<_>>())).unwrap_or_default();
    serde_json::json!({ "ligado": ligado, "porta": CONECTOR_PORTA, "endereco": format!("http://127.0.0.1:{CONECTOR_PORTA}/mcp"), "acessos": acessos,
        "chamadas": conta_linhas(&dir.join("chamadas.jsonl")), "ruins": conta_linhas(&dir.join("casos-ruins.jsonl")), "pasta": dir.to_string_lossy() })
}
fn vivo() -> bool { let pid = CONECTOR_PID.load(std::sync::atomic::Ordering::SeqCst); pid > 0 && pid_alive(pid) }

#[tauri::command(async)]
pub(crate) fn conector_status() -> Result<serde_json::Value, String> { Ok(status_em(&conector_dir(), vivo())) }
/// Liga o servidor (se já está no ar, só atualiza a lista de ações). `acoes` é o mesmo texto que o agente do Comando recebe.
#[tauri::command(async)]
pub(crate) fn conector_ligar(acoes: String) -> Result<serde_json::Value, String> {
    let dir = conector_dir(); std::fs::create_dir_all(dir.join("ponte")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)); }
    std::fs::write(dir.join("acoes.txt"), acoes).map_err(|e| e.to_string())?;
    if vivo() { return Ok(status_em(&dir, true)); }
    let js = dir.join("conector-mcp.mjs"); std::fs::write(&js, CONECTOR_MCP_JS).map_err(|e| e.to_string())?;
    let _ = std::fs::write(dir.join("ponte").join("vivo"), b"1");
    let mut cmd = Command::new(node_bin());
    cmd.arg(&js).env("STARFORK_CONECTOR_DIR", &dir).env("STARFORK_CONECTOR_PORTA", CONECTOR_PORTA.to_string()).env("STARFORK_CONECTOR_PAI", std::process::id().to_string())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach_new_group(&mut cmd);
    let child = cmd.spawn().map_err(|e| format!("não consegui ligar o conector: {e}"))?;
    let pid = child.id() as i32; CONECTOR_PID.store(pid, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(std::time::Duration::from_millis(700));
    if !pid_alive(pid) { CONECTOR_PID.store(0, std::sync::atomic::Ordering::SeqCst); return Err(format!("o conector não ficou no ar (a porta {CONECTOR_PORTA} pode estar em uso por outro programa)")); }
    web_log(format!("[conector] ligado em 127.0.0.1:{CONECTOR_PORTA} (pid {pid})"));
    Ok(status_em(&dir, true))
}
pub(crate) fn conector_para() -> bool { let pid = CONECTOR_PID.swap(0, std::sync::atomic::Ordering::SeqCst); if pid > 0 { signal_group(pid, procsig::KILL); true } else { false } }
#[tauri::command(async)]
pub(crate) fn conector_desligar() -> Result<serde_json::Value, String> { if conector_para() { web_log("[conector] desligado".to_string()); } Ok(status_em(&conector_dir(), false)) }
/// Corta todos os acessos já dados: para o servidor e apaga os clientes e tokens. Quem estava conectado precisa pedir de novo.
#[tauri::command(async)]
pub(crate) fn conector_revogar() -> Result<serde_json::Value, String> {
    let ligado = conector_para(); let dir = conector_dir();
    let _ = std::fs::remove_file(dir.join("estado.json"));
    web_log("[conector] acessos revogados".to_string());
    Ok(serde_json::json!({ "religar": ligado }))
}
#[tauri::command(async)]
pub(crate) fn conector_ponte_ler() -> Result<serde_json::Value, String> { Ok(ponte_ler_em(&conector_dir().join("ponte"))) }
#[tauri::command(async)]
pub(crate) fn conector_ponte_responder(id: String, texto: String) -> Result<(), String> { ponte_responder_em(&conector_dir().join("ponte"), &id, &texto) }
#[tauri::command(async)]
pub(crate) fn conector_acesso_responder(id: String, ok: bool, agir: bool) -> Result<(), String> {
    let r = acesso_responder_em(&conector_dir().join("ponte"), &id, ok, agir);
    if r.is_ok() { web_log(format!("[conector] pedido de acesso {}", if !ok { "recusado" } else if agir { "aprovado (ler e agir)" } else { "aprovado (só ler)" })); }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pasta(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("sfconector-{}-{}", n, std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }

    #[test]
    fn pedido_de_ferramenta_e_entregue_uma_vez_e_a_resposta_fecha_o_ciclo() {
        let p = pasta("ciclo");
        std::fs::write(p.join("a1-b2.req.json"), r#"{"id":"a1-b2","tool":"ver","args":{"o_que":"geral"},"remoto":true}"#).unwrap();
        let l = ponte_ler_em(&p);
        assert_eq!(l["pedidos"].as_array().unwrap().len(), 1); assert_eq!(l["pedidos"][0]["tool"], "ver");
        assert!(p.join("vivo").exists(), "ler a ponte marca que o app está vivo");
        assert_eq!(ponte_ler_em(&p)["pedidos"].as_array().unwrap().len(), 0, "não entrega o mesmo pedido duas vezes");
        ponte_responder_em(&p, "a1-b2", "tudo certo").unwrap();
        assert!(std::fs::read_to_string(p.join("a1-b2.res.json")).unwrap().contains("tudo certo")); assert!(!p.join("a1-b2.run.json").exists());
        assert!(ponte_responder_em(&p, "a1-b2", "de novo").is_err(), "resposta sem pedido em curso é recusada");
        assert!(ponte_responder_em(&p, "../fora", "x").is_err());
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn acesso_so_e_respondido_se_o_pedido_existe_e_agir_nunca_vai_sem_ler() {
        let p = pasta("acesso");
        assert!(acesso_responder_em(&p, "naoexiste", true, true).is_err(), "ninguém cria acesso sem pedido");
        std::fs::write(p.join("Ab_9-x.auth.json"), r#"{"id":"Ab_9-x","cliente":"Claude","visto":"K3QP"}"#).unwrap();
        let l = ponte_ler_em(&p); assert_eq!(l["acessos"][0]["visto"], "K3QP");
        assert_eq!(ponte_ler_em(&p)["acessos"].as_array().unwrap().len(), 1, "o pedido de acesso fica até ser respondido");
        acesso_responder_em(&p, "Ab_9-x", true, false).unwrap();
        let ok: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p.join("Ab_9-x.authok.json")).unwrap()).unwrap();
        assert_eq!(ok["ok"], true); assert_eq!(ok["escopos"], serde_json::json!(["starfork.ler"]));
        assert!(!p.join("Ab_9-x.auth.json").exists());
        std::fs::write(p.join("c.auth.json"), "{}").unwrap(); acesso_responder_em(&p, "c", true, true).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(p.join("c.authok.json")).unwrap()).unwrap()["escopos"], serde_json::json!(["starfork.ler", "starfork.agir"]));
        std::fs::write(p.join("d.auth.json"), "{}").unwrap(); acesso_responder_em(&p, "d", false, true).unwrap();
        let nao: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p.join("d.authok.json")).unwrap()).unwrap();
        assert_eq!(nao["ok"], false); assert_eq!(nao["escopos"], serde_json::json!([]));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn status_conta_acessos_chamadas_e_casos_ruins_sem_expor_token() {
        let d = pasta("status");
        std::fs::write(d.join("estado.json"), r#"{"clientes":{},"acessos":[{"escopos":["starfork.ler"],"token":"hash1","criado":1},{"escopos":["starfork.ler","starfork.agir"],"token":"hash2","criado":2}]}"#).unwrap();
        std::fs::write(d.join("chamadas.jsonl"), "{}\n{}\n{}\n").unwrap(); std::fs::write(d.join("casos-ruins.jsonl"), "{}\n").unwrap();
        let s = status_em(&d, true);
        assert_eq!(s["chamadas"], 3); assert_eq!(s["ruins"], 1); assert_eq!(s["acessos"].as_array().unwrap().len(), 2);
        assert_eq!(s["acessos"][0]["agir"], false); assert_eq!(s["acessos"][1]["agir"], true);
        assert!(!s.to_string().contains("hash1"), "o status nunca devolve token nem o hash dele");
        assert_eq!(s["endereco"], "http://127.0.0.1:47600/mcp");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn o_servidor_embutido_escuta_so_no_proprio_mac() {
        assert!(CONECTOR_MCP_JS.contains(r#"server.listen(porta, "127.0.0.1""#));
        assert!(!CONECTOR_MCP_JS.contains("0.0.0.0"));
    }
}
