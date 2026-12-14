// REVISÃO DE ARQUIVOS DA TAREFA — abrir, editar e salvar os arquivos que a tarefa mexeu; diff por arquivo.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

// ---------- revisão de arquivos da tarefa (abrir/editar/salvar) ----------
/// Tarefa que não está no state.sqlite do projeto ATIVO (apagada, de outro projeto, só na nuvem).
/// Estado legítimo: listas (arquivos/commits) devolvem vazio; o resto usa esta frase (o front não reporta).
pub(crate) const TASK_GONE: &str = "esta tarefa não está neste projeto (foi apagada ou pertence a outro projeto)";
/// Worktree já removida (merge/limpeza). Mandar mensagem na tarefa a recria (ensureTaskWorktree).
pub(crate) const WT_GONE: &str = "a cópia de trabalho desta tarefa não existe mais (já foi limpa) — mande uma mensagem na conversa da tarefa pra retomá-la e ela é recriada";
pub(crate) fn task_query_err(e: rusqlite::Error) -> String {
    if matches!(e, rusqlite::Error::QueryReturnedNoRows) { TASK_GONE.to_string() } else { e.to_string() }
}
pub(crate) fn task_wt_base(state: &State<AppState>, task_id: &str) -> Result<(PathBuf, String), String> {
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let conn = open(&path)?;
    conn.query_row("SELECT worktree, base FROM task WHERE id=?1", params![task_id], |r| {
        Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, String>(1)?))
    })
    .map_err(task_query_err)
}
/// A pasta da tarefa ainda é uma worktree DE VERDADE? Existir não basta (14/12, caso real): depois do merge o git
/// tira a worktree, mas sobra a CASCA no disco (`.cardume/`, `.claude/`, um `.git/` só com `info/`). O git rodado ali
/// sobe pro repo de cima (na base) e devolve diff VAZIO — "117 arquivos" na etapa e "Nenhum arquivo mudou ainda"
/// na tela. Worktree viva tem `.git` ARQUIVO (worktree ligada) ou `.git/HEAD` (repo). Fonte única da pergunta.
pub(crate) fn wt_viva(wt: &Path) -> bool {
    if wt.as_os_str().is_empty() || !wt.is_dir() { return false; }
    let g = wt.join(".git");
    g.is_file() || g.join("HEAD").is_file()
}
/// Ponto de comparação REAL da tarefa: merge-base entre a base e o HEAD da
/// worktree, preferindo origin/<base>. Sem isso, se o agente mergear
/// origin/main na branch (ou a main local estiver defasada), o diff contra a
/// base local mostra TODOS os arquivos do merge como se fossem da tarefa.
pub(crate) fn merge_base_ref(dir: &PathBuf, base: &str, tip: &str) -> String {
    let clean = base.trim_start_matches("origin/");
    // Ponto de bifurcação da branch. PREFERE origin/<base>: é a referência estável.
    //  - tarefa EM ANDAMENTO (branch ainda não mergeada): merge-base = o fork real,
    //    então o diff mostra só o que a tarefa mexeu, mesmo que o main tenha avançado.
    //  - tarefa JÁ MERGEADA (HEAD == origin/base): merge-base = HEAD → diff rastreado
    //    vazio (correto: nada pendente; o trabalho novo aparece como untracked em task_files).
    // NUNCA cai no <base> LOCAL quando o origin resolve: a main local costuma estar
    // defasada e arrasta dezenas de arquivos do avanço do main como se fossem da tarefa.
    // As DUAS bases contam: fica o merge-base MAIS PERTO do HEAD (o mais novo). A main local defasada (171 commits
    // atrás, caso real) não arrasta o avanço da main; e um origin não buscado não esconde um merge feito localmente.
    let mbs: Vec<String> = [format!("origin/{clean}"), clean.to_string()].iter().filter_map(|cand| {
        let o = Command::new("git").arg("-C").arg(dir).args(["merge-base", cand, tip]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        (o.status.success() && !s.is_empty()).then_some(s)
    }).collect();
    match mbs.as_slice() {
        [] => base.to_string(),
        [one] => one.clone(),
        [a, b, ..] => {
            if a == b { return a.clone(); }
            // a é ancestral de b → b é o mais novo
            let a_old = Command::new("git").arg("-C").arg(dir).args(["merge-base", "--is-ancestor", a, b]).status().map(|s| s.success()).unwrap_or(false);
            if a_old { b.clone() } else { a.clone() }
        }
    }
}

/// Tamanho de uma tarefa integrada = o do PR no GitHub (gh `additions/deletions/changedFiles`). Só grava com números
/// de verdade (PR sem arquivos = resposta incompleta — não zera o que havia).
pub(crate) fn diffstat_from_pr(conn: &Connection, task_id: &str, v: &serde_json::Value) {
    let (add, del, files) = (v["additions"].as_i64().unwrap_or(0), v["deletions"].as_i64().unwrap_or(0), v["changedFiles"].as_i64().unwrap_or(0));
    if files <= 0 { return; }
    let _ = conn.execute(
        "INSERT INTO diffstat (task_id, files, additions, deletions, updated_at) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(task_id) DO UPDATE SET files=excluded.files, additions=excluded.additions, deletions=excluded.deletions, updated_at=excluded.updated_at",
        params![task_id, files, add, del, now_ms()],
    );
}
pub(crate) fn task_diff_base(wt: &PathBuf, base: &str) -> String {
    merge_base_ref(wt, base, "HEAD")
}

/// Worktree já limpa (tarefa mergeada/encerrada): de onde ler o código dela — cache do patch, branch, merge commit
/// na base ou `gh pr diff` (ver task_code.rs). None = nada achado (o front segue mostrando vazio, como antes).
pub(crate) fn task_code_src(state: &State<AppState>, task_id: &str, base: &str) -> Option<(PathBuf, task_code::Fonte)> {
    let repo = repo_of(state).ok()?;
    let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let (branch, spec): (String, String) = open(&db).ok()?
        .query_row("SELECT branch, spec_json FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()?;
    let spec: serde_json::Value = serde_json::from_str(&spec).unwrap_or_default();
    let f = task_code::resolver(&repo, task_id, base, &branch, &spec, true)?;
    Some((repo, f))
}
/// Entregável copiado pro repo no merge: `.cardume/artifacts/<rel>` da worktree → `<repo>/.cardume/artifacts/<tarefa>/<rel>`.
pub(crate) fn task_artifact_in_repo(state: &State<AppState>, task_id: &str, path: &str) -> Option<PathBuf> {
    let rel = path.strip_prefix(".cardume/artifacts/")?;
    Some(repo_of(state).ok()?.join(".cardume").join("artifacts").join(task_id).join(rel)).filter(|p| p.is_file())
}
/// Diff de UM arquivo da tarefa (worktree viva ou versão integrada) — fonte única de `file_diff` e `ai_file_why`.
pub(crate) fn task_file_diff_text(state: &State<AppState>, task_id: &str, path: &str) -> Result<String, String> {
    let (wt, base) = task_wt_base(state, task_id)?;
    let as_added = |content: String| -> String { content.lines().map(|l| format!("+{l}\n")).collect() };
    if !wt_viva(&wt) {
        if let Some(p) = task_artifact_in_repo(state, task_id, path) {
            return Ok(std::fs::read_to_string(p).map(as_added).unwrap_or_default());
        }
        return Ok(task_code_src(state, task_id, &base).map(|(repo, f)| task_code::diff_arquivo(&repo, &f, path)).unwrap_or_default());
    }
    let base = task_diff_base(&wt, &base);
    let out = Command::new("git")
        .arg("-C").arg(&wt)
        .args(["diff", "--unified=3", &base, "--", path])
        .output()
        .map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    // arquivo NOVO (untracked) não aparece no diff → mostra o conteúdo como adição
    if text.trim().is_empty() {
        if let Ok(content) = std::fs::read_to_string(wt.join(path)) { text = as_added(content); }
    }
    Ok(text)
}

pub(crate) fn safe_rel(path: &str) -> Result<(), String> {
    if path.starts_with('/') || path.contains("..") {
        return Err("caminho inválido".to_string());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskFile {
    pub(crate) path: String,
    pub(crate) add: i64,
    pub(crate) del: i64,
    /// só sem worktree: de onde veio ("cache" | "branch" | "merge" | "gh") — o front pode dizer "versão integrada"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<&'static str>,
}

/// Artefatos de texto editáveis de uma pasta → `.cardume/artifacts/<rel>` (imagem abre pela aba Entregas).
pub(crate) fn walk_artifacts(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<TaskFile>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_artifacts(&p, root, out);
            } else {
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
                if ["html", "htm", "md", "txt", "json", "csv", "svg", "yaml", "yml"].contains(&ext.as_str()) {
                    if let Ok(rel) = p.strip_prefix(root) {
                        out.push(TaskFile { add: 0, del: 0, path: format!(".cardume/artifacts/{}", rel.to_string_lossy()), source: None });
                    }
                }
            }
        }
    }
}

/// Sem worktree (mergeada/limpa): arquivos da versão integrada (task_code) + entregáveis copiados pro repo
/// (`<repo>/.cardume/artifacts/<tarefa>/`). Antes: lista vazia — "volto na tarefa e não vejo o código".
pub(crate) fn task_files_integrated(state: &State<AppState>, task_id: &str, base: &str) -> Vec<TaskFile> {
    let mut files: Vec<TaskFile> = match task_code_src(state, task_id, base) {
        Some((repo, f)) => {
            let src = f.origem();
            task_code::arquivos(&repo, &f).into_iter().map(|(path, add, del)| TaskFile { path, add, del, source: Some(src) }).collect()
        }
        None => vec![],
    };
    if let Ok(repo) = repo_of(state) {
        let art = repo.join(".cardume").join("artifacts").join(task_id);
        if art.is_dir() { walk_artifacts(&art, &art, &mut files); }
    }
    files
}

/// Arquivos alterados pela tarefa (git diff base...HEAD na worktree).
#[tauri::command(async)]
pub(crate) fn task_files(state: State<AppState>, task_id: String) -> Result<Vec<TaskFile>, String> {
    // tarefa de outro projeto/apagada ou worktree já limpa (merge): nada a listar — vazio, sem erro
    let (wt, base) = match task_wt_base(&state, &task_id) {
        Ok(v) => v,
        Err(e) if e == TASK_GONE => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    if !wt_viva(&wt) { return Ok(task_files_integrated(&state, &task_id, &base)); }
    // diff da ÁRVORE DE TRABALHO vs base (inclui alterações NÃO-commitadas) —
    // assim os arquivos aparecem ao vivo enquanto o agente edita, antes do commit.
    let base = task_diff_base(&wt, &base);
    let out = Command::new("git")
        .arg("-C").arg(&wt)
        .args(["diff", "--numstat", &base])
        .output()
        .map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 3 {
            seen.insert(p[2].to_string());
            files.push(TaskFile { add: p[0].parse().unwrap_or(0), del: p[1].parse().unwrap_or(0), path: p[2].to_string(), source: None });
        }
    }
    // Arquivos NOVOS ainda não commitados (untracked) — para tarefas de design/criação
    // o deliverable é justamente o arquivo novo, e `git diff` NÃO lista untracked.
    // Sem isto, a árvore fica vazia mesmo com o agente tendo criado arquivos.
    if let Ok(o) = Command::new("git").arg("-C").arg(&wt)
        .args(["ls-files", "--others", "--exclude-standard"]).output() {
        for rel in String::from_utf8_lossy(&o.stdout).lines() {
            let rel = rel.trim();
            if rel.is_empty() || seen.contains(rel) { continue; }
            // conta linhas como adições (arquivo de texto); binário conta 0.
            let add = std::fs::read(wt.join(rel)).ok()
                .filter(|b| !b.contains(&0))
                .map(|b| b.iter().filter(|&&c| c == b'\n').count() as i64
                        + if b.last().map(|&c| c != b'\n').unwrap_or(false) { 1 } else { 0 })
                .unwrap_or(0);
            seen.insert(rel.to_string());
            files.push(TaskFile { add, del: 0, path: rel.to_string(), source: None });
        }
    }
    // Artefatos da worktree: .cardume/ é git-excluded e NUNCA aparece no diff —
    // sem isso, tarefa de design (que só escreve artefatos) mostra árvore vazia.
    // Só arquivos de texto editáveis (imagem abre pela aba Entregas).
    let art_dir = wt.join(".cardume").join("artifacts");
    if art_dir.is_dir() {
        walk_artifacts(&art_dir, &art_dir, &mut files);
    }
    // Anexos/referências da tarefa (mockup do design, specs) — também editáveis.
    let refs_dir = wt.join(".cardume").join("refs");
    if refs_dir.is_dir() {
        let before = files.len();
        walk_artifacts(&refs_dir, &refs_dir, &mut files);
        for f in files.iter_mut().skip(before) {
            f.path = f.path.replace(".cardume/artifacts/", ".cardume/refs/");
        }
    }
    Ok(files)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileContent {
    pub(crate) content: String,
    pub(crate) added_lines: Vec<i64>,
}

/// Conteúdo atual do arquivo na worktree + as linhas ADICIONADAS pela tarefa
/// (pra destacar no revisor).
#[tauri::command(async)]
pub(crate) fn read_file(state: State<AppState>, task_id: String, path: String) -> Result<FileContent, String> {
    safe_rel(&path)?;
    let (wt, base) = task_wt_base(&state, &task_id)?;
    if !wt_viva(&wt) {
        // worktree limpa (tarefa mergeada/encerrada): entregável copiado pro repo → versão integrada da tarefa
        // (cache/branch/merge commit, com as linhas adicionadas destacadas) → por fim branch/base no repo
        if let Some(p) = task_artifact_in_repo(&state, &task_id, &path) {
            return std::fs::read_to_string(p).map(|content| FileContent { content, added_lines: vec![] }).map_err(|e| e.to_string());
        }
        if let Some((repo, f)) = task_code_src(&state, &task_id, &base) {
            let diff = task_code::diff_arquivo(&repo, &f, &path);
            if let Some(content) = task_code::conteudo(&repo, &f, &path) {
                return Ok(FileContent { content, added_lines: task_code::linhas_adicionadas(&diff) });
            }
        }
        let repo = active_repo(&state)?;
        let branch: String = open(&state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?)?
            .query_row("SELECT branch FROM task WHERE id=?1", params![task_id], |r| r.get(0))
            .unwrap_or_default();
        let clean = base.trim_start_matches("origin/").to_string();
        for rev in [branch, format!("origin/{clean}"), clean] {
            if rev.is_empty() { continue; }
            if let Ok(o) = Command::new("git").arg("-C").arg(&repo).args(["show", &format!("{rev}:{path}")]).output() {
                if o.status.success() {
                    return Ok(FileContent { content: String::from_utf8_lossy(&o.stdout).to_string(), added_lines: vec![] });
                }
            }
        }
        return Err(WT_GONE.into());
    }
    let content = std::fs::read_to_string(wt.join(&path)).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("o arquivo {path} não existe mais nesta cópia da tarefa (foi apagado ou renomeado)") } else { e.to_string() }
    })?;
    // linhas novas (do diff unified=0): parse dos hunks @@ -a,b +c,d @@
    let mut added: Vec<i64> = Vec::new();
    let base = task_diff_base(&wt, &base);
    if let Ok(out) = Command::new("git").arg("-C").arg(&wt).args(["diff", "--unified=0", &base, "--", &path]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("@@") {
                // formato: @@ -a,b +c,d @@
                if let Some(plus) = rest.split('+').nth(1) {
                    let seg = plus.split('@').next().unwrap_or("").trim();
                    let mut it = seg.split(',');
                    let start: i64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                    let count: i64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(1);
                    for l in start..start + count.max(if count == 0 { 0 } else { count }) {
                        if count > 0 {
                            added.push(l);
                        }
                    }
                }
            }
        }
    }
    Ok(FileContent { content, added_lines: added })
}

