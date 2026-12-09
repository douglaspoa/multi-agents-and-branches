// PAINEL DE ISSUES — a conexão genérica com o tracker do time (Jira, Linear, GitHub…) por conector declarativo.
// (extraído do lib.rs em 09/12 — corte do monolito; o código é o mesmo, só mudou de arquivo)
use super::*;

/// Cache local do painel de issues do time (a nuvem — issue_trackers — é a fonte;
/// sem nuvem, vale só nesta máquina). Nunca contém o VALOR de chaves.
#[tauri::command(async)]
pub(crate) fn tracker_local_get() -> Result<serde_json::Value, String> {
    let txt = std::fs::read_to_string(constellation_home().join("issue-tracker.json")).unwrap_or_else(|_| "null".into());
    Ok(serde_json::from_str(&txt).unwrap_or(serde_json::Value::Null))
}

#[tauri::command(async)]
pub(crate) fn tracker_local_set(config: serde_json::Value) -> Result<(), String> {
    let d = constellation_home();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join("issue-tracker.json"), serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub(crate) fn tracker_binds_path() -> PathBuf { constellation_home().join("tracker-secrets.json") }

pub(crate) fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(|c| c == '/' || c == '?' || c == '#').next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?;
    if host.is_empty() { None } else { Some(host.to_lowercase()) }
}

