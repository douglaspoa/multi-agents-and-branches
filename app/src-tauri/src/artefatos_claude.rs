//! ARTEFATOS DO CLAUDE (21/12, pedido do dono): os agentes publicam páginas no claude.ai (`claude.ai/artifact/<id>`)
//! e deixam o link na conversa. O Starfork acha esses links nas falas das tarefas e abre cada um numa aba do próprio
//! app (aba Navegador, com a conta do Claude guardada — ver `navexterno::perfil_guardado`).
//! Aqui fica só o que é puro (achar o link num texto); a leitura do banco está em `lib.rs` (`artefatos_claude_listar`). Não confundir com `artefatos.rs` (os arquivos que a tarefa entrega).

/// Um artefato achado num texto: endereço normalizado, id e o nome do link em markdown (`[nome](endereço)`), se houver.
#[derive(Debug, Clone, PartialEq)]
pub struct Achado { pub url: String, pub id: String, pub titulo: String }

const PREFIXOS: [&str; 2] = ["https://claude.ai/", "https://www.claude.ai/"];
const CAMINHOS: [&str; 3] = ["public/artifacts/", "artifacts/", "artifact/"];

fn id_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '-' || c == '_' }

/// Nome do link quando o endereço veio como `[nome](https://…)`: o texto entre o último `[` e o `](` colado no link.
fn titulo_md(antes: &str) -> String {
    let Some(sem) = antes.strip_suffix("](") else { return String::new() };
    let Some(i) = sem.rfind('[') else { return String::new() };
    let t = sem[i + 1..].trim();
    if t.is_empty() || t.contains('\n') || t.starts_with("http") { return String::new(); }
    t.chars().take(120).collect()
}

/// Todos os artefatos do Claude citados em `texto`, na ordem em que aparecem, sem repetir. Puro (testado).
pub fn extrair(texto: &str) -> Vec<Achado> {
    let mut out: Vec<Achado> = Vec::new();
    for pre in PREFIXOS {
        let mut de = 0usize;
        while let Some(p) = texto[de..].find(pre) {
            let ini = de + p;
            let resto = &texto[ini + pre.len()..];
            de = ini + pre.len();
            let Some(cam) = CAMINHOS.iter().find(|c| resto.starts_with(**c)) else { continue };
            let id: String = resto[cam.len()..].chars().take_while(|c| id_char(*c)).take(80).collect();
            if id.len() < 6 { continue; }
            let url = format!("https://claude.ai/{cam}{id}");
            let titulo = titulo_md(&texto[..ini]);
            match out.iter_mut().find(|a| a.url == url) {
                Some(a) => { if a.titulo.is_empty() { a.titulo = titulo; } }
                None => out.push(Achado { url, id, titulo }),
            }
        }
    }
    out
}

// ---------------------------------------------------------------- onde o link mora de verdade
// No terminal (o jeito padrão de trabalhar) a fala do agente NÃO vai pro banco do app: o link do artefato fica no
// histórico do Claude Code (`~/.claude/projects/<pasta>/*.jsonl`) e nos arquivos que a tarefa entrega. Sem ler
// esses dois lugares, a tarefa publicava e o app dizia "nenhum artefato".

/// Marca que o agente escreve em `como-foi-feito.md` quando publica o resumo padrão como página do Claude.
pub const MARCA_RESUMO: &str = "artefato deste resumo";

/// Um artefato achado nos arquivos/histórico de uma tarefa. `resumo` = é a página do resumo padrão.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonte { pub achado: Achado, pub ts_ms: i64, pub resumo: bool }