/// Diff unificado de UM arquivo da tarefa (tela de Revisão do redesign):
/// git diff base -- path na worktree, com contexto de 3 linhas.
#[tauri::command(async)]
pub(crate) fn file_diff(state: State<AppState>, task_id: String, path: String) -> Result<String, String> {
    safe_rel(&path)?;
    // sem worktree (mergeada): versão integrada — ver task_file_diff_text
    Ok(task_file_diff_text(&state, &task_id, &path)?.chars().take(200_000).collect())
}

/// "Por que este arquivo": explicação REAL do que mudou neste arquivo (funções, libs, por quê),
/// gerada pela IA a partir do diff — em vez de repetir o objetivo da tarefa. Cache por
/// (tarefa, arquivo, hash do diff) em .cardume/why/, então cada versão do diff paga uma vez.
#[tauri::command(async)]
pub(crate) fn ai_file_why(state: State<AppState>, task_id: String, path: String) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    safe_rel(&path)?;
    let repo = repo_of(&state)?;
    // mesmo diff da Revisão (worktree viva ou versão integrada da tarefa mergeada)
    let diff = task_file_diff_text(&state, &task_id, &path)?;
    if diff.trim().is_empty() { return Ok(String::new()); }
    let (objective, title): (String, String) = {
        let db = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
        let conn = open(&db)?;
        conn.query_row("SELECT objective, title FROM task WHERE id=?1", params![task_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?
    };
    // o bloco de contexto do orquestrador não é "objetivo" — fica fora do prompt e da tela
    let objective = objective.split("[PLANO DO ORQUESTRADOR").next().unwrap_or("").trim().to_string();
    let mut hp = std::collections::hash_map::DefaultHasher::new(); path.hash(&mut hp);
    let mut hd = std::collections::hash_map::DefaultHasher::new(); diff.hash(&mut hd);
    let key = format!("{:016x}-{:016x}", hp.finish(), hd.finish());
    let dir = repo.join(".cardume").join("why").join(&task_id);
    let _ = std::fs::create_dir_all(&dir);
    let cache = dir.join(format!("{key}.md"));
    if let Ok(md) = std::fs::read_to_string(&cache) { if !md.trim().is_empty() { return Ok(md); } }
    let diff_cut: String = diff.chars().take(60_000).collect();
    let prompt = format!(
        "Você explica, para o dono do produto, O QUE FOI FEITO NESTE ARQUIVO e POR QUÊ, a partir do diff abaixo. Responda em português, SOMENTE em Markdown curto, sem título, com esta estrutura:\n\
         **O que mudou** — 3 a 7 bullets concretos: cada função/classe/método criado ou alterado (pelo nome), o que cada um faz, bibliotecas/módulos novos usados, mudanças de assinatura/comportamento.\n\
         **Por quê** — 1 a 2 frases ligando as mudanças ao objetivo da tarefa.\n\
         **Atenção** — (só se houver) riscos, TODOs ou pontos que merecem revisão.\n\
         PROIBIDO repetir o objetivo da tarefa, falar do 'plano' ou generalizar ('foram feitas melhorias'). Cite nomes reais do diff.\n\n\
         Tarefa: {title}\nObjetivo: {objective}\nArquivo: {path}\n\nDIFF:\n```\n{diff_cut}\n```",
    );
    let md = ai_once::ai_once_as("relatorios", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: Some("claude-sonnet-5"), claude_extra: &[], cwd: None, secs: 600 })?;
    let _ = std::fs::write(&cache, &md);
    Ok(md)
}

