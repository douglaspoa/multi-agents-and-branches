// PAINEL DE PROGRESSO (15/12, 77-meu-projetos.js) — "quando vários agentes trabalham fico perdido: o que estão
// fazendo, quanto falta, sem previsão nem ideia de progresso". Lê, de CADA projeto desta máquina (só leitura, como o
// list_all_tasks), o que dá pra saber de verdade de cada tarefa aberta: os minutos em que ela teve atividade, a última
// ação do agente, a previsão salva, se a IA está trabalhando agora e quantas perguntas esperam a pessoa. E, por projeto,
// quanto as tarefas JÁ ENTREGUES levaram (a mediana vira a previsão de quem não tem uma salva). Nada é inventado aqui:
// o que não existe vai zerado e a tela diz "sem previsão".
use super::*;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PainelTask {
    pub(crate) repo: String,
    pub(crate) proj: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) status: String,
    pub(crate) stage: String,
    pub(crate) agent: String,
    pub(crate) flag: Option<String>,
    pub(crate) branch: String,
    pub(crate) pr_url: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) finished_at: i64,
    /// minutos (distintos) em que a tarefa teve atividade registrada — o "trabalho de verdade", sem a espera
    pub(crate) mins: i64,
    pub(crate) last_text: String,
    pub(crate) last_type: String,
    pub(crate) last_ts: i64,
    /// previsão salva ao criar a tarefa (minutos; 0 = não tem)
    pub(crate) est_min: f64,
    pub(crate) est_lo: f64,
    pub(crate) est_hi: f64,
    /// a IA está trabalhando AGORA (terminal entre o pedido e a resposta, ou processo do motor vivo)
    pub(crate) busy: bool,
    /// tem terminal aberto pela tarefa (linha em term_session) — busy=false aqui = a IA está livre, esperando pedido
    pub(crate) term: bool,
    /// por onde já passou: 0 nada · 1 teve atividade · 2 editou arquivo · 3 rodou comando DEPOIS de editar (conferindo)
    pub(crate) fase: i64,
    pub(crate) asks: i64,
    pub(crate) reqs: i64,
    /// mediana dos minutos das tarefas já entregues do projeto (0 = menos de 3 entregues) e quantas entraram na conta
    pub(crate) proj_med: f64,
    /// a faixa do costume: 1º e 3º quartil dos mesmos minutos (0 sem histórico). A tela mostra a faixa, não um número só:
    /// medido em entregas reais, a mediana sozinha erra mais de 50% em metade dos casos.
    pub(crate) proj_lo: f64,
    pub(crate) proj_hi: f64,
    pub(crate) proj_n: i64,
    /// os sub-agentes que a sessão de terminal desta tarefa disparou (só tarefa aberta; os 60 mais recentes)
    pub(crate) agentes: Vec<PainelAgente>,
}

/// Um sub-agente disparado pela IA do terminal (ferramenta Agent do Claude Code). A fonte é o que o próprio Claude Code
/// grava: `<sessão>/subagents/agent-<id>.jsonl` (a conversa dele, uma linha por passo) + `.meta.json` (descrição e tipo).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PainelAgente {
    pub(crate) id: String,
    pub(crate) desc: String,
    pub(crate) tipo: String,
    /// ms: 1º passo · último sinal · fim (0 = ainda não terminou)
    pub(crate) start: i64,
    pub(crate) last: i64,
    pub(crate) end: i64,
    /// chamadas de ferramenta até agora
    pub(crate) steps: i64,
    /// o que ele está fazendo (a última ferramenta, em português)
    pub(crate) doing: String,
    /// a 1ª linha da última fala dele (terminado: o resumo do que entregou)
    pub(crate) said: String,
    pub(crate) done: bool,
}

