// ATUALIZAÇÃO DO APP — achar versão nova, baixar, conferir assinatura e trocar o app instalado.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Instalação de DESENVOLVIMENTO (CARDUME_CLI apontando pro fonte, ou a marca
/// dev-source.json que o deploy-local.sh grava no .app)? O updater se esconde nela —
/// atualizar por cima destruiria o ambiente do Douglas — e "Publicar release" aparece.
#[tauri::command(async)]
pub(crate) fn is_dev_install() -> bool {
    release::dev_source().is_some()
}

/// Destino do update: instala no lugar, exceto o rename único Constellation.app →
/// Starfork.app (quando o zip traz Starfork.app e esse irmão ainda não existe).
/// Bundle id igual → dados e permissões seguem.
pub(crate) fn update_dest(cur_app: &std::path::Path, new_app: &std::path::Path) -> PathBuf {
    let name = |p: &std::path::Path| p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string());
    let sib = cur_app.with_file_name("Starfork.app");
    if name(cur_app).as_deref() == Some("Constellation.app")
        && name(new_app).as_deref() == Some("Starfork.app")
        && !sib.exists()
    {
        return sib;
    }
    cur_app.to_path_buf()
}

#[tauri::command(async)]
pub(crate) fn update_manifest_public() -> String {
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--max-time", "15", "--max-filesize", "65536", UPD_PUB_MANIFEST]);
    match output_timeout(c, 20) {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => String::new(),
    }
}

/// Auto-update estilo Claude: baixa o zip (URL assinada), troca o .app em
/// disco e relança. curl/ditto não aplicam quarantine → abre sem Gatekeeper.
#[tauri::command(async)]
pub(crate) fn apply_update(url: String) -> Result<(), String> {
    // E8: o pacote do canal é um .app zipado (ditto/cp -R) — só serve no Mac
    if !cfg!(target_os = "macos") {
        return Err("a atualização automática só existe no Mac por enquanto — baixe a versão nova em starfork.com.br".to_string());
    }
    if !url.starts_with("https://") {
        return Err("url inválida".to_string());
    }
    let tmp = std::env::temp_dir().join("constellation-update");
    let zip = update_download(&tmp, &url)?;
    let new_app = update_extract(&tmp, &zip)?;
    update_swap_relaunch(&tmp, &new_app)
}

/// baixa o zip pra uma pasta limpa (com teto de tempo: rede pendurada não trava o "atualizar" pra sempre)
pub(crate) fn update_download(tmp: &Path, url: &str) -> Result<PathBuf, String> {
    let _ = std::fs::remove_dir_all(tmp);
    std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let zip = tmp.join("update.zip");
    let dl = Command::new("curl").args(["-fsSL", "--max-time", "900", "-o"]).arg(&zip).arg(url).output().map_err(|e| e.to_string())?;
    if !dl.status.success() {
        return Err(format!("download falhou: {}", String::from_utf8_lossy(&dl.stderr)));
    }
    Ok(zip)
}

/// descompacta e acha o .app extraído
pub(crate) fn update_extract(tmp: &Path, zip: &Path) -> Result<PathBuf, String> {
    let ux = Command::new("ditto").args(["-xk"]).arg(zip).arg(tmp).output().map_err(|e| e.to_string())?;
    if !ux.status.success() {
        return Err(format!("descompactação falhou: {}", String::from_utf8_lossy(&ux.stderr)));
    }
    std::fs::read_dir(tmp).map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().map(|x| x == "app").unwrap_or(false))
        .ok_or_else(|| "zip sem .app dentro".to_string())
}

/// bundle em execução: Contents/MacOS/exe → sobe 3
pub(crate) fn update_current_app() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cur_app = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent())
        .ok_or("não achei o bundle atual")?.to_path_buf();
    if cur_app.extension().map(|x| x != "app").unwrap_or(true) {
        return Err("instalação não-bundle — atualize manualmente".to_string());
    }
    Ok(cur_app)
}