/// Apaga a explicação em cache de um arquivo (botão ↻ "gerar de novo").
#[tauri::command(async)]
pub(crate) fn ai_file_why_reset(state: State<AppState>, task_id: String, path: String) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    safe_rel(&path)?;
    let repo = repo_of(&state)?;
    let mut hp = std::collections::hash_map::DefaultHasher::new(); path.hash(&mut hp);
    let prefix = format!("{:016x}-", hp.finish());
    if let Ok(rd) = std::fs::read_dir(repo.join(".cardume").join("why").join(&task_id)) {
        for e in rd.flatten() { if e.file_name().to_string_lossy().starts_with(&prefix) { let _ = std::fs::remove_file(e.path()); } }
    }
    Ok(())
}

/// Renomeia a branch de uma tarefa existente (git branch -m) + atualiza o DB.
#[tauri::command(async)]
pub(crate) fn rename_branch(state: State<AppState>, task_id: String, name: String) -> Result<String, String> {
    let clean: String = name.trim().replace(' ', "-").chars().filter(|c| c.is_ascii_alphanumeric() || "/_.-".contains(*c)).collect();
    if clean.is_empty() || clean.contains("..") || clean.starts_with('/') || clean.ends_with('/') {
        return Err("nome de branch inválido".to_string());
    }
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let out = Command::new("git").arg("-C").arg(&wt).args(["branch", "-m", &clean]).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("git branch -m: {}", String::from_utf8_lossy(&out.stderr)));
    }
    // trava solta ANTES do bloco: guarda temporária num `if let` vive até o fim do bloco (deadlock se o bloco chama repo_of)
    let db_path_now = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(path) = db_path_now {
        if let Ok(conn) = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE) {
            let _ = conn.busy_timeout(std::time::Duration::from_millis(8000));
            let _ = conn.execute("UPDATE task SET branch=?1 WHERE id=?2", params![clean, task_id]);
        }
    }
    Ok(clean)
}