/// mediana de uma lista (0.0 se vazia). Pura.
pub(crate) fn painel_mediana(v: &mut [i64]) -> f64 {
    if v.is_empty() { return 0.0; }
    v.sort_unstable();
    let n = v.len();
    if n % 2 == 1 { v[n / 2] as f64 } else { (v[n / 2 - 1] + v[n / 2]) as f64 / 2.0 }
}
/// (1º quartil, 3º quartil) de uma lista JÁ ORDENADA, pelo vizinho mais próximo. Pura.
pub(crate) fn painel_quartis(v: &[i64]) -> (f64, f64) {
    if v.is_empty() { return (0.0, 0.0); }
    let n = (v.len() - 1) as f64;
    (v[(n * 0.25).round() as usize] as f64, v[(n * 0.75).round() as usize] as f64)
}
/// (min, minLo, minHi) da previsão salva — tolera JSON antigo, sem faixa, ou quebrado. Pura.
pub(crate) fn painel_previsao(json: &str) -> (f64, f64, f64) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return (0.0, 0.0, 0.0) };
    let t = &v["total"];
    let m = t["min"].as_f64().unwrap_or(0.0).max(0.0);
    if m <= 0.0 { return (0.0, 0.0, 0.0); }
    (m, t["minLo"].as_f64().filter(|x| *x > 0.0).unwrap_or(m * 0.7), t["minHi"].as_f64().filter(|x| *x > 0.0).unwrap_or(m * 1.5))
}
/// Por onde a tarefa já passou, pelos eventos gravados: 1 teve atividade · 2 editou arquivo · 3 rodou comando depois da 1ª edição.
pub(crate) fn painel_fase(conn: &Connection, task_id: &str, mins: i64) -> i64 {
    let e0: Option<i64> = conn.query_row("SELECT MIN(id) FROM event WHERE task_id=?1 AND type IN ('edit','write')", params![task_id], |r| r.get(0)).unwrap_or(None);
    let Some(e0) = e0 else { return if mins > 0 { 1 } else { 0 } };
    let rodou: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM event WHERE task_id=?1 AND type='bash' AND id>?2)", params![task_id, e0], |r| r.get(0)).unwrap_or(false);
    if rodou { 3 } else { 2 }
}
fn painel_tem_tabela(conn: &Connection, nome: &str) -> bool {
    conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1", params![nome], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}

/// As tarefas de UM projeto pro painel: as abertas e as encerradas nos últimos `dias` dias (a tela mostra 7; a sequência usa 30). Best-effort por coluna/tabela
/// (banco de versão antiga não tem estimate/term_session/closed_at): o que falta vem zerado.
pub(crate) fn painel_do_projeto(conn: &Connection, repo: &str, proj: &str, agora: i64, dias: i64, cfg: Option<&Path>) -> Vec<PainelTask> {
    let tem_closed = task_has_col_raw(conn, "closed_at");
    let tem_busy_pid = task_has_col_raw(conn, "busy_pid");
    let (tem_est, tem_term, tem_pend) = (painel_tem_tabela(conn, "estimate"), painel_tem_tabela(conn, "term_session"), painel_tem_tabela(conn, "pending"));
    // quanto as entregues levaram: os minutos com atividade das últimas 40 integradas/feitas (cancelada não conta)
    let mut hist: Vec<i64> = conn
        .prepare("SELECT (SELECT COUNT(DISTINCT e.ts/60000) FROM event e WHERE e.task_id=task.id) FROM task WHERE status IN ('merged','done') ORDER BY created_at DESC LIMIT 40")
        .and_then(|mut s| s.query_map([], |r| r.get::<_, i64>(0)).map(|it| it.flatten().filter(|m| *m >= 2).collect::<Vec<i64>>()))
        .unwrap_or_default();
    let proj_n = hist.len() as i64;
    let proj_med = if proj_n >= 3 { painel_mediana(&mut hist) } else { 0.0 };
    let (proj_lo, proj_hi) = if proj_n >= 3 { painel_quartis(&hist) } else { (0.0, 0.0) }; // hist já saiu ordenado da mediana
    let sql = format!(
        "SELECT id,title,status,COALESCE(stage,''),COALESCE(agent,''),flag,COALESCE(branch,''),created_at,{fin},{spec},COALESCE(json_array_length(json_extract(spec_json,'$.requirements')),0) FROM task ORDER BY created_at",
        fin = finished_at_sql(tem_closed), spec = ALL_TASK_SPEC_SQL
    );
    let Ok(mut st) = conn.prepare(&sql) else { return Vec::new() };
    let rows = st.query_map([], |r| {
        let (_kind, pr_url) = all_task_spec_norm(r.get::<_, Option<String>>(9).unwrap_or(None), r.get::<_, Option<String>>(10).unwrap_or(None));
        Ok(PainelTask {
            repo: repo.to_string(), proj: proj.to_string(),
            id: r.get(0)?, title: r.get(1)?, status: r.get(2)?, stage: r.get(3)?, agent: r.get(4)?,
            flag: r.get::<_, Option<String>>(5)?.filter(|s| !s.is_empty()),
            branch: r.get(6)?, pr_url,
            created_at: r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            finished_at: r.get::<_, Option<i64>>(8).unwrap_or(None).unwrap_or(0),
            reqs: r.get::<_, Option<i64>>(11).unwrap_or(None).unwrap_or(0),
            proj_med, proj_n, proj_lo, proj_hi,
            ..Default::default()
        })
    });
    let Ok(rows) = rows else { return Vec::new() };
    let mut out: Vec<PainelTask> = Vec::new();
    for mut t in rows.flatten() {
        let fim = matches!(t.status.as_str(), "merged" | "done" | "cancelled") || t.flag.as_deref() == Some("closed");
        if t.status == "draft" { continue; } // rascunho ainda não é trabalho de ninguém
        if fim && (t.finished_at <= 0 || agora - t.finished_at > dias * 86_400_000) { continue; }
        t.mins = conn.query_row("SELECT COUNT(DISTINCT ts/60000) FROM event WHERE task_id=?1", params![t.id], |r| r.get(0)).unwrap_or(0);
        if let Ok((tx, ty, ts)) = conn.query_row("SELECT text,type,ts FROM event WHERE task_id=?1 ORDER BY id DESC LIMIT 1", params![t.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))) {
            t.last_text = tx.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect(); t.last_type = ty; t.last_ts = ts;
        }
        if !fim {
            if tem_est { if let Ok(j) = conn.query_row("SELECT json FROM estimate WHERE task_id=?1", params![t.id], |r| r.get::<_, String>(0)) { let (m, lo, hi) = painel_previsao(&j); t.est_min = m; t.est_lo = lo; t.est_hi = hi; } }
            // ocupada = o terminal está entre o pedido e a resposta E o processo dele ainda existe (app que caiu deixa busy=1 pra trás)
            if tem_term {
                if let Ok((b, pid)) = conn.query_row("SELECT COALESCE(busy,0), pid FROM term_session WHERE task_id=?1", params![t.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1).unwrap_or(None)))) {
                    let vivo = pid.map(|p| p > 0 && pid_alive(p as i32)).unwrap_or(true);
                    t.term = vivo;
                    t.busy = b == 1 && vivo;
                }
            }
            if !t.busy && tem_busy_pid { t.busy = conn.query_row("SELECT busy_pid FROM task WHERE id=?1", params![t.id], |r| r.get::<_, Option<i64>>(0)).ok().flatten().map(|p| p > 0 && pid_alive(p as i32)).unwrap_or(false); }
            t.fase = painel_fase(conn, &t.id, t.mins);
            // os sub-agentes só de quem está rodando (achar a sessão custa leitura de pasta: não vale pra fila nem pra revisão)
            if t.busy || matches!(t.status.as_str(), "running" | "thinking") { if let Some(cfg) = cfg { t.agentes = painel_agentes_da_tarefa(conn, cfg, &t.id, 60); } }
            if tem_pend { t.asks = conn.query_row("SELECT COUNT(*) FROM pending WHERE task_id=?1 AND COALESCE(status,'open')='open'", params![t.id], |r| r.get(0)).unwrap_or(0); }
        }
        out.push(t);
    }
    out
}

