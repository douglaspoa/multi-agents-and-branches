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

#[cfg(test)]
mod tests {
    use super::*;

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