/// Frente 2: "dispensar" um achado da guarda de segurança — grava a entrada ASSINADA (HMAC com a chave local
/// ~/.cardume/guard.key, que só o app usa) no .cardume/guard-ignore.json da worktree e rastreia o arquivo à força
/// (`.cardume/` está no exclude) pra ele ir junto na branch. Em revisão de PR de outra pessoa (kind "review") NÃO
/// rastreia: a dispensa fica só local.
#[tauri::command(async)]
pub(crate) fn guard_dismiss(state: State<AppState>, task_id: String, fingerprint: String, motivo: String, por: String, em: String) -> Result<(), String> {
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    if !wt_viva(&wt) {
        return Err("a worktree desta tarefa não existe mais".into());
    }
    let rel = guard_sign::dismiss(&wt, std::path::Path::new(&home_dir_s()), &fingerprint, &motivo, &por, &em)?;
    let path = state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("repo não definido")?;
    let kind: String = open(&path)
        .ok()
        .and_then(|c| c.query_row("SELECT spec_json FROM task WHERE id=?1", params![task_id], |r| r.get::<_, String>(0)).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(|k| k.to_string()))
        .unwrap_or_default();
    if kind != "review" {
        let _ = Command::new("git").arg("-C").arg(&wt).args(["add", "-f", rel]).output();
    }
    Ok(())
}