/// O que o agente está fazendo, em português: edição pelo arquivo, ferramenta de conector pelo nome curto, o resto pela
/// mesma frase do planner (tool_line). Pura.
pub(crate) fn painel_passo(name: &str, input: &serde_json::Value) -> String {
    let n = name.to_ascii_lowercase();
    let arq = || {
        let p = input.get("file_path").or_else(|| input.get("notebook_path")).or_else(|| input.get("path")).and_then(|v| v.as_str()).unwrap_or("");
        p.rsplit('/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")
    };
    if n == "edit" || n == "multiedit" || n == "notebookedit" { return format!("editando {}", arq()); }
    if n == "write" { return format!("escrevendo {}", arq()); }
    if n == "todowrite" { return "organizando o plano".into(); }
    if let Some(r) = n.strip_prefix("mcp__") { return format!("usando {}", r.rsplit("__").next().unwrap_or(r).replace('_', " ")); }
    tool_line(name, input)
}

/// A conversa de UM sub-agente (.jsonl) + o .meta.json dele → o resumo. `mtime` (ms) é o último sinal quando a última
/// linha não tem horário. Terminou = a última linha legível é uma fala dele que fecha o turno (stop_reason end_turn).
/// Linha ilegível é pulada (o arquivo pode estar sendo escrito agora). Pura.
pub(crate) fn painel_agente_de(id: &str, texto: &str, meta: &str, mtime: i64) -> PainelAgente {
    let m: serde_json::Value = serde_json::from_str(meta).unwrap_or(serde_json::Value::Null);
    let limpa = |t: &str, n: usize| -> String { let t = t.split_whitespace().collect::<Vec<_>>().join(" "); if t.chars().count() > n { format!("{}…", t.chars().take(n).collect::<String>()) } else { t } };
    let mut a = PainelAgente { id: id.to_string(), desc: limpa(m["description"].as_str().unwrap_or(""), 90), tipo: limpa(m["agentType"].as_str().unwrap_or(""), 40), ..Default::default() };
    let mut fim = false;
    for line in texto.lines() {
        if line.len() < 2 { continue; }
        let Ok(o) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let ts = o.get("timestamp").and_then(|v| v.as_str()).and_then(term_hist::chrono_ms).unwrap_or(0);
        if ts > 0 { if a.start == 0 { a.start = ts; } a.last = a.last.max(ts); }
        let ty = o.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if ty != "assistant" && ty != "user" { continue; }
        fim = false;
        if ty != "assistant" { continue; }
        let msg = &o["message"];
        for x in msg["content"].as_array().into_iter().flatten() {
            match x["type"].as_str() {
                Some("tool_use") => { a.steps += 1; a.doing = limpa(&painel_passo(x["name"].as_str().unwrap_or("?"), &x["input"]), 110); }
                Some("text") => { if let Some(l) = x["text"].as_str().unwrap_or("").lines().map(|l| l.trim().trim_start_matches(['#', '*', '-', ' '])).find(|l| !l.is_empty()) { a.said = limpa(l, 160); } }
                _ => {}
            }
        }
        if msg["stop_reason"].as_str() == Some("end_turn") { fim = true; if ts > 0 { a.end = ts; } }
    }
    if a.last == 0 { a.last = mtime; }
    if a.start == 0 { a.start = a.last; }
    a.done = fim;
    if fim { if a.end == 0 { a.end = a.last; } } else { a.end = 0; }
    a
}

/// (mtime, tamanho) → resumo já lido: agente terminado não muda mais, e o que está rodando só relê quando o arquivo cresce.
static PAINEL_AG_CACHE: std::sync::OnceLock<Mutex<HashMap<PathBuf, (i64, u64, PainelAgente)>>> = std::sync::OnceLock::new();

/// Os sub-agentes de uma sessão: a pasta `subagents` ao lado do transcript. Os `max` mais recentes, do mais antigo pro
/// mais novo. Pasta que não existe = sessão sem sub-agente (lista vazia).
pub(crate) fn painel_agentes_da_sessao(transcript: &Path, max: usize) -> Vec<PainelAgente> {
    let dir = transcript.with_extension("").join("subagents");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<PainelAgente> = Vec::new();
    for f in rd.flatten() {
        let p = f.path();
        let nome = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let Some(id) = nome.strip_prefix("agent-").and_then(|r| r.strip_suffix(".jsonl")) else { continue };
        let Ok(md) = f.metadata() else { continue };
        let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
        let cache = PAINEL_AG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some((m, l, a)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&p) { if *m == mtime && *l == md.len() { out.push(a.clone()); continue; } }
        if md.len() > 64 * 1024 * 1024 { continue; } // conversa absurda: não trava o painel lendo
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let meta = std::fs::read_to_string(dir.join(format!("agent-{id}.meta.json"))).unwrap_or_default();
        let a = painel_agente_de(id, &String::from_utf8_lossy(&bytes), &meta, mtime);
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.len() > 4000 { c.clear(); }
        c.insert(p, (mtime, md.len(), a.clone()));
        out.push(a);
    }
    out.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    if out.len() > max { out.drain(..out.len() - max); }
    out
}

/// Os sub-agentes de uma TAREFA: a sessão da tarefa e a do terminal (mesma precedência do histórico), sem repetir.
pub(crate) fn painel_agentes_da_tarefa(conn: &Connection, cfg: &Path, task_id: &str, max: usize) -> Vec<PainelAgente> {
    let wt: String = conn.query_row("SELECT COALESCE(worktree,'') FROM task WHERE id=?1", params![task_id], |r| r.get(0)).unwrap_or_default();
    let mut sids: Vec<String> = Vec::new();
    if task_has_col_raw(conn, "session_id") { if let Ok(Some(s)) = conn.query_row("SELECT session_id FROM task WHERE id=?1", params![task_id], |r| r.get::<_, Option<String>>(0)) { sids.push(s); } }
    if painel_tem_tabela(conn, "term_session") { if let Ok(Some(s)) = conn.query_row("SELECT session_id FROM term_session WHERE task_id=?1", params![task_id], |r| r.get::<_, Option<String>>(0)) { sids.push(s); } }
    let mut out: Vec<PainelAgente> = Vec::new();
    let mut vistos: Vec<String> = Vec::new();
    for sid in sids.into_iter().filter(|s| !s.is_empty()) {
        if vistos.contains(&sid) { continue; }
        vistos.push(sid.clone());
        if let Some(tr) = term_hist::find_transcript(cfg, &wt, &sid) { for a in painel_agentes_da_sessao(&tr, max) { if !out.iter().any(|x| x.id == a.id) { out.push(a); } } }
    }
    out.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    if out.len() > max { out.drain(..out.len() - max); }
    out
}

/// Os sub-agentes da tarefa aberta (a faixa "Agentes" do terminal). `repo` vazio = o projeto ativo.
#[tauri::command(async)]
pub(crate) fn painel_agentes(state: State<AppState>, task_id: String, repo: Option<String>) -> Result<Vec<PainelAgente>, String> {
    let db = match repo.filter(|r| !r.is_empty()) {
        Some(r) => PathBuf::from(r).join(".cardume").join("state.sqlite"),
        None => state.db.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("sem projeto aberto")?,
    };
    let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
    let Some(cfg) = term_hist::claude_config_dir() else { return Ok(Vec::new()) };
    Ok(painel_agentes_da_tarefa(&conn, &cfg, &task_id, 60))
}

/// O painel inteiro: todos os projetos visíveis pra conta da vez. Projeto ilegível é só pulado.
#[tauri::command(async)]
pub(crate) fn painel_progresso() -> Vec<PainelTask> {
    let agora = now_ms();
    let cfg = term_hist::claude_config_dir();
    let mut out: Vec<PainelTask> = Vec::new();
    for p in visible_project_list() {
        let name = PathBuf::from(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
        let db = PathBuf::from(&p).join(".cardume").join("state.sqlite");
        let Ok(conn) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI) else { continue };
        let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));
        out.extend(painel_do_projeto(&conn, &p, &name, agora, 30, cfg.as_deref())); // 30 dias de entregas: a sequência de dias precisa do histórico
    }
    out
}