/// troca o .app em disco (com rollback) e relança
pub(crate) fn update_swap_relaunch(tmp: &Path, new_app: &Path) -> Result<(), String> {
    let cur_app = update_current_app()?;
    let dest = update_dest(&cur_app, new_app);
    let backup = cur_app.with_extension("app.old");
    let _ = std::fs::remove_dir_all(&backup);
    std::fs::rename(&cur_app, &backup).map_err(|e| format!("não consegui mover o app atual: {e}"))?;
    let cp = Command::new("cp").arg("-R").arg(new_app).arg(&dest).output().map_err(|e| e.to_string())?;
    if !cp.status.success() {
        if dest != cur_app { let _ = std::fs::remove_dir_all(&dest); }
        let _ = std::fs::rename(&backup, &cur_app); // rollback
        return Err(format!("cópia falhou: {}", String::from_utf8_lossy(&cp.stderr)));
    }
    let _ = std::fs::remove_dir_all(&backup);
    let _ = std::fs::remove_dir_all(tmp);
    if dest != cur_app {
        // caminho novo: registra no LaunchServices (best-effort, igual ao deploy-local.sh)
        let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
            .arg("-f").arg(&dest).output();
    }
    // relança a versão nova e sai
    let _ = Command::new("open").arg("-n").arg(&dest).spawn();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(600));
        std::process::exit(0);
    });
    Ok(())
}

/// TeamIdentifier de um bundle assinado (`codesign -dv` escreve no stderr). None = sem assinatura / "not set".
pub(crate) fn codesign_team(app: &Path) -> Option<String> {
    let o = Command::new("codesign").arg("-dv").arg(app).output().ok()?;
    team_from_codesign(&String::from_utf8_lossy(&o.stderr))
}
pub(crate) fn team_from_codesign(txt: &str) -> Option<String> {
    txt.lines().find_map(|l| l.trim().strip_prefix("TeamIdentifier="))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && t != "not set")
}
/// as checagens do zip público, em ordem: tamanho igual ao do manifesto (corrida manifesto × zip), assinatura válida e o
/// MESMO time do app que está rodando (lido do próprio bundle, nunca fixo no código)
pub(crate) fn update_pub_size(zip_len: u64, size: u64) -> Result<(), String> {
    if size == 0 || zip_len != size { return Err(format!("tamanho do zip ({zip_len}) diferente do manifesto ({size})")); }
    Ok(())
}
pub(crate) fn update_pub_check(zip_len: u64, size: u64, sig_ok: bool, team_new: Option<&str>, team_cur: Option<&str>) -> Result<(), String> {
    update_pub_size(zip_len, size)?;
    if !sig_ok { return Err("codesign --verify falhou no .app baixado".into()); }
    match (team_new, team_cur) {
        (Some(a), Some(b)) if a == b => Ok(()),
        (a, b) => Err(format!("time da assinatura não confere (baixado {:?} × atual {:?})", a, b)),
    }
}

/// Atualização do canal PÚBLICO (sem conta). Qualquer checagem que falhar: aborta EM SILÊNCIO (Ok(false)) e registra no
/// log — nada é trocado. Ok(true) = trocou e vai relançar.
#[tauri::command(async)]
pub(crate) fn apply_update_public(size: u64) -> Result<bool, String> {
    if !cfg!(target_os = "macos") { return Ok(false); }
    let tmp = std::env::temp_dir().join("constellation-update-pub");
    let abort = |why: String| -> Result<bool, String> {
        web_log(format!("[atualização pública] abortada: {why}"));
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("constellation-update-pub"));
        Ok(false)
    };
    let zip = match update_download(&tmp, UPD_PUB_ZIP) { Ok(z) => z, Err(e) => return abort(e) };
    let zip_len = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    if let Err(e) = update_pub_size(zip_len, size) { return abort(e); } // antes de descompactar: corrida manifesto × zip
    let new_app = match update_extract(&tmp, &zip) { Ok(a) => a, Err(e) => return abort(e) };
    let cur_app = match update_current_app() { Ok(a) => a, Err(e) => return abort(e) };
    let sig_ok = Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new_app).output().map(|o| o.status.success()).unwrap_or(false);
    let (tn, tc) = (codesign_team(&new_app), codesign_team(&cur_app));
    if let Err(e) = update_pub_check(zip_len, size, sig_ok, tn.as_deref(), tc.as_deref()) { return abort(e); }
    match update_swap_relaunch(&tmp, &new_app) { Ok(()) => Ok(true), Err(e) => abort(e) }
}