/// Salva o arquivo editado na worktree.
#[tauri::command(async)]
pub(crate) fn write_file(state: State<AppState>, task_id: String, path: String, content: String) -> Result<(), String> {
    safe_rel(&path)?;
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let full = wt.join(&path);
    if let Some(dir) = full.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&full, content).map_err(|e| e.to_string())?;
    Ok(())
}

/// Abre um documento de referência (.cardume/refs/) — imagem/PDF como dataURL,
/// md/txt como texto.
#[tauri::command(async)]
pub(crate) fn read_ref(state: State<AppState>, task_id: String, name: String) -> Result<ArtifactContent, String> {
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("nome inválido".to_string());
    }
    let (wt, _base) = task_wt_base(&state, &task_id)?;
    let path = wt.join(".cardume").join("refs").join(&name);
    if !path.is_file() {
        return Err("referência não encontrada".to_string());
    }
    let l = name.to_lowercase();
    let img = ["png", "jpg", "jpeg", "gif", "webp", "svg"].iter().any(|e| l.ends_with(&format!(".{e}")));
    if img || l.ends_with(".pdf") {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let mime = if l.ends_with(".pdf") {
            "application/pdf"
        } else if l.ends_with(".png") {
            "image/png"
        } else if l.ends_with(".jpg") || l.ends_with(".jpeg") {
            "image/jpeg"
        } else if l.ends_with(".gif") {
            "image/gif"
        } else if l.ends_with(".webp") {
            "image/webp"
        } else if l.ends_with(".svg") {
            "image/svg+xml"
        } else {
            "application/octet-stream"
        };
        Ok(ArtifactContent {
            kind: if l.ends_with(".pdf") { "pdf".to_string() } else { "image".to_string() },
            text: None,
            data_url: Some(format!("data:{};base64,{}", mime, base64_encode(&bytes))),
        })
    } else {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        Ok(ArtifactContent { kind: "doc".to_string(), text: Some(text), data_url: None })
    }
}