/// A pasta do histórico do Claude Code pra um caminho de projeto: tudo que não é letra/número vira `-`.
pub fn pasta_historico(caminho: &str) -> String {
    caminho.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Uma linha do histórico: o registro `frame-link` (traz o nome da página) ou o retorno "Published … at <link>"
/// da ferramenta de publicar. Link só citado no meio de um texto lido NÃO conta (não foi esta tarefa que publicou).
pub fn do_historico(linha: &str) -> Option<Achado> {
    if !linha.contains("claude.ai/") { return None; }
    if linha.contains("\"frame-link\"") {
        let v: serde_json::Value = serde_json::from_str(linha).ok()?;
        if v["type"] != "frame-link" { return None; }
        let mut a = extrair(v["frameUrl"].as_str()?).into_iter().next()?;
        a.titulo = v["title"].as_str().unwrap_or("").trim().chars().take(120).collect();
        return Some(a);
    }
    if !linha.contains("tool_result") || !linha.contains("Published ") { return None; }
    let v: serde_json::Value = serde_json::from_str(linha).ok()?;
    for b in v["message"]["content"].as_array()? {
        if b["type"] != "tool_result" { continue; }
        let textos: Vec<&str> = match &b["content"] {
            serde_json::Value::String(t) => vec![t.as_str()],
            serde_json::Value::Array(l) => l.iter().filter_map(|x| x["text"].as_str()).collect(),
            _ => vec![],
        };
        for t in textos {
            if !t.trim_start().starts_with("Published ") { continue; }
            if let Some(a) = extrair(t).into_iter().next() { return Some(Achado { titulo: String::new(), ..a }); }
        }
    }
    None
}

/// Os artefatos citados num arquivo de texto da tarefa; o da linha com a marca do resumo vem marcado.
pub fn do_arquivo(texto: &str) -> Vec<(Achado, bool)> {
    let mut out: Vec<(Achado, bool)> = Vec::new();
    for linha in texto.lines() {
        if !linha.contains("claude.ai/") { continue; }
        let marca = linha.to_lowercase().contains(MARCA_RESUMO);
        for a in extrair(linha) {
            match out.iter_mut().find(|(b, _)| b.url == a.url) {
                Some((b, r)) => { *r = *r || marca; if b.titulo.is_empty() { b.titulo = a.titulo; } }
                None => out.push((a, marca)),
            }
        }
    }
    out
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

type Guardado = (i64, u64, Vec<Achado>);
fn cache() -> &'static std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Guardado>> {
    static C: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Guardado>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

/// Os artefatos publicados num arquivo de histórico. Guarda o resultado enquanto o arquivo não muda (são arquivos
/// grandes e a lista é pedida a cada minuto).
fn do_arquivo_historico(p: &std::path::Path, m: &std::fs::Metadata) -> Vec<Achado> {
    use std::io::BufRead;
    let chave = (mtime_ms(m), m.len());
    if let Some((t, n, v)) = cache().lock().unwrap_or_else(|e| e.into_inner()).get(p) { if (*t, *n) == chave { return v.clone(); } }
    let mut out: Vec<Achado> = Vec::new();
    if let Ok(f) = std::fs::File::open(p) {
        for linha in std::io::BufReader::new(f).split(b'\n').map_while(Result::ok) {
            let Ok(l) = std::str::from_utf8(&linha) else { continue };
            if let Some(a) = do_historico(l) {
                match out.iter_mut().find(|b| b.url == a.url) {
                    Some(b) => { if b.titulo.is_empty() { b.titulo = a.titulo; } }
                    None => out.push(a),
                }
            }
        }
    }
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    if c.len() > 2000 { c.clear(); }
    c.insert(p.to_path_buf(), (chave.0, chave.1, out.clone()));
    out
}

/// Tudo que UMA tarefa publicou no Claude: os arquivos de texto que ela entregou (`.cardume/artifacts`) e o
/// histórico das conversas do Claude Code naquela worktree. Só leitura; pasta que não existe = lista vazia.
pub fn da_tarefa(worktree: &std::path::Path, home: &std::path::Path) -> Vec<Fonte> {
    let mut out: Vec<Fonte> = Vec::new();
    let mut junta = |a: Achado, ts_ms: i64, resumo: bool| match out.iter_mut().find(|f| f.achado.url == a.url) {
        Some(f) => { f.resumo = f.resumo || resumo; f.ts_ms = f.ts_ms.max(ts_ms); if f.achado.titulo.is_empty() { f.achado.titulo = a.titulo; } }
        None => out.push(Fonte { achado: a, ts_ms, resumo }),
    };
    // 1) o histórico primeiro: é quem sabe o nome da página
    let pasta = home.join(".claude").join("projects").join(pasta_historico(&worktree.to_string_lossy()));
    let mut hist: Vec<(std::path::PathBuf, std::fs::Metadata)> = std::fs::read_dir(&pasta).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().map_or(false, |x| x == "jsonl"))
        .filter_map(|e| e.metadata().ok().map(|m| (e.path(), m)))
        .filter(|(_, m)| m.is_file() && m.len() <= 300 * 1024 * 1024)
        .collect();
    hist.sort_by_key(|(_, m)| std::cmp::Reverse(mtime_ms(m)));
    for (p, m) in hist.iter().take(12) {
        for a in do_arquivo_historico(p, m) { junta(a, mtime_ms(m), false); }
    }
    // 2) os arquivos de texto da tarefa (o resumo padrão cita o link dele com a marca)
    let arts = worktree.join(".cardume").join("artifacts");
    for e in std::fs::read_dir(&arts).into_iter().flatten().flatten() {
        let p = e.path();
        if !p.extension().and_then(|x| x.to_str()).map_or(false, |x| matches!(x.to_ascii_lowercase().as_str(), "md" | "txt")) { continue; }
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() || m.len() > 512 * 1024 { continue; }
        let Ok(t) = std::fs::read_to_string(&p) else { continue };
        for (a, marca) in do_arquivo(&t) { junta(a, mtime_ms(&m), marca); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasta_do_historico_troca_tudo_que_nao_e_letra_ou_numero() {
        assert_eq!(pasta_historico("/Users/ana/Meus projetos/loja/.cardume/worktrees/tela-pedidos"), "-Users-ana-Meus-projetos-loja--cardume-worktrees-tela-pedidos");
    }

    #[test]
    fn historico_so_conta_o_que_a_tarefa_publicou() {
        let frame = r#"{"type":"frame-link","sessionId":"s1","frameUrl":"https://claude.ai/artifact/AbCdEf123456","title":"Pedidos — resumo","artifactCount":1}"#;
        assert_eq!(do_historico(frame), Some(Achado { url: "https://claude.ai/artifact/AbCdEf123456".into(), id: "AbCdEf123456".into(), titulo: "Pedidos — resumo".into() }));
        let publicado = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"Published /w/x.html at https://claude.ai/artifact/ZzYyXx987654 (Version 1)"}]}}"#;
        assert_eq!(do_historico(publicado).map(|a| a.id), Some("ZzYyXx987654".into()));
        let em_lista = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"Published /w/y.html at https://claude.ai/artifact/QqWwEe112233"}]}]}}"#;
        assert_eq!(do_historico(em_lista).map(|a| a.id), Some("QqWwEe112233".into()));
        let so_citado = r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"o README cita https://claude.ai/artifact/NaoFoiEsta0001 como exemplo"}]}}"#;
        assert_eq!(do_historico(so_citado), None);
        let sem_link = r#"{"type":"frame-link","sessionId":"s1","artifactCount":1}"#;
        assert_eq!(do_historico(sem_link), None);
        assert_eq!(do_historico("linha quebrada https://claude.ai/artifact/AbCdEf123456 \"frame-link\""), None);
    }

    #[test]
    fn arquivo_marca_o_artefato_do_resumo() {
        let t = "Artefato deste resumo: https://claude.ai/artifact/Resumo000001\n\n## O que foi feito\nPágina das respostas: [Respostas](https://claude.ai/artifact/Respostas0002)\n";
        let l = do_arquivo(t);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].0.id.as_str(), l[0].1), ("Resumo000001", true));
        assert_eq!((l[1].0.id.as_str(), l[1].1, l[1].0.titulo.as_str()), ("Respostas0002", false, "Respostas"));
    }

    #[test]
    fn tarefa_junta_historico_e_arquivos() {
        let base = std::env::temp_dir().join(format!("sf-artcl-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let wt = base.join("loja").join(".cardume").join("worktrees").join("tela-pedidos");
        let home = base.join("casa");
        std::fs::create_dir_all(wt.join(".cardume").join("artifacts")).unwrap();
        assert!(da_tarefa(&wt, &home).is_empty(), "sem histórico e sem arquivos");
        let hist = home.join(".claude").join("projects").join(pasta_historico(&wt.to_string_lossy()));
        std::fs::create_dir_all(&hist).unwrap();
        std::fs::write(hist.join("s1.jsonl"), "{\"type\":\"user\"}\n{\"type\":\"frame-link\",\"frameUrl\":\"https://claude.ai/artifact/Respostas0002\",\"title\":\"Respostas do pedido\"}\n").unwrap();
        std::fs::write(wt.join(".cardume").join("artifacts").join("como-foi-feito.md"), "Artefato deste resumo: https://claude.ai/artifact/Resumo000001\nVeja também https://claude.ai/artifact/Respostas0002\n").unwrap();
        std::fs::write(wt.join(".cardume").join("artifacts").join("pagina.html"), "<a href=\"https://claude.ai/artifact/DeOutroLugar01\">x</a>").unwrap();
        let l = da_tarefa(&wt, &home);
        assert_eq!(l.len(), 2, "{l:?}");
        let resp = l.iter().find(|f| f.achado.id == "Respostas0002").unwrap();
        assert_eq!((resp.achado.titulo.as_str(), resp.resumo), ("Respostas do pedido", false));
        let res = l.iter().find(|f| f.achado.id == "Resumo000001").unwrap();
        assert!(res.resumo && res.ts_ms > 0);
        assert_eq!(da_tarefa(&wt, &home).len(), 2, "segunda leitura (do que ficou guardado) dá o mesmo");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn acha_link_solto_e_em_markdown() {
        let t = "Publiquei o estudo: https://claude.ai/artifact/1r4LB3VTwNj9VPtxqJJqJE.\nResumo em [Plano de testes](https://claude.ai/artifact/JGEiLWtaqeeoqm3B9RLruS) e pronto.";
        let a = extrair(t);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0], Achado { url: "https://claude.ai/artifact/1r4LB3VTwNj9VPtxqJJqJE".into(), id: "1r4LB3VTwNj9VPtxqJJqJE".into(), titulo: String::new() });
        assert_eq!(a[1].titulo, "Plano de testes");
    }

    #[test]
    fn aceita_publico_e_para_no_fim_do_id() {
        let a = extrair(r#"{"text":"veja https://www.claude.ai/public/artifacts/8bcbf6ea-c9c0-487e-b2a8-2c9131a2b6bd\n fim"}"#);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].url, "https://claude.ai/public/artifacts/8bcbf6ea-c9c0-487e-b2a8-2c9131a2b6bd");
    }

    #[test]
    fn nao_repete_e_ignora_o_que_nao_e_artefato() {
        let t = "https://claude.ai/artifact/abcdef123 de novo https://claude.ai/artifact/abcdef123 · https://claude.ai/chat/abcdef123 · https://claude.ai/artifact/abc · https://evil.example/claude.ai/artifact/zzzzzzzz · http://claude.ai/artifact/semtls000";
        let a = extrair(t);
        assert_eq!(a.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["abcdef123"]);
    }

    #[test]
    fn titulo_do_markdown_so_quando_colado_no_link() {
        assert_eq!(extrair("[um] texto (https://claude.ai/artifact/abcdef123)")[0].titulo, "");
        assert_eq!(extrair("[https://claude.ai/artifact/abcdef123](https://claude.ai/artifact/abcdef123)")[0].titulo, "");
        assert_eq!(extrair("depois [Relatório\nquebrado](https://claude.ai/artifact/abcdef123)")[0].titulo, "");
    }
}