/// Vincula uma chave do cofre a UM host. O conector é compartilhado pelo time —
/// sem este vínculo LOCAL, um conector adulterado poderia mandar a chave de
/// alguém pra outro servidor. Só o humano desta máquina cria o vínculo (no painel).
#[tauri::command(async)]
pub(crate) fn tracker_bind_secret(name: String, host: String) -> Result<(), String> {
    let p = tracker_binds_path();
    let mut m: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(&p).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    m.insert(name, serde_json::Value::String(host.to_lowercase()));
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Quais chaves (só NOMES) existem no cofre local e a que host cada uma está vinculada.
#[tauri::command(async)]
pub(crate) fn tracker_secret_status(names: Vec<String>) -> serde_json::Value {
    let binds: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(tracker_binds_path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut out = serde_json::Map::new();
    for n in names {
        out.insert(n.clone(), serde_json::json!({ "present": llm_env_get(&n).is_some(), "host": binds.get(&n).cloned().unwrap_or(serde_json::Value::Null) }));
    }
    serde_json::Value::Object(out)
}

/// Troca {{secret.NOME}} pelo valor do cofre — só se NOME estiver vinculado ao host do request.
pub(crate) fn tracker_fill_secrets(text: &str, host: &str) -> Result<String, String> {
    let binds: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(tracker_binds_path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("{{secret.") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 9..];
        let j = after.find("}}").ok_or("placeholder {{secret.…}} mal formado")?;
        let name = after[..j].trim();
        let bound = binds.get(name).and_then(|v| v.as_str()).unwrap_or("");
        if bound != host {
            return Err(format!("SECRET_UNBOUND:{name}:{host}"));
        }
        let val = llm_env_get(name).ok_or(format!("SECRET_MISSING:{name}"))?;
        out.push_str(&val);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

pub(crate) fn curl_cfg_quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

/// Executa UMA chamada HTTP do conector. A chave entra aqui (nunca no webview) e
/// vai pro curl por stdin (--config -), então não aparece em `ps`.
#[tauri::command(async)]
pub(crate) fn tracker_http(method: String, url: String, headers: Option<std::collections::HashMap<String, String>>, body: Option<String>) -> Result<serde_json::Value, String> {
    use std::io::Write;
    let host = url_host(&url).ok_or("URL inválida")?;
    let local = host == "localhost" || host == "127.0.0.1";
    if !url.starts_with("https://") && !local { return Err("o tracker precisa ser https".into()); }
    let m = method.to_uppercase();
    if !["GET", "POST", "PUT", "PATCH", "DELETE"].contains(&m.as_str()) { return Err("método inválido".into()); }
    let mut cfg = format!("url = \"{}\"\nrequest = \"{}\"\n", curl_cfg_quote(&tracker_fill_secrets(&url, &host)?), m);
    for (k, v) in headers.unwrap_or_default() {
        cfg.push_str(&format!("header = \"{}: {}\"\n", curl_cfg_quote(&k), curl_cfg_quote(&tracker_fill_secrets(&v, &host)?)));
    }
    if let Some(b) = body {
        cfg.push_str(&format!("data-binary = \"{}\"\n", curl_cfg_quote(&tracker_fill_secrets(&b, &host)?)));
    }
    // GET é idempotente: repete 1x em falha transitória (DNS/VPN trocando, conexão caindo).
    // Escrita (POST/PUT/PATCH/DELETE) nunca repete — criaria issue/comentário em dobro.
    // --compressed: as listas de issues vinham a 100 KB+ (comprimidas cabem folgadas em 30 s).
    // Teto DURO: conexão 10 s, chamada 30 s e a repetição só cabe dentro dos mesmos 30 s
    // (--retry-max-time) — antes 60 s + retry podiam somar minutos com a rede caindo (curl 28).
    let mut args: Vec<&str> = vec!["-sS", "--compressed", "--connect-timeout", "10", "--max-time", "30", "-w", "\n%{http_code}", "--config", "-"];
    if m == "GET" { args.extend(["--retry", "1", "--retry-delay", "2", "--retry-max-time", "30", "--retry-all-errors"]); }
    let mut child = Command::new("curl")
        .args(&args)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("falha ao rodar curl: {e}"))?;
    child.stdin.take().ok_or("sem stdin")?.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("rede: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let txt = String::from_utf8_lossy(&out.stdout).to_string();
    let (resp, code) = txt.rsplit_once('\n').unwrap_or((txt.as_str(), "0"));
    Ok(serde_json::json!({ "status": code.trim().parse::<u16>().unwrap_or(0), "body": resp }))
}

/// Lê a DOCUMENTAÇÃO do tracker (texto colado e/ou arquivo — PDF/MD) e devolve o
/// CONECTOR declarativo (JSON) que o painel executa. Nunca inclui valor de chave.
#[tauri::command(async)]
pub(crate) fn tracker_ai_build(state: State<AppState>, docs: String, files: Option<Vec<String>>) -> Result<String, String> {
    let docs: String = docs.chars().take(60000).collect();
    let files: Vec<String> = files.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).collect();
    if docs.trim().is_empty() && files.is_empty() { return Err("cole a documentação ou escolha um arquivo".into()); }
    let mut prompt = String::from(TRACKER_AI_PROMPT);
    if !files.is_empty() { prompt.push_str(&format!("\n\nLEIA também estes arquivos de documentação (use a tool Read em CADA um; eles se complementam — junte tudo num conector só):\n{}", files.join("\n"))); }
    if !docs.trim().is_empty() { prompt.push_str(&format!("\n\nDOCUMENTAÇÃO:\n{docs}")); }
    // sem repo aqui: sempre protegido (só lê a documentação que você escolheu). No claude: tool Read liberada
    // (mesmos args de antes); no codex: sandbox só-leitura lê os arquivos passados.
    let mut extra: Vec<String> = vec![];
    if !files.is_empty() {
        extra.extend(["--allowedTools".to_string(), "Read".to_string()]);
        extra.extend(protect_args(true));
        extra.extend(["--permission-mode".to_string(), "bypassPermissions".to_string()]);
    }
    ai_once::ai_once_as("outros", repo_of(&state).ok().as_deref(), ai_once::AiOnce { prompt: &prompt, tier: ai_once::Tier::Capaz, claude_model: None, claude_extra: &extra, cwd: None, secs: 600 })
}

/// "Nova issue" conversando (uma ou várias): roda no repo do PROJETO escolhido, PESQUISA o
/// código (só leitura) pra fechar as arestas de cada issue e devolve os rascunhos em JSON.
/// Sessão retomada a cada mensagem (mesmo padrão do planner / ai_orchestrate_chat).
#[tauri::command(async)]
pub(crate) fn issue_chat(state: State<AppState>, prompt: String, session_id: Option<String>, repo: Option<String>, model: Option<String>, context: String) -> Result<AiChat, String> {
    let repo = repo_or(&state, repo)?;
    let sys = format!("{}\n\nCONTEXTO DO PAINEL (JSON):\n{}", ISSUE_CHAT_PROMPT, context);
    let sys = estilo::with_style(&memoria::with_memory(&sys, &repo, &prompt)); // cérebro do projeto + estilo das respostas
    let eng = chat_pick(&session_id)?;
    if eng != ai_once::AiEngine::Claude {
        return chat_other("chat-issues", eng, &sys, &prompt, &session_id, &repo, 600, ChatStop::Slot(&ISSUE_CHAT_PID), "ISSUE_CHAT_STOPPED", &|_| {});
    }
    let tag = usage_ledger::Tag::new("chat-issues", &repo, &model, &session_id); // livro de uso (base da sessão ANTES do turno)
    let mut args: Vec<String> = vec![
        "-p".to_string(), prompt,
        "--output-format".to_string(), "json".to_string(),
        "--append-system-prompt".to_string(), sys,
        "--allowedTools".to_string(),
        "Read,Grep,Glob,LS,Bash(git log:*),Bash(git show:*),Bash(git diff:*),Bash(git status:*),Bash(git grep:*)".to_string(),
    ];
    args.extend(protect_args_repo(&repo)); // bypass ignora o allowedTools; negação vale
    args.push("--permission-mode".to_string());
    args.push("bypassPermissions".to_string());
    if let Some(m) = model.filter(|m| !m.trim().is_empty()) { args.push("--model".to_string()); args.push(m); }
    if let Some(sid) = &session_id { if !sid.is_empty() { args.push("--resume".to_string()); args.push(sid.clone()); } }
    ai_once::claude_leve(&mut args);
    let mut cmd = claude_cmd(&claude_bin());
    cmd.args(&args).current_dir(&repo);
    detach_new_group(&mut cmd); // grupo próprio: o "parar" derruba o claude E o que ele tiver aberto
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let started = std::time::Instant::now();
    let child = cmd.spawn().map_err(|e| format!("falha ao rodar claude: {e}"))?;
    let pid = child.id() as i32;
    ISSUE_CHAT_PID.store(pid, std::sync::atomic::Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        if rx.recv_timeout(std::time::Duration::from_secs(600)).is_err() { signal_group(pid, procsig::KILL); }
    });
    let out = child.wait_with_output();
    let _ = tx.send(());
    let _ = watch.join();
    // só zera se ainda for o MEU pid (outra chamada pode ter começado)
    let _ = ISSUE_CHAT_PID.compare_exchange(pid, 0, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
    let out = out.map_err(|e| e.to_string())?;
    usage_ledger::record_claude_output(&tag, &out, started);
    if out.status.code().is_none() { return Err("ISSUE_CHAT_STOPPED".into()); }
    let v = claude_json(&out)?;
    Ok(AiChat { text: v["result"].as_str().unwrap_or("").to_string(), session_id: v["session_id"].as_str().unwrap_or("").to_string() })
}

pub(crate) static ISSUE_CHAT_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// PARA a pesquisa em andamento da aba "Nova issue" (mata o grupo do claude).
#[tauri::command(async)]
pub(crate) fn issue_chat_stop() -> bool {
    stop_slot(&ISSUE_CHAT_PID) // mesmo efeito de antes + registra o pedido (chats fora do Claude não abrem processo novo)
}

pub(crate) const ISSUE_CHAT_PROMPT: &str = r#"Você monta ISSUES pro painel do time conversando com o dev, em português, no projeto aberto nesta pasta. O dev manda UMA ideia ou uma LISTA (várias linhas = várias issues). Seu trabalho é FECHAR AS ARESTAS de cada uma antes de criar: PESQUISE o código de verdade (Read/Grep/Glob/LS, git log/show/grep) — onde isso mora, o que já existe, o que está faltando, qual a causa provável — com PARCIMÔNIA (poucas leituras direcionadas por issue, nunca varredura do repo). Você NÃO edita nada.
Para cada issue produza: title (verbo no infinitivo + objeto específico, máx 80 chars), description (2-5 frases: o problema/pedido, ONDE no código — cite arquivo:linha quando achar — e a abordagem provável), requirements (2-5 critérios de aceite VERIFICÁVEIS), goal (critério de pronto em 1 frase), assignee (SÓ se o dev disser quem é o responsável; use o nome/e-mail exatamente como ele disse ou como aparece em `people` do contexto; senão ""), priority (só se o dev disser; use um dos valores de `priorities` do contexto), type (um dos `types` do contexto — ex.: bug quando for defeito; "" se o painel não tiver tipos), open (perguntas que SÓ o dev sabe responder e que mudam o escopo; [] se fechou).
Não invente: o que o código não responde vira pergunta em `open`. Pergunte POUCO e agrupado — no `say`, faça no máximo 1-3 perguntas por rodada, as que mais mudam o escopo, dizendo de qual issue é cada uma. Se a lista tiver itens duplicados ou que já existem no painel (veja `existing` no contexto), avise no `say` e marque `"skip": true` neles.
TAMANHO DA LISTA (diga no `say`, na 1ª frase, qual caminho tomou): se as linhas forem 3 ou mais FRENTES de UMA MESMA entrega (mesmo resultado pro usuário — ex.: cadastro, login social e recuperação de senha), proponha agrupar num ÉPICO: devolva a chave opcional `epic` = {"title":"nome curto","outcome":"1 frase: pra quem, o que muda e o sinal de que funcionou","doneWhen":["3 a 6 checagens que uma PESSOA roda sem abrir nenhuma issue"]} e abra o `say` com "Épico: <título> — …"; a ordem das issues é a ordem de build (a primeira é o caminho mais fino que atravessa tudo). Bugs soltos, itens sem relação entre si ou lista curta NÃO ganham `epic` (mande `"epic":null`) e o `say` abre com "Issues soltas: …". Na dúvida, sem épico. `epic` é ESTADO COMPLETO como `issues`: enquanto o agrupamento valer, repita o objeto inteiro em TODA rodada (perguntas, respostas e lotes); só mande `"epic":null` quando decidir desagrupar. O dev pode mandar "vira épico" ou "sem épico" — obedeça e diga que trocou. Se o contexto trouxer `epicSupport:false`, ainda proponha o `epic` quando fizer sentido: o app cita o épico no corpo das issues.
Responda SEMPRE E SOMENTE com um bloco ```json: {"say":"sua fala curta em markdown","chips":["0 a 8 respostas rápidas — se o say numera opções, todas elas, na ordem"],"epic":null,"issues":[{"title":"","description":"","requirements":[""],"goal":"","assignee":"","priority":"","type":"","open":[""],"skip":false}],"done":false}. `issues` traz SEMPRE a lista COMPLETA e atualizada (não só o que mudou), na ordem do dev — EXCETO quando a mensagem vier marcada com [LOTE k/n]: aí devolva em `issues` SÓ as issues daquele lote (o app junta) e guarde as perguntas menos importantes em `open` em vez de encher o `say`. Lista grande = pesquisa mais enxuta por item (1-2 buscas direcionadas cada). `done` só vira true quando nenhuma issue tem `open` pendente E o dev confirmar que pode criar. Se a mensagem for saudação ou ainda não houver nada concreto, responda direto sem usar ferramentas e com "issues":[]. JSON ESTRITAMENTE VÁLIDO: dentro das strings use \\n pra quebra de linha, escape aspas, e NUNCA coloque cercas ``` dentro de `say`/`description` (pra citar caminho, label ou trecho use `crase simples`). Nada de texto fora do bloco json."#;

pub(crate) const TRACKER_AI_PROMPT: &str = r#"Você configura a conexão do Starfork com um painel/tracker de issues a partir da DOCUMENTAÇÃO da API dele. Responda SOMENTE um JSON válido (sem markdown, sem comentários) neste formato:
{
 "name": "nome curto do painel",
 "baseUrl": "https://…",
 "headers": {"x-api-key": "{{secret.NOME_DA_CHAVE}}"},
 "secrets": [{"name": "NOME_DA_CHAVE", "hint": "onde o humano acha essa chave"}],
 "vars": [{"name": "team", "label": "Time", "value": "valor padrão da doc, se houver", "perUser": false}, {"name": "email", "label": "Seu e-mail no tracker", "value": "", "perUser": true}],
 "ops": {
  "list": {"method": "GET", "path": "/…", "query": {"team": "{{team}}", "limit": "{{limit}}", "offset": "{{offset}}"}, "body": null, "itemsPath": "caminho.ate.o.array", "totalPath": "total ou null", "pageSize": 100},
  "create": {"method": "POST", "path": "/…", "body": {"title": "{{title}}", "description": "{{description}}"}, "resultPath": "objeto da issue criada ou vazio"},
  "updateStatus": {"method": "POST", "path": "/…", "body": {"code": "{{code}}", "status": "{{status}}", "block_reason": "{{reason}}"}},
  "assign": {"method": "POST", "path": "/…", "body": {"code": "{{code}}", "assignee_email": "{{assignee}}"}},
  "comments": null,
  "addComment": null,
  "addChild": {"method": "POST", "path": "/…/{{parent}}/…", "body": {"child": "{{child}}"}},
  "addBlockedBy": {"method": "POST", "path": "/…/{{code}}/…", "body": {"blocker": "{{blocker}}"}}
 },
 "fields": {"id": "id", "code": "code", "title": "title", "description": "description", "status": "status", "assignee": "campo com o ID de quem está com a issue ou null", "assigneeName": "campo com o NOME do responsável (ex.: assignee_name) ou null", "assigneeEmail": "campo com o e-mail do responsável ou null", "createdBy": "campo com o nome/e-mail de quem criou ou null", "priority": "priority ou null", "tags": "tags ou null", "createdAt": "created_at", "updatedAt": "updated_at", "url": "campo com link web ou null", "commentCount": "campo ou null"},
 "urlTemplate": "https://…/{{code}} se a doc der um link web por issue, senão vazio",
 "statuses": [{"id": "valor exato na API", "label": "rótulo em português", "kind": "todo|doing|review|blocked|done (review = em revisão/code review, se a API tiver esse status)"}],
 "assigneeFormat": "email|id|name — o que a API espera em {{assignee}}",
 "priorities": ["valores aceitos em {{priority}}, na ordem da mais alta pra mais baixa; [] se a doc não listar"],
 "types": ["valores aceitos em {{type}} (ex.: task, bug); [] se não houver"],
 "notes": "1-3 frases: o que NÃO deu pra mapear (ex.: API não expõe comentários)"
}
Regras: (1) NUNCA escreva o valor real de uma chave, mesmo que apareça na doc — só {{secret.NOME}} (NOME em MAIÚSCULAS_COM_UNDERSCORE, use o nome que a doc usa). (2) Placeholders disponíveis: os "vars" que você declarar, e por operação — create: {{title}} {{description}} {{goal}} {{assignee}} {{priority}} {{type}} {{parent}} {{blockedBy}} (use {{assignee}}/{{priority}}/{{type}} no body do create SÓ se a doc aceitar responsável/prioridade/tipo na criação; {{parent}} = código/id da issue-mãe e {{blockedBy}} = códigos das issues que bloqueiam, separados por vírgula — SÓ se a API aceitar pai/bloqueio na criação; campo vazio é omitido do envio); addChild (vincular uma issue como FILHA de outra quando a hierarquia é uma chamada à parte — ex.: sub-issues, parent link; senão null): {{parent}} {{parentId}} {{child}} {{childId}}; addBlockedBy (marcar que UMA issue é bloqueada por outra, quando é chamada à parte; senão null): {{code}} {{id}} {{blocker}} {{blockerId}}; updateStatus: {{code}} {{id}} {{status}} {{reason}} ({{reason}} = motivo do bloqueio, só se a doc tiver); assign (trocar o responsável de UMA issue — só se a doc permitir; senão null): {{code}} {{id}} {{assignee}}; comments/addComment: {{code}} {{id}} {{text}}; list: {{limit}} {{offset}} {{page}}. Em path/query/body. (3) "ops.comments" (listar comentários de UMA issue: itemsPath + "fields":{"author","text","createdAt"}) e "ops.addComment" só se a doc tiver; senão null. (4) statuses na ORDEM do fluxo; kind: todo=não iniciada, doing=em andamento, blocked=bloqueada, done=concluída. (5) vars perUser=true para o que muda por pessoa (e-mail, usuário). (6) Não invente endpoint: o que a doc não cobre fica null. (7) "types": liste os valores exatos que a API aceita; se houver um tipo pra ÉPICO, o nome dele precisa conter "epic", "épico" ou "initiative" (o app reconhece pelo nome e publica a issue-mãe com ele; as filhas vão com o tipo que contém "story", "task" ou "tarefa"; sem match, vai sem tipo)."#;