#[cfg(test)]
mod wt_viva_tests {
    use super::*;
    /// Caso real (14/12): tarefa mesclada, worktree tirada do git, casca no disco → a tela dizia "nenhum arquivo mudou".
    #[test]
    fn casca_de_worktree_nao_conta_como_viva() {
        let d = std::env::temp_dir().join(format!("sf-wtviva-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let g = |dir: &Path, a: &[&str]| assert!(Command::new("git").arg("-C").arg(dir).args(a).output().unwrap().status.success(), "git {a:?}");
        g(&repo, &["init", "-q", "-b", "main"]);
        g(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "base"]);
        assert!(wt_viva(&repo), "repo comum é vivo");
        let wt = repo.join(".cardume").join("worktrees").join("t1");
        g(&repo, &["worktree", "add", "-q", "-b", "feat/t1", wt.to_str().unwrap()]);
        assert!(wt_viva(&wt), "worktree ligada é viva");
        g(&repo, &["worktree", "remove", "--force", wt.to_str().unwrap()]);
        // a casca que sobra: pastas do app e um .git/ só com info/
        std::fs::create_dir_all(wt.join(".git").join("info")).unwrap();
        std::fs::create_dir_all(wt.join(".cardume").join("term")).unwrap();
        std::fs::create_dir_all(wt.join(".claude")).unwrap();
        assert!(wt.is_dir() && !wt_viva(&wt), "casca existe no disco mas não é worktree");
        assert!(!wt_viva(Path::new("")) && !wt_viva(&d.join("nao-existe")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