#[cfg(test)]
mod painel_tests {
    use super::*;
    fn banco() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("
          CREATE TABLE task (id TEXT PRIMARY KEY, title TEXT NOT NULL, status TEXT NOT NULL, stage TEXT, agent TEXT, flag TEXT, branch TEXT, created_at INTEGER, closed_at INTEGER, spec_json TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE event (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, agent TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL, type TEXT NOT NULL, text TEXT NOT NULL);
          CREATE TABLE estimate (task_id TEXT PRIMARY KEY, json TEXT NOT NULL, created_at INTEGER NOT NULL);
          CREATE TABLE term_session (task_id TEXT PRIMARY KEY, busy INTEGER NOT NULL DEFAULT 0, pid INTEGER, session_id TEXT);
          CREATE TABLE pending (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'open');
        ").unwrap();
        c
    }
    fn ev(c: &Connection, id: &str, minutos: &[i64]) { for m in minutos { c.execute("INSERT INTO event(task_id,ts,type,text) VALUES(?1,?2,'bash',?3)", params![id, m * 60_000, format!("rodou   o teste {m}")]).unwrap(); } }
    const DIA: i64 = 86_400_000;

    #[test]
    fn mediana_e_previsao_toleram_o_que_falta() {
        assert_eq!(painel_mediana(&mut []), 0.0);
        assert_eq!(painel_mediana(&mut [9, 1, 5]), 5.0);
        assert_eq!(painel_mediana(&mut [10, 2, 4, 6]), 5.0);
        assert_eq!(painel_quartis(&[]), (0.0, 0.0));
        assert_eq!(painel_quartis(&[4, 6, 9]), (6.0, 9.0));
        assert_eq!(painel_quartis(&[2, 4, 6, 8, 10, 12, 14, 16, 18]), (6.0, 14.0));
        assert_eq!(painel_previsao(r#"{"total":{"min":51,"minLo":35.7,"minHi":76.5}}"#), (51.0, 35.7, 76.5));
        assert_eq!(painel_previsao(r#"{"total":{"min":40}}"#), (40.0, 28.0, 60.0));
        assert_eq!(painel_previsao("quebrado"), (0.0, 0.0, 0.0));
        assert_eq!(painel_previsao(r#"{"total":{"min":0}}"#), (0.0, 0.0, 0.0));
    }

    #[test]
    fn painel_traz_as_abertas_com_o_que_da_pra_saber_e_a_mediana_das_entregues() {
        let c = banco(); let agora = 100 * DIA;
        for (i, mins) in [vec![1, 2, 3, 4], vec![1, 2, 3, 4, 5, 6], vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]].iter().enumerate() {
            let id = format!("feita{i}");
            c.execute("INSERT INTO task(id,title,status,created_at,closed_at) VALUES(?1,'Feita','merged',1,?2)", params![id, agora - 30 * DIA]).unwrap(); ev(&c, &id, mins);
        }
        c.execute("INSERT INTO task(id,title,status,stage,agent,branch,created_at,spec_json) VALUES('viva','Ajustar o frete','running','builder','Vega','feat/frete',5,'{\"requirements\":[\"a\",\"b\",\"c\"],\"prUrl\":\"\"}')", []).unwrap();
        ev(&c, "viva", &[10, 10, 11, 15]); // 3 minutos distintos
        c.execute("INSERT INTO estimate VALUES('viva','{\"total\":{\"min\":20,\"minLo\":14,\"minHi\":30}}',1)", []).unwrap();
        c.execute("INSERT INTO term_session(task_id,busy) VALUES('viva',1)", []).unwrap();
        c.execute("INSERT INTO pending(task_id) VALUES('viva')", []).unwrap();
        c.execute("INSERT INTO pending(task_id,status) VALUES('viva','answered')", []).unwrap(); // respondida não conta
        c.execute("INSERT INTO task(id,title,status,created_at) VALUES('rasc','Rascunho','draft',6)", []).unwrap();
        c.execute("INSERT INTO task(id,title,status,created_at,closed_at) VALUES('ontem','Entregue ontem','merged',7,?1)", params![agora - DIA]).unwrap();
        let l = painel_do_projeto(&c, "/proj/loja", "loja", agora, 7, None);
        assert_eq!(l.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["viva", "ontem"], "antigas e rascunho ficam de fora");
        let v = &l[0];
        assert_eq!((v.mins, v.reqs, v.asks, v.busy, v.term), (3, 3, 1, true, true));
        assert_eq!(v.fase, 1, "só rodou comando: teve atividade, não editou");
        c.execute("INSERT INTO event(task_id,ts,type,text) VALUES('viva',960000,'edit','editou o frete')", []).unwrap();
        assert_eq!(painel_fase(&c, "viva", 4), 2);
        c.execute("INSERT INTO event(task_id,ts,type,text) VALUES('viva',1020000,'bash','npm test')", []).unwrap();
        assert_eq!(painel_fase(&c, "viva", 5), 3, "rodou comando depois de editar = conferindo");
        assert_eq!(painel_fase(&c, "rasc", 0), 0);
        assert_eq!((v.est_min, v.est_lo, v.est_hi), (20.0, 14.0, 30.0));
        assert_eq!((v.last_text.as_str(), v.last_type.as_str(), v.last_ts), ("rodou o teste 15", "bash", 15 * 60_000));
        assert_eq!((v.proj_med, v.proj_n, v.proj.as_str(), v.repo.as_str()), (6.0, 3, "loja", "/proj/loja"));
        assert_eq!((l[1].est_min, l[1].busy), (0.0, false));
    }

    const META: &str = r#"{"agentType":"Explore","description":"Mapear as telas de frete","toolUseId":"tu1","spawnDepth":1}"#;
    fn conversa(fim: bool) -> String {
        let mut l = vec![
            r#"{"type":"user","isSidechain":true,"timestamp":"2026-12-15T10:00:00.000Z","message":{"role":"user","content":"Mapeie as telas"}}"#.to_string(),
            r#"{"type":"assistant","isSidechain":true,"timestamp":"2026-12-15T10:00:05.000Z","message":{"stop_reason":"tool_use","content":[{"type":"text","text":"Vou procurar."},{"type":"tool_use","id":"a","name":"Grep","input":{"pattern":"frete"}}]}}"#.to_string(),
            r#"{"type":"user","isSidechain":true,"timestamp":"2026-12-15T10:00:06.000Z","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"3 arquivos"}]}}"#.to_string(),
            "{linha pela metade".to_string(),
            r#"{"type":"assistant","isSidechain":true,"timestamp":"2026-12-15T10:01:30.000Z","message":{"stop_reason":"tool_use","content":[{"type":"tool_use","id":"b","name":"Edit","input":{"file_path":"/r/wt/src/loja/frete.ts"}}]}}"#.to_string(),
        ];
        if fim {
            l.push(r#"{"type":"user","isSidechain":true,"timestamp":"2026-12-15T10:01:31.000Z","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"ok"}]}}"#.to_string());
            l.push(r###"{"type":"assistant","isSidechain":true,"timestamp":"2026-12-15T10:02:00.000Z","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"## Resultado\n\nSão 3 telas de frete."}]}}"###.to_string());
        }
        l.join("\n")
    }

    #[test]
    fn agente_rodando_e_terminado_saem_do_que_o_claude_code_grava() {
        let t0 = term_hist::chrono_ms("2026-12-15T10:00:00.000Z").unwrap();
        let r = painel_agente_de("ab12", &conversa(false), META, 0);
        assert_eq!((r.id.as_str(), r.desc.as_str(), r.tipo.as_str()), ("ab12", "Mapear as telas de frete", "Explore"));
        assert_eq!((r.start, r.last, r.end, r.steps, r.done), (t0, t0 + 90_000, 0, 2, false));
        assert_eq!(r.doing, "editando loja/frete.ts");
        let f = painel_agente_de("ab12", &conversa(true), META, 0);
        assert_eq!((f.done, f.end, f.steps), (true, t0 + 120_000, 2));
        assert_eq!(f.said, "Resultado", "a 1ª linha útil da última fala, sem a marcação");
        // sem meta e sem horário: não inventa — usa a data do arquivo e fica sem descrição
        let v = painel_agente_de("x", r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__loja__listar_pedidos","input":{}}]}}"#, "", 777);
        assert_eq!((v.start, v.last, v.end, v.done, v.desc.as_str(), v.doing.as_str()), (777, 777, 0, false, "", "usando listar pedidos"));
        assert_eq!(painel_passo("Bash", &serde_json::json!({ "command": "npm test" })), "rodando npm test");
        assert_eq!(painel_passo("Write", &serde_json::json!({ "file_path": "/a/b/c.md" })), "escrevendo b/c.md");
    }

    #[test]
    fn agentes_da_tarefa_vem_da_pasta_da_sessao_em_ordem_e_sem_repetir() {
        let d = std::env::temp_dir().join(format!("sf-painel-{}-{}", std::process::id(), now_ms()));
        let proj = d.join("projects").join(term_hist::encode_cwd("/r/wt/t1"));
        let sub = proj.join("sess-1").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(proj.join("sess-1.jsonl"), "{}\n").unwrap();
        std::fs::write(sub.join("agent-b2.jsonl"), conversa(false).replace("T10:0", "T11:0")).unwrap();
        std::fs::write(sub.join("agent-a1.jsonl"), conversa(true)).unwrap();
        std::fs::write(sub.join("agent-a1.meta.json"), META).unwrap();
        std::fs::write(sub.join("anotacao.txt"), "não é agente").unwrap();
        let c = banco();
        c.execute("ALTER TABLE task ADD COLUMN worktree TEXT", []).unwrap();
        c.execute("ALTER TABLE task ADD COLUMN session_id TEXT", []).unwrap();
        c.execute("INSERT INTO task(id,title,status,created_at,worktree,session_id) VALUES('t1','Frete','running',1,'/r/wt/t1','sess-1')", []).unwrap();
        c.execute("INSERT INTO term_session(task_id,busy,session_id) VALUES('t1',0,'sess-1')", []).unwrap(); // a mesma sessão nos dois lugares
        let l = painel_agentes_da_tarefa(&c, &d, "t1", 60);
        assert_eq!(l.iter().map(|a| (a.id.as_str(), a.done)).collect::<Vec<_>>(), vec![("a1", true), ("b2", false)]);
        assert_eq!(painel_agentes_da_tarefa(&c, &d, "t1", 1).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["b2"], "o teto fica com os mais recentes");
        let p = painel_do_projeto(&c, "/r", "r", now_ms(), 7, Some(&d));
        assert_eq!(p.iter().find(|t| t.id == "t1").map(|t| t.agentes.len()), Some(2));
        assert!(painel_agentes_da_tarefa(&c, &d, "nao-existe", 60).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn banco_antigo_sem_as_tabelas_novas_nao_quebra_e_poucas_entregues_nao_viram_previsao() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE task (id TEXT PRIMARY KEY, title TEXT NOT NULL, status TEXT NOT NULL, stage TEXT, agent TEXT, flag TEXT, branch TEXT, created_at INTEGER, spec_json TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE event (id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, ts INTEGER NOT NULL, type TEXT NOT NULL, text TEXT NOT NULL);
          INSERT INTO task(id,title,status,created_at) VALUES('a','Só esta','review',1);").unwrap();
        let l = painel_do_projeto(&c, "/p", "p", 10 * DIA, 7, None);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].mins, l[0].est_min, l[0].proj_med, l[0].proj_n, l[0].busy), (0, 0.0, 0.0, 0, false));
    }
}
