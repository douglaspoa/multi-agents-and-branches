// Starfork — 89-comando: COMANDO, o centralizador (aba, nunca modal).
// Uma conversa que responde sobre TODAS as tarefas e agentes e age por você; ao lado, o painel vivo: todos os agentes
// e, ao clicar numa tarefa, a VISÃO GERAL dela (pedido, plano da IA, decisões, caminho, arquivos) — tudo numa tela.
// Fontes únicas: taskSt/STATUS_META (estado), pendingOf/tlAskGroup (perguntas), term_history (o que a IA fez),
// tlAskPaint (a MESMA folha de pergunta do terminal), tiSend (instrução), stopTask, project_chat (pergunta livre).
// Perguntas de estado NÃO gastam IA: saem direto dos dados. Só o texto livre vai pra IA, com o estado junto.

// @comando-puro-inicio (testado em app/tests/comando.test.mjs)
const CMD_ORDEM={ asking:0, 'needs-you':0, 'plan-review':0, error:1, conflict:1, 'mudanca-pedida':1, review:2, delivered:2, 'falta-prova':2, 'para-aprovar':2, 'pr-open':3, running:4, thinking:4, integrando:4 };
function cmdNorm(s){ return String(s||'').toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g,''); }
/** O que a pessoa quis: { k, id?, code?, text?, tela? }.
 *  k: status | espera | erro | fila | parar | tarefa | porque | abrir | provas | link | instruir | issue | epicos | epico | tela | ia.
 *  `tasks`: [{id, code, title}] · `epics`: [{id, name}]. A IA devolve "ACAO: <frase>" e a frase passa por aqui de novo. */
const CMD_TELAS=[['issues','issues'],['central','flow'],['entregas','entregas'],['semana','semana'],['aprovar','aprovar'],['meu trabalho','meu'],['projetos','projetos'],['nova demanda','nova']];
function cmdIntent(text, tasks, epics, sel){
  const raw=String(text||'').trim(), s=cmdNorm(raw); if(!s) return { k:'' };
  const m=/\b([a-z]{2,10}-\d+)\b/.exec(s);
  let t=m?(tasks||[]).find(x=>cmdNorm(x.code)===m[1]):null;
  if(!t){ const hit=(tasks||[]).filter(x=>{ const ti=cmdNorm(x.title); return ti.length>=6 && s.includes(ti); }); if(hit.length===1) t=hit[0]; }
  // "a task", "essa tarefa", "o agente dela": fala da tarefa que está aberta ao lado
  if(!t && sel && s.split(/\s+/).length<=6 && /\b(a task|essa task|esta task|da task|na task|a tarefa|essa tarefa|esta tarefa|dessa tarefa|da tarefa|na tarefa|o agente|ao agente|pro agente|dela|nela|o ambiente|ambiente|servidor|previa|encerr\w*|o que foi feito|o que mudou)\b/.test(s)) t=(tasks||[]).find(x=>x.id===sel)||null;
  const quer={ provas:/\b(prova|provas|print|prints|imagem|imagens|screenshot|evidencia|evidencias|foto|fotos)\b/.test(s), link:/\b(link|links|url|endereco|pull request|pr)\b/.test(s) };
  if(t){
    const ins=/^\s*[a-z]{2,10}-\d+\s*:\s*(.{3,})$/i.exec(raw); if(ins) return { k:'instruir', id:t.id, text:ins[1].trim() };
    // perguntar AO AGENTE da tarefa (a palavra dele, não o selo): "pergunta pro agente…", "confirma com a IA…", "perguntar FND-1: …"
    if(/\b(pergunt\w*|consult\w*|confirm\w*|checa\w*|verific\w*)\b.*\b(agente|ia|ele|ela)\b/.test(s) || /^perguntar\b/.test(s)){ const q=/:\s*(.{3,})$/.exec(raw); return { k:'perguntar', id:t.id, text:(q?q[1]:raw).trim() }; }
    if(/\b(ambiente|servidor|site|previa|preview|localhost)\b/.test(s)){ if(/\b(deslig\w*|derrub\w*|pare|parar|mata\w*|fech\w*)\b/.test(s)) return { k:'ambiente', id:t.id, on:false }; if(/\b(sob[ea]\w*|subir|lig\w*|inici\w*|roda\w*|abr\w*|levant\w*)\b/.test(s)) return { k:'ambiente', id:t.id, on:true }; }
    if(/\b(arquivos|diffs?|arquivo (editado|alterado|mexido|mudado))\b/.test(s)) return { k:'arquivos', id:t.id }; // o que a tarefa alterou, com o diff ao lado (antes do "arquivar")
    if(/\b(encerr\w*|finaliz\w*|descart\w*|cancel\w*|arquiv\w*)\b/.test(s)) return { k:'encerrar', id:t.id };
    if(/(o que (foi feito|ela fez|ele fez|a ia fez|o agente fez|mudou|foi alterado)|\b(mudancas|alteracoes|resumo do que)\b)/.test(s)) return { k:'feito', id:t.id };
    if(quer.provas) return { k:'provas', id:t.id };
    if(quer.link) return { k:'link', id:t.id };
    if(/\b(por ?que|parou|erro|falh|travou|travad)/.test(s)) return { k:'porque', id:t.id };
    if(/\b(abr[ea]|abrir|entra|entrar|mostra|ver)\b/.test(s)) return { k:'abrir', id:t.id };
    if(/\b(continu\w*|retom\w*|volt\w* a rodar|segu\w* rodando)\b/.test(s)) return { k:'continuar', id:t.id };
    if(/\b(pare|parar|pausa|pausar|pause|interromp\w*)\b/.test(s)) return { k:'parar', id:t.id };
    return { k:'tarefa', id:t.id };
  }
  // código que não é tarefa aberta = issue do painel (começar/ver); quem chama confere se ela existe lá
  if(m) return { k:'issue', code:m[1].toUpperCase(), go:/\b(comec\w*|inici\w*|peg[ao]\w*|faz\w*|roda\w*|toca\w*|resolv\w*|bora)\b/.test(s), link:quer.link };
  const ep=(epics||[]).filter(e=>{ const n=cmdNorm(e.name); return n.length>=4 && s.includes(n); });
  if(ep.length===1){ const act=/\b(entreg\w*)\b/.test(s)?'entregar':/\b(liber\w*|proxima onda|comec\w* a onda)\b/.test(s)?'liberar':/\b(verific\w*|confer\w*)\b/.test(s)?'verificar':/\b(comec\w*|inici\w*|roda\w*|bora)\b/.test(s)?'start':'';
    return act?{ k:'epico', id:ep[0].id, act }:{ k:'epico', id:ep[0].id }; }
  if(/\bepicos?\b/.test(s)) return { k:'epicos' };
  if(s.split(/\s+/).length>8 || /\b(acho|acredito|parece|poderia|sera que|nao reflet\w*|errado|estranho|mas)\b/.test(s)) return { k:'ia' };
  if(/\b(pront[ao]s? (pra|para) aprovar|o que (posso|da pra|tem pra|tem para) aprovar)\b/.test(s)) return { k:'prontas' };
  if(/\b(mesmo arquivo|mesmos arquivos|radar|conflito entre|sobrepos\w*)\b/.test(s)) return { k:'radar' };
  if(/\b(pausa|pausar|para|parar|pare|interromp\w*)\b.*\b(tudo|todos|todas|agentes|rodando)\b/.test(s)) return { k:'parar' };
  if(quer.provas) return { k:'provas' };
  { const tl=/\b(abr[ea]|abrir|vai|ir|leva|mostra|tela)\b/.test(s)?CMD_TELAS.find(x=>s.includes(x[0])):null; if(tl) return { k:'tela', tela:tl[1] }; }
  if(/\b(issues?|fila|backlog|painel|proxima(s)?|o que (tem|falta|ha) (pra|para) (fazer|pegar|comecar))\b/.test(s)) return { k:'fila' };
  if(/(esperando|precisa(m)? de mim|precisando de mim|pendente|perguntas? abertas?|minha vez|me esperando)/.test(s)) return { k:'espera' };
  if(/\b(erro|erros|falh\w*|travad\w*|parou|pararam|quebr\w*)\b/.test(s)) return { k:'erro' };
  if(/(como (esta|estao|anda|andam|vai|vao)|status|andamento|resumo|situacao|o que (esta|ta) (rodando|acontecendo)|agentes|tarefas abertas|tudo bem)/.test(s)) return { k:'status' };
  return { k:'ia' };
}
/** Frase CURTA e DIRETA (comando), que dá pra resolver sem IA. Conversa, negação, referência ("a última", "hoje",
 *  "não é essa") NUNCA é adivinhada por palavra: vai pra IA, que tem a lista das tarefas e o que foi dito antes. */
function cmdDireto(text){
  const s=cmdNorm(text).trim(); if(!s || s.split(/\s+/).length>8) return false;
  if((s.match(/\d{3,}/g)||[]).length>1 || /\b(e depois|depois|em seguida|tambem)\b/.test(s)) return false; // mais de uma tarefa ou mais de um passo = plano
  return !/\b(nao|mas|falo|falando|estou|sei|acho|acredito|parece|poderia|precisamos|preciso|queria|gostaria|sera|errad\w*|estranh\w*|outra|outro|ultim[ao]|hoje|ontem|aquela|aquele|sobre)\b/.test(s);
}
/** Ações que ESCREVEM no terminal de uma tarefa ou criam coisa: vindas da IA, viram PROPOSTA (a pessoa confirma). */
function cmdPrecisaOk(it){ return !!it && (['instruir','perguntar','continuar'].includes(it.k) || (it.k==='ambiente' && it.on!==false) || (it.k==='issue' && it.go)); }
/** A linha "ACAO: …" que a IA devolve quando o pedido é uma ação do app ('' = respondeu em texto). */
function cmdAcaoDe(text){ const m=/^\s*ACAO:\s*(.+?)\s*$/im.exec(String(text||'')); return m?m[1]:''; }
/** Plano da IA = o último TodoWrite da sessão. → [{ st:'ok'|'now'|'', tx }] */
function cmdPlan(items){
  for(let i=(items||[]).length-1;i>=0;i--){ const it=items[i];
    if(it && it.k==='tool' && it.name==='Plano' && it.text) return String(it.text).split('\n').map(l=>{ const p=l.indexOf('\t'); const st=p<0?'':l.slice(0,p); return { st:st==='completed'?'ok':st==='in_progress'?'now':'', tx:p<0?l:l.slice(p+1) }; }).filter(x=>x.tx); }
  return [];
}
/** Decisões = cada pergunta da IA com a resposta dada. → [{ q, a, ts }] (a='' = ainda sem resposta) */
function cmdDecisions(items){
  return (items||[]).filter(it=>it && it.k==='ask' && it.text).map(it=>({ q:String(it.text), ts:it.ts||0,
    a:it.done&&!it.err?String(it.out||'').replace(/^User (has )?answered[^:]*:\s*/i,'').trim():'' }));
}
/** Arquivos que a IA mexeu (somando as edições). → [{ f, add, del }] do mais mexido pro menos */
function cmdFiles(items){
  const m=new Map();
  for(const it of (items||[])){ if(!it || it.k!=='edit' || !it.arg || it.err) continue; const r=m.get(it.arg)||{ f:it.arg, add:0, del:0, n:0 }; r.add+=it.add||0; r.del+=it.del||0; r.n++; m.set(it.arg, r); }
  return [...m.values()].sort((a,b)=>(b.add+b.del)-(a.add+a.del));
}
const CMD_VERBO={ Read:'leu', Bash:'rodou', Grep:'buscou', Glob:'buscou', WebSearch:'pesquisou', WebFetch:'abriu', Agent:'delegou', Plano:'planejou', mcp:'usou', Update:'editou', Write:'criou' };
/** O caminho, em linhas legíveis (as últimas `max`). Leituras seguidas viram uma linha só. → [{ ts, k, v, tx, err }] */
function cmdPath(items, max){
  const out=[];
  for(const it of (items||[])){ if(!it) continue;
    if(it.k==='you') out.push({ ts:it.ts, k:'you', v:'você', tx:cmdUma(it.text) });
    else if(it.k==='ask') out.push({ ts:it.ts, k:'ask', v:'perguntou', tx:cmdUma(it.text) });
    else if(it.k==='edit') out.push({ ts:it.ts, k:'edit', v:CMD_VERBO[it.name]||'editou', tx:it.arg+(it.add?' +'+it.add:'')+(it.del?' −'+it.del:''), err:!!it.err });
    else if(it.k==='tool'){
      if(it.name==='Plano'){ out.push({ ts:it.ts, k:'plan', v:'planejou', tx:it.arg }); continue; }
      const last=out[out.length-1], v=CMD_VERBO[it.name]||'usou';
      if(it.name==='Read' && last && last.k==='read'){ last.n++; last.tx=last.n+' arquivos'; continue; }
      out.push({ ts:it.ts, k:it.name==='Read'?'read':'tool', n:1, v, tx:cmdUma(it.arg)+(it.err?' — '+(cmdUma(it.out)||'falhou'):''), err:!!it.err });
    }
    else if(it.k==='sys') out.push({ ts:it.ts, k:'sys', v:'sistema', tx:cmdUma(it.text) });
  }
  return out.slice(-(max||30));
}
function cmdUma(s){ s=String(s||'').replace(/\s+/g,' ').trim(); return s.length>150?s.slice(0,149)+'…':s; }
/** A última coisa que a IA DISSE (resumo do ponto em que está). */
function cmdLastSay(items){ let cru=''; for(let i=(items||[]).length-1;i>=0;i--){ const it=items[i]; if(it && it.k==='say' && it.text){ if(cmdFalaUtil(it.text)) return String(it.text); if(!cru) cru=String(it.text); } } return cru; }
/** O último erro de ferramenta (pra "por que parou?"). */
function cmdLastErr(items){ for(let i=(items||[]).length-1;i>=0;i--){ const it=items[i]; if(it && it.err) return { name:it.name||'', arg:it.arg||'', out:it.out||'' }; } return null; }
/** O estado inteiro em texto + o catálogo de ações, pra IA responder pergunta livre OU devolver a ação certa.
 *  `rows`: [{ code, title, st, branch, q }] · `epics`: [{ name, done, total }] */
function cmdSnapshot(rows, proj, epics, foco){
  const L=(rows||[]).map(r=>`- ${r.code?r.code+' ':''}"${r.title}" — ${r.st}${r.criada?' · criada '+r.criada:''}${r.mexida?' · mexida '+r.mexida:''}${r.branch?' · branch '+r.branch:''}${r.q?' · pergunta aberta: '+cmdUma(r.q):''}${r.foco?' · [EM FOCO]':''}`);
  const E=(epics||[]).map(e=>`- épico "${e.name}" — ${e.done} de ${e.total} tarefas entregues`);
  return `[ESTADO DO STARFORK AGORA${proj?' · projeto '+proj:''}]\n${L.length?L.join('\n'):'(nenhuma tarefa aberta)'}${E.length?'\n'+E.join('\n'):''}\n[FIM DO ESTADO]\n${foco?'[TAREFA EM FOCO — a que está aberta ao lado; "a task", "ela", "o agente" falam dela]\n'+foco+'\n[FIM DA TAREFA EM FOCO]\n':''}`
    +`Você é o Comando do Starfork. Se o pedido da pessoa for uma AÇÃO do app, responda SOMENTE com uma linha "ACAO: <frase>" usando uma destas frases (troque o que está entre <>):\n`
    +`status · esperando · erro · fila de issues · epicos · epico <nome> · comecar epico <nome> · liberar onda epico <nome> · verificar epico <nome> · entregar epico <nome> · tarefa <código> · por que <código> parou · provas <código> · link <código> · abrir <código> · parar <código> · parar tudo rodando · comecar <código da issue> · <código>: <instrução pra IA da tarefa> · perguntar <código>: <pergunta pro agente da tarefa> · o que foi feito <código> · subir ambiente <código> · desligar ambiente <código> · continuar <código> · encerrar <código> · abrir tela <issues|central|entregas|semana|aprovar|meu trabalho|projetos|nova demanda>\n`
    +`Se for uma pergunta (sobre o código ou sobre as tarefas), responda em português, curto e direto, citando as tarefas pelo código. Nunca invente código de tarefa. QUAL TAREFA: a pessoa pode estar falando de outra que não a aberta ao lado — se ela descrever ("a última que abrimos hoje", "a do NCM", "não é essa"), ache na lista pelo título e pela data de criação e use o código DELA; se ficar em dúvida entre duas, pergunte qual em vez de escolher. Em "<código>: <instrução>" e em "perguntar", escreva SÓ o que a pessoa pediu, com as palavras dela — não acrescente passos, comandos nem decisões que ela não disse. "Continuar rodando" = continuar <código>. O selo de estado ("pronta pra revisar" etc.) é só o rótulo do app: pra dizer como a tarefa está de verdade, use os requisitos com prova, o plano, os últimos passos e a última fala do agente da TAREFA EM FOCO — e, se a pessoa duvidar do estado ou quiser a palavra do agente, use "perguntar <código>: …".`;
}
/** O que PEDE CONVERSA agora. `rows`: [{ id, st, ask }] (ask = chave da pergunta aberta). → [{ id, tipo:'ask'|'bad'|'rev', key }] na ordem de urgência */
function cmdNeeds(rows){
  const out=[];
  for(const r of (rows||[])){ if(!r||!r.id) continue;
    if(['asking','needs-you','plan-review'].includes(r.st)) out.push({ id:r.id, tipo:'ask', key:'ask:'+r.id+':'+(r.ask||r.st) });
    else if(['error','conflict','mudanca-pedida'].includes(r.st)) out.push({ id:r.id, tipo:'bad', key:'bad:'+r.id+':'+r.st });
    else if(['review','delivered','falta-prova','para-aprovar'].includes(r.st)) out.push({ id:r.id, tipo:'rev', key:'rev:'+r.id }); }
  const o={ ask:0, bad:1, rev:2 }; return out.sort((a,b)=>o[a.tipo]-o[b.tipo]);
}
/** Dos que pedem conversa, quais são NOVOS (ainda não avisados). `seen` = chaves já avisadas; null = 1ª vez (nada é novo:
 *  o resumo de abertura já cobre). Devolve { novos, seen } — seen novo = só as chaves que continuam valendo (o que se
 *  resolveu sai, e avisa de novo se voltar). */
function cmdNovos(needs, seen){
  const keys=(needs||[]).map(n=>n.key);
  if(!Array.isArray(seen)) return { novos:[], seen:keys };
  const had=new Set(seen); return { novos:(needs||[]).filter(n=>!had.has(n.key)), seen:keys };
}
/** A sugestão que a IA devolve: "SUGESTAO: …" e, se couber, "INSTRUCAO: …" (o texto pra mandar ao agente). */
function cmdSugestaoDe(text){
  const t=String(text||''), s=/SUGEST[AÃ]O:\s*([\s\S]*?)(?=\n\s*INSTRU[CÇ][AÃ]O:|$)/i.exec(t), i=/INSTRU[CÇ][AÃ]O:\s*([\s\S]*)$/i.exec(t);
  const ins=i?i[1].trim().replace(/^["“]|["”]$/g,''):'';
  return { sug:(s?s[1]:t).trim(), ins:/^(vazio|nenhuma|-|—|n\/a)?\.?$/i.test(ins)?'':ins };
}
const CMD_TIPO={ ask:'tem uma pergunta pra você', bad:'parou com erro', rev:'terminou e espera a sua revisão' };
/** Fala do agente que NÃO responde nada ("No response requested.", "ok", vazia): não conta como resposta. */
function cmdFalaUtil(s){ s=String(s||'').replace(/\s+/g,' ').trim(); return s.length>=25 && !/^(no response requested|nenhuma resposta (foi )?solicitada|ok|entendido|certo|feito)[.!]?$/i.test(s) && !/^(api error|error:|request (timed out|failed)|overloaded)/i.test(s); }
// ===== PLANO: o pedido da pessoa vira uma lista de passos, cada um com sua ação e suas tarefas =====
const CMD_ACOES={
  pasta_pc:'listar uma pasta do computador da pessoa (alvo = pasta)', arquivo_pc:'trazer um arquivo do computador da pessoa pra ler (alvo = caminho)',
  status:'mostrar como estão todos os agentes', abertas:'mostrar só as tarefas abertas', esperando:'mostrar o que espera a pessoa', erros:'mostrar as que pararam com erro',
  fila_issues:'mostrar as issues do painel que não viraram tarefa', epicos:'listar os épicos', epico:'mostrar um épico (alvo = nome)', epico_acao:'agir no épico (alvo = nome; texto = comecar | liberar | verificar | entregar)',
  tarefa:'mostrar o estado real de tarefas', porque:'dizer por que tarefas pararam', feito:'mostrar o que foi feito em tarefas', provas:'mostrar as provas/prints de tarefas', link:'pegar links (issue, PR, branch) de tarefas', abrir:'abrir a tela de UMA tarefa',
  parar:'parar tarefas que estão rodando (tarefas = ["todas"] pra todas)', continuar:'mandar tarefas paradas continuarem', encerrar:'encerrar tarefas sem entregar', ambiente_subir:'subir o ambiente (preview / prévia / site rodando) de uma tarefa e devolver o endereço — use quando pedirem pra abrir, ver ou subir o preview, a prévia, o ambiente ou a URL da tarefa; roda direto, sem confirmação', ambiente_desligar:'desligar o ambiente de tarefas',
  instruir:'mandar uma instrução pro agente de tarefas (texto = a instrução, com as palavras da pessoa)', perguntar_agente:'perguntar ao PORTA-VOZ de tarefas — o segundo agente de cada tarefa, que só lê a sessão e o código da branch e responde sem interromper o agente que trabalha (texto = a pergunta ou o que conferir)',
  comecar_issue:'criar e iniciar a tarefa de uma issue do painel (alvo = código da issue)', tela:'abrir uma tela (alvo = issues | central | entregas | semana | aprovar | meu trabalho | projetos | nova demanda)',
  ler_codigo:'responder uma pergunta que exige LER O CÓDIGO do projeto (texto = a pergunta)',
  arquivos:'mostrar os arquivos que tarefas alteraram, com o diff de cada um ao lado (estilo git)', prontas:'mostrar o que está pronto pra aprovar: um cartão por tarefa, com as provas ao lado e os botões de aprovar e pedir alteração',
  radar:'radar de conflito: mostrar quais arquivos estão sendo mexidos por mais de uma tarefa aberta e se é no mesmo trecho',
  aprovar:'aprovar e integrar tarefas que terminaram', pedir_alteracao:'devolver tarefas terminadas pro agente com um pedido de mudança (texto = o que mudar)',
  pendencias:'mostrar as pendências da pessoa (as anotações do que ELA tem pra fazer)', anotar_pendencia:'anotar uma pendência PRA PESSOA — algo que ela disse que tem que fazer, lembrar ou acompanhar: "me lembra", "preciso lembrar de fazer isso" (texto = a pendência, curta, nas palavras dela; detalhe = o material que veio junto — conversa colada, SQL, código — INTEIRO; tarefas = tarefas que fazem parte dela, se ela citou)', ligar_pendencia:'ligar (linkar, vincular) uma ou várias tarefas a uma pendência que já existe (alvo = a pendência: o número dela na lista ou um pedaço do texto; tarefas = os códigos das tarefas; sem tarefas = a tarefa em foco)', concluir_pendencia:'marcar uma pendência da pessoa como concluída (alvo = número ou pedaço do texto)', reabrir_pendencia:'reabrir uma pendência concluída (alvo = pedaço do texto)',
  pr_de_branch:'abrir um PR de uma branch que JÁ EXISTE pra outro destino, sem mexer na tarefa — serve pra tarefa ENCERRADA ou já integrada (tarefas = a tarefa; alvo = branch de destino, ex.: homol; texto = o nome da branch, só se não for a branch da própria tarefa)',
  abrir_pr:'abrir o pull request de tarefas AGORA, sem integrar (alvo = branch de destino quando a pessoa disser: homol, develop, main…; texto = motivo, só se ela mandar abrir mesmo com a verificação falhando)',
  plano:'mostrar o plano que uma tarefa propôs e espera aprovação', aprovar_plano:'aprovar o plano de tarefas que esperam aprovação de plano (o agente começa a implementar)',
  abrir_artefato:'ABRIR no próprio Starfork um ARTEFATO DO CLAUDE (página publicada no claude.ai) que a tarefa citou na conversa (alvo = nome ou pedaço do nome; sem alvo abre o mais novo e diz os outros)', abrir_codigo:'ABRIR no próprio Starfork o código que a tarefa editou, na aba dela, já no arquivo (alvo = nome ou pedaço do caminho do arquivo; sem alvo abre o mais alterado e diz os outros)', abrir_entrega:'ABRIR no próprio Starfork o que a tarefa entregou — imagem/print da prova, PDF, vídeo ou documento — numa aba (alvo = nome do arquivo, ou "imagens", "pdf", "vídeo")', abrir_ambiente:'abrir o ambiente (o app rodando) da tarefa numa aba do Starfork', abrir_simulador:'abrir o simulador de celular da tarefa numa aba do Starfork',
  checks:'rodar a verificação do projeto (testes, lint, build) na tarefa e mostrar o resultado', pedir_prova:'pedir ao agente as provas dos requisitos que ainda não têm',
  ci:'mostrar como está o PR e o CI de tarefas (aberto, checagens, revisão, conflito)', corrigir_ci:'devolver a tarefa ao agente pra corrigir as checagens do CI que falharam', resolver_conflito:'mandar o agente resolver o conflito da tarefa com a base',
  issue:'mostrar UMA issue do painel em detalhe (alvo = código)', mover_issue:'mudar o status de uma issue do painel (alvo = código; texto = o status dito: em andamento, feito, bloqueada…)', atribuir_issue:'trocar o responsável de uma issue (alvo = código; texto = a pessoa, ou "eu")', comentar_issue:'comentar numa issue (alvo = código; texto = o comentário)',
  criar_issue:'criar uma issue nova no painel SEM iniciar tarefa (titulo, texto = descrição, requisitos = critérios; alvo = responsável, se dito)', mandar_time:'mandar uma issue pro quadro do time como cartão (alvo = código; texto = a pessoa responsável, se dita)',
  time:'mostrar quem do time está com o quê agora, e o que está travado (alvo = uma pessoa, se pedirem só dela)', entregas:'mostrar o que foi entregue num período (texto = hoje | ontem | esta semana | semana passada | este mês)', uso:'mostrar quanto foi gasto com IA (texto = hoje | semana | mês)',
  passar_cartao:'passar um cartão do quadro do time pra uma pessoa, ou assumir (alvo = código ou título do cartão; texto = a pessoa, ou "eu")', devolver_cartao:'devolver um cartão ao time, sem dono (alvo = código ou título; texto = o motivo)',
  memoria:'ler a memória do projeto: sem alvo lista as notas; com alvo = assunto traz as notas que falam dele', anotar_memoria:'guardar uma nota na memória do PROJETO pros AGENTES lerem e seguirem — regra, decisão, armadilha. NÃO é lembrete pessoal: o que a pessoa tem que fazer ou lembrar é anotar_pendencia (titulo, texto = o que guardar; alvo = tipo: decisão | regra | armadilha | contexto, e "time" se for pra todo o time)', apagar_memoria:'apagar uma nota da memória (alvo = título)',
  aprendizados:'listar os aprendizados que os agentes propuseram e esperam decisão', aceitar_aprendizado:'aceitar um aprendizado proposto (alvo = nome)', descartar_aprendizado:'descartar um aprendizado proposto (alvo = nome)',
  skills:'listar as skills e quais estão ligadas neste projeto', ligar_skill:'ligar uma skill neste projeto (alvo = nome)', desligar_skill:'desligar uma skill (alvo = nome)', criar_skill:'criar uma skill nova na biblioteca (titulo = nome; alvo = quando usar; texto = o passo a passo que ela ensina)',
  criar_epico:'criar um épico no time (titulo = nome; texto = descrição; requisitos = "pronto quando"; tarefas = tarefas existentes pra já vincular)', vincular_epico:'vincular tarefas existentes a um épico (alvo = nome do épico; tarefas)', desvincular_epico:'tirar tarefas do épico em que estão (tarefas)',
  iniciar:'iniciar tarefas que estão em rascunho ou pausadas', refazer:'refazer uma tarefa do zero (descarta o trabalho parcial)', liberar_teto:'liberar mais teto de custo numa tarefa (alvo = valor em dólares; texto = motivo)',
  responder:'responder a pergunta aberta de uma tarefa (texto = a resposta; se a tarefa tiver VÁRIAS perguntas abertas, alvo = o número da pergunta — uma chamada por pergunta)', criar_demanda:'criar e iniciar uma TAREFA nova pra um agente trabalhar — NÃO cria issue no painel; se a pessoa falou em ISSUE, use criar_issue (e depois comecar_issue, se ela quiser que comece) (titulo = nome curto; texto = objetivo completo; requisitos = lista de critérios verificáveis; tarefas = a tarefa de origem, se houver; projeto = nome do projeto/repo onde criar, SÓ quando não for o projeto aberto)', trocar_projeto:'trocar o projeto aberto (alvo = nome do projeto)' };
const CMD_MUTA=new Set(['anotar_pendencia','ligar_pendencia','concluir_pendencia','reabrir_pendencia','pr_de_branch','parar','continuar','encerrar','instruir','comecar_issue','epico_acao','aprovar','pedir_alteracao','responder','criar_demanda','abrir_pr','aprovar_plano','pedir_prova','corrigir_ci','resolver_conflito','iniciar','refazer','liberar_teto','mover_issue','atribuir_issue','comentar_issue','criar_issue','mandar_time','passar_cartao','devolver_cartao','anotar_memoria','apagar_memoria','aceitar_aprendizado','descartar_aprendizado','ligar_skill','desligar_skill','criar_skill','criar_epico','vincular_epico','desvincular_epico']);
// no comando direto ("/"), a pessoa já disse exatamente o quê: só o que não tem volta fácil ainda pede o "sim"
const CMD_PERIGO=new Set(['encerrar','aprovar','epico_acao']);
// de quem é cada ação: das tarefas citadas, de um alvo (nome) ou de nada
const CMD_SEM_TAREFA=new Set(['pendencias','anotar_pendencia','ligar_pendencia','concluir_pendencia','reabrir_pendencia','memoria','anotar_memoria','apagar_memoria','aprendizados','aceitar_aprendizado','descartar_aprendizado','skills','ligar_skill','desligar_skill','criar_skill','criar_epico','vincular_epico','desvincular_epico','time','entregas','uso','passar_cartao','devolver_cartao','issue','mover_issue','atribuir_issue','comentar_issue','criar_issue','mandar_time','status','abertas','esperando','erros','fila_issues','epicos','epico','epico_acao','comecar_issue','tela','ler_codigo','criar_demanda','trocar_projeto','prontas','radar']);
const CMD_PLAN_SYS='Você é o Comando do Starfork: o assistente de quem coordena várias tarefas tocadas por agentes de IA. Você transforma o pedido da pessoa num plano de ações do app e responde SOMENTE com o objeto JSON pedido, sem texto antes ou depois e sem cercas de código.';
// apelidos do comando direto: "/encerrar", "/pr", "/nova"…
const CMD_SLASH={ status:'status', abertas:'abertas', esperando:'esperando', erros:'erros', issues:'fila_issues', fila:'fila_issues', epicos:'epicos', epico:'epico', tarefa:'tarefa', porque:'porque', feito:'feito', provas:'provas', link:'link', links:'link', abrir:'abrir',
  parar:'parar', continuar:'continuar', encerrar:'encerrar', ambiente:'ambiente_subir', subir:'ambiente_subir', desligar:'ambiente_desligar', instruir:'instruir', perguntar:'perguntar_agente', portavoz:'perguntar_agente', comecar:'comecar_issue', tela:'tela',
  aprovar:'aprovar', alterar:'pedir_alteracao', pr:'abrir_pr', responder:'responder', nova:'criar_demanda', criar:'criar_demanda', projeto:'trocar_projeto', codigo:'ler_codigo',
  arquivos:'arquivos', diff:'arquivos', prontas:'prontas', radar:'radar', conflitos:'radar' };
/** Comando direto: "/encerrar @FND-1168 1195" · "/instruir @FND-1 usa UTC" · "/nova texto do pedido". Sem IA.
 *  → { passos:[{ acao, tarefas:[texto], texto, alvo }] } ou null (não é comando conhecido). */
function cmdSlash(text, refs){
  const m=/^\s*\/([a-zA-ZÀ-ÿ_]+)\s*([\s\S]*)$/.exec(String(text||'')); if(!m) return null;
  const nome=cmdNorm(m[1]), acao=CMD_SLASH[nome]||(CMD_ACOES[nome]?nome:''); if(!acao) return null;
  const resto=m[2].trim(), tarefas=[], sobra=[];
  if(CMD_SEM_TAREFA.has(acao)) return { fala:'', duvida:'', passos:[{ acao, tarefas:[], texto:resto, alvo:resto.replace(/^@/,'') }] };
  let acabou=false;
  for(const tk of resto.split(/\s+/).filter(Boolean)){
    if(!acabou){ const q=tk.replace(/^@/,'').replace(/[,;]$/,''); if(/^(todas|tudo)$/i.test(q)){ tarefas.push('todas'); continue; }
      if(tk.startsWith('@') || cmdRefTask(q, refs)){ tarefas.push(q); continue; } if(/^(e|a|as|o|os|da|do)$/i.test(tk) && !sobra.length) continue; acabou=true; }
    sobra.push(tk); }
  return { fala:'', duvida:'', passos:[{ acao, tarefas, texto:sobra.join(' '), alvo:'' }] };
}
/** O que a pessoa está digitando AGORA, pro autocompletar: { tipo:'acao'|'tarefa', q, ini } ou null. `pos` = posição do cursor. */
function cmdToken(text, pos){
  const t=String(text||'').slice(0, pos==null?undefined:pos), a=/^\s*\/([a-zA-ZÀ-ÿ_]*)$/.exec(t); if(a) return { tipo:'acao', q:cmdNorm(a[1]), ini:t.length-a[1].length-1 };
  const b=/(^|\s)@([^\s@]*)$/.exec(t); return b?{ tipo:'tarefa', q:cmdNorm(b[2]), ini:t.length-b[2].length-1 }:null;
}
const CMD_ACAO_TX={ status:'Mostrar como estão os agentes', abertas:'Mostrar as tarefas abertas', esperando:'Mostrar o que espera você', erros:'Mostrar as que pararam', fila_issues:'Mostrar a fila de issues', epicos:'Mostrar os épicos', epico:'Mostrar o épico', epico_acao:'No épico',
  tarefa:'Mostrar o estado de', porque:'Ver por que parou', feito:'Mostrar o que foi feito em', provas:'Mostrar as provas de', link:'Pegar os links de', abrir:'Abrir', parar:'Parar', continuar:'Mandar continuar', encerrar:'Encerrar sem entregar',
  abrir_artefato:'Abrir o artefato de', abrir_codigo:'Abrir o código de', abrir_entrega:'Abrir o que foi entregue por', abrir_ambiente:'Abrir o ambiente de', abrir_simulador:'Abrir o simulador de',
  aprovar:'Aprovar e integrar', pedir_alteracao:'Pedir alteração em', pendencias:'Mostrar as pendências', anotar_pendencia:'Anotar a pendência', ligar_pendencia:'Ligar tarefas à pendência', concluir_pendencia:'Concluir a pendência', reabrir_pendencia:'Reabrir a pendência', abrir_pr:'Abrir o PR de', pr_de_branch:'Abrir um PR da branch pra', plano:'Mostrar o plano de', aprovar_plano:'Aprovar o plano de', checks:'Rodar a verificação de', pedir_prova:'Pedir as provas que faltam em', ci:'Ver o PR e o CI de', corrigir_ci:'Mandar corrigir o CI de', resolver_conflito:'Mandar resolver o conflito de', iniciar:'Iniciar', refazer:'Refazer do zero', liberar_teto:'Liberar teto em', time:'Mostrar o time', entregas:'Mostrar as entregas', uso:'Mostrar o uso', passar_cartao:'Passar o cartão', devolver_cartao:'Devolver ao time o cartão', memoria:'Ler a memória', anotar_memoria:'Anotar na memória', apagar_memoria:'Apagar da memória a nota', aprendizados:'Mostrar os aprendizados', aceitar_aprendizado:'Aceitar o aprendizado', descartar_aprendizado:'Descartar o aprendizado', skills:'Mostrar as skills', ligar_skill:'Ligar a skill', desligar_skill:'Desligar a skill', criar_skill:'Criar a skill', criar_epico:'Criar o épico', vincular_epico:'Vincular ao épico', desvincular_epico:'Tirar do épico', issue:'Mostrar a issue', mover_issue:'Mover a issue', atribuir_issue:'Trocar o responsável da issue', comentar_issue:'Comentar na issue', criar_issue:'Criar a issue', mandar_time:'Mandar pro time a issue', responder:'Responder a pergunta de', criar_demanda:'Criar a tarefa', trocar_projeto:'Trocar pro projeto',
  ambiente_subir:'Subir o ambiente de', ambiente_desligar:'Desligar o ambiente de', instruir:'Mandar instrução pro agente de', perguntar_agente:'Perguntar ao porta-voz de', comecar_issue:'Começar a issue', tela:'Abrir a tela', ler_codigo:'Ler o código pra responder',
  arquivos:'Mostrar os arquivos editados de', prontas:'Mostrar o que está pronto pra aprovar', radar:'Mostrar o radar de conflito entre tarefas' };
/** Acha a tarefa que a pessoa (ou a IA) citou. `refs`: [{ id, ref, code, title }]. Aceita "FND-1168", "fnd 1168", "1168", o ref ("T3") ou um pedaço do título. null = não achou ou ficou ambíguo. */
function cmdRefTask(q, refs){
  const s=cmdNorm(q).replace(/^@/,'').replace(/[\s_]+/g,' ').trim(); if(!s) return null; const L=refs||[];
  const cod=x=>cmdNorm(x.code||'').replace(/[\s-]+/g,''), sc=s.replace(/[\s-]+/g,'');
  let m=L.filter(x=>(x.ref&&cmdNorm(x.ref)===s) || (x.code&&cod(x)===sc)); if(m.length===1) return m[0];
  if(/^\d{2,}$/.test(sc)){ m=L.filter(x=>x.code && new RegExp('(^|\\D)'+sc+'$').test(cmdNorm(x.code))); if(m.length===1) return m[0]; }
  if(s.length>=5){ m=L.filter(x=>cmdNorm(x.title).includes(s)); if(m.length===1) return m[0]; }
  return null;
}
/** O JSON do plano que a IA devolveu → { fala, duvida, passos:[{ acao, tarefas:[texto], texto, alvo }] } (só ações conhecidas). null = não veio JSON. */
function cmdPlanParse(text){
  const t=String(text||''), i=t.indexOf('{'), j=t.lastIndexOf('}'); if(i<0 || j<=i) return null;
  let o; try{ o=JSON.parse(t.slice(i, j+1)); }catch(_){ return null; }
  if(!o || typeof o!=='object') return null;
  const passos=(Array.isArray(o.passos)?o.passos:[]).map(p=>{ if(!p || typeof p!=='object') return null; const acao=String(p.acao||'').trim().toLowerCase(); if(!CMD_ACOES[acao]) return null;
    const tarefas=(Array.isArray(p.tarefas)?p.tarefas:(p.tarefas?[p.tarefas]:[])).map(x=>String(x||'').trim()).filter(Boolean);
    const requisitos=(Array.isArray(p.requisitos)?p.requisitos:[]).map(x=>String(x||'').replace(/\s+/g,' ').trim()).filter(x=>x.length>3).slice(0,12);
    const o2={ acao, tarefas, texto:String(p.texto||'').trim(), alvo:String(p.alvo||'').trim() }; if(['criar_demanda','criar_issue','anotar_memoria','criar_skill','criar_epico'].includes(acao)){ o2.titulo=String(p.titulo||'').replace(/\s+/g,' ').trim().slice(0,90); o2.requisitos=requisitos; } return o2; }).filter(Boolean);
  return { fala:String(o.fala||'').trim(), duvida:String(o.duvida||'').trim(), passos };
}
/** O pedido pra IA planejar. o: { proj, refs:[{ ref, code, title, st, criada, mexida, proj, foco, q }], epics:[{ name, done, total }], foco, conversa:[texto], pedido } */
/** As REGRAS do planejador (parte fixa: ações, formato e regras). Vai como instrução de sistema — nunca é cortada pelos dados. */
function cmdPlanRegras(o){ o=o||{};
  return `Transforme o pedido da pessoa num PLANO de ações do app.

AÇÕES (use exatamente estes nomes):
${Object.keys(CMD_ACOES).map(k=>'- '+k+': '+CMD_ACOES[k]).join('\n')}

Responda SOMENTE com um objeto JSON, sem texto antes ou depois:
{"fala":"...","passos":[{"acao":"...","tarefas":["..."],"texto":"...","alvo":"..."}],"duvida":""}
(só no passo criar_demanda, acrescente também "titulo":"..." e "requisitos":["...","..."])

REGRAS:
- Um pedido pode ter VÁRIOS passos ("faça X e depois Y") e VÁRIAS tarefas no mesmo passo ("encerre a 1168, a 1195 e a 1173" = um passo "encerrar" com as três). Ponha os passos na ordem pedida.
- Em "tarefas" use o identificador do começo da linha da tarefa (ex.: FND-1168). A pessoa pode escrever só o número ("a 1195"), sem hífen ("FND 1168") ou descrever ("a última que abrimos hoje", "a do NCM"): ache na lista pelo código, título, projeto e data. Se não achar ou ficar entre duas, NÃO escolha: deixe "passos" sem esse passo e pergunte em "duvida".
- A tarefa EM FOCO só vale quando a pessoa disser "essa", "ela", "a task" sem dar outra pista. Se ela disser que não é essa, não use.
- O SELO ("pronta pra revisar") é só o rótulo do app. O estado de verdade está nos FATOS da tarefa (requisitos com prova, PR, plano, última fala). Se os fatos já respondem — ex.: "0 de 26 requisitos com prova", "sem PR" — DIGA ISSO em "fala", com os números, em vez de devolver só uma pergunta pro agente.
- Quando a pessoa DITA o texto de uma instrução ou pergunta, use as palavras dela, sem acrescentar passos. Quando é VOCÊ que propõe o próximo passo (ela pediu pra conferir, resolver, ou você viu que falta algo), escreva a instrução ou a pergunta de forma específica, citando o que os fatos mostram que falta (ex.: "Nenhum dos 26 requisitos tem prova registrada e não há PR. Registre a prova de cada requisito e abra o PR; se algum não estiver implementado, diga qual."). A pessoa confirma antes de qualquer envio.
- Cada tarefa tem DOIS agentes: o executor (trabalha) e o porta-voz (só lê e responde). "perguntar_agente" fala com o porta-voz: não interrompe o executor e não precisa de confirmação. Use quando a pessoa duvidar do estado, pedir pra conferir, ou perguntar algo sobre o que foi feito que os FATOS não respondem; em "texto" ponha a pergunta, de forma específica.
- Pra MOSTRAR tarefas (quais estão abertas, o que espera a pessoa, como está tal tarefa) use um passo ("abertas", "status", "esperando", "erros", "tarefa"…): o app desenha a lista. NUNCA liste tarefas em texto corrido dentro de "fala".
- "fala" tem no máximo 2 frases curtas. Se precisar enumerar algo que não é tarefa, use lista markdown (uma linha "- item" por item). Nunca escreva os identificadores T1, T2… em "fala" ou "duvida": cite o título.
- ABRIR É AQUI DENTRO: "abre o código que ele editou" → abrir_codigo; "abre a imagem / o print / a prova / o pdf" → abrir_entrega; "abre o ambiente" → abrir_ambiente; "abre o artefato / a página que ele publicou no Claude" → abrir_artefato. Abrem numa aba do próprio Starfork. "arquivos" e "provas" só LISTAM no chat; quando a pessoa pede pra ABRIR ou VER o arquivo/imagem em si, use as de abrir.
- PR, PLANO, VERIFICAÇÃO E CI SÃO FEITOS AQUI, sem abrir outra tela: "abre o PR", "preciso do PR de homol", "PR pra develop" → abrir_pr com alvo = a branch de destino dita (sem destino dito, deixe alvo vazio). NUNCA use "instruir" pra pedir PR ao agente — o app abre. Pedido de PR é SEMPRE o passo abrir_pr na tarefa em foco, mesmo que faltem provas ou a tarefa não esteja pronta: avise isso em "fala" e devolva o passo — não troque por pedir_prova, não pergunte se pode. "aprova o plano" / "pode seguir com o plano" → aprovar_plano; "qual o plano dela?" → plano; mudar o plano = instruir com o ajuste. "roda os testes / a verificação" → checks. "como está o PR / o CI / abriu o PR?" → ci. "corrige o CI" → corrigir_ci. "faz as provas / faltam provas" → pedir_prova. "resolve o conflito" → resolver_conflito. "começa / inicia a tarefa X" (rascunho) → iniciar.
- TIME, ENTREGAS E USO são respondidos aqui, com cartão — NÃO use "tela" pra isso: "quem está com o quê / como está o time / o que o João está fazendo" → time; "o que foi entregue hoje / essa semana" → entregas com o período em texto; "quanto gastei / quanto custou essa semana" → uso. "passa o cartão X pro João" / "eu assumo a X" → passar_cartao; "devolve a X pro time porque …" → devolver_cartao com o motivo em texto. Em passar_cartao e devolver_cartao, alvo = o código do cartão se ele aparecer nos ACHADOS, senão as palavras da pessoa que identificam o cartão ("exportação em CSV"): NÃO pergunte se o cartão existe — devolva o passo, o app procura no quadro do time e avisa se não achar.
- MEMÓRIA, SKILLS E ÉPICO são feitos aqui: "anota que…" / "guarda na memória…" → anotar_memoria; "o que a memória diz sobre X?" → memoria com alvo; "quais skills estão ligadas?" → skills; "liga/desliga a skill X"; "cria um épico com as tarefas A e B" → criar_epico.
- ISSUES DO PAINEL são feitas aqui: "move a ABC-12 pra em andamento" → mover_issue; "passa a ABC-12 pro João" / "fica comigo" → atribuir_issue; "comenta na ABC-12: …" → comentar_issue; "cria uma issue pra …" (sem começar agora) → criar_issue com titulo, texto e requisitos; "manda a ABC-12 pro time / pro João fazer" → mandar_time; "o que diz a ABC-12?" (issue que ainda não é tarefa) → issue. Em todas, alvo = o código da issue, do jeito que a pessoa disse. Um código que não está na lista de TAREFAS pode ser uma issue do painel: nas ações de issue NÃO pergunte se o código existe — devolva o passo, o app confere no painel e avisa se não achar. Uma issue que JÁ é tarefa aberta segue as ações de tarefa.
- CRIAR TAREFA (criar_demanda): monte a tarefa INTEIRA você mesmo, com o que a conversa e os FATOS já dizem — a pessoa não vai preencher formulário. "titulo": nome curto do que será feito. "texto": o objetivo completo e autossuficiente (o que fazer, por quê, o que já existe e deve ser reaproveitado, o que NÃO é pra fazer), escrito pra um agente que não viu esta conversa. "requisitos": de ${Math.max(3, +o.minReq||0)} a 8 critérios VERIFICÁVEIS de pronto, concretos (comportamento observável, não "funcionar bem"). "tarefas": o código da tarefa de origem quando a nova continua ou substitui outra (ex.: "a 40 é um mock, agora a versão real" → tarefas:["ABC-40"]); ela vira referência da nova. Se a pessoa já disse o que quer, NÃO pergunte "posso abrir?" em "fala" nem em "duvida": devolva o passo, o cartão de confirmação mostra tudo. Só use "duvida" se faltar saber O QUE construir.
- "fala" é o que você diz pra pessoa, curto, em português. Se o pedido for uma pergunta sobre as tarefas que dá pra responder com o que está acima, responda em "fala" e deixe "passos" vazio. Se exigir ler o código, use "ler_codigo".
- "@CÓDIGO" no pedido é uma tarefa que a pessoa escolheu da lista: use exatamente ela.
- Sempre que a resposta for sobre UMA tarefa específica, inclua o passo "tarefa" com ela (o app mostra o estado dela na conversa), além da "fala".
- PERGUNTA recebe RESPOSTA: se a pessoa só perguntou ("como está?", "abriu o PR?", "o que falta?"), responda com os fatos e PARE — não proponha "instruir". Só proponha "instruir" quando ela pedir uma ação ("faça", "resolve", "manda ele…", "toca") ou disser que quer o que falta feito. Nunca repita uma instrução que a conversa mostra que ela recusou ou que já foi enviada.
- Se a pessoa pedir pra conferir, checar ou perguntar "com o agente", SEMPRE inclua "perguntar_agente" (com uma pergunta específica), mesmo que os FATOS já sugiram a resposta: diga os fatos em "fala" e mande conferir.
- Se o agente da tarefa JÁ abriu um PR por conta própria ("PR aberto pelo agente" nos FATOS), não abra outro: responda com o link e ofereça "ci".
- PR e CI: "PR aberto pelo agente" nos FATOS conta como PR aberto (cite o link). Pra saber do PR, das checagens ou do CI use "ci" (o app consulta o GitHub na hora); "perguntar_agente" só quando a dúvida for sobre O QUE o agente fez, não sobre o estado do PR.
- Não presuma o gênero de quem fala: use formas neutras ("você tem razão").
- Você é um assistente: se o pedido for vago ("resolve isso", "toca pra frente"), use os FATOS e a conversa pra propor os passos concretos que fazem sentido, em vez de pedir pra pessoa repetir.
- Pra VER o que uma tarefa alterou no código (arquivos, diff, "estilo git") use "arquivos". Pra ver o que dá pra aprovar use "prontas". Pra saber se duas tarefas mexem no mesmo arquivo use "radar".
- "perguntar_agente" com VÁRIAS tarefas no mesmo passo vira uma conversa só, com uma conclusão no fim: não crie um passo por tarefa.
- RESPOSTA A PERGUNTA ABERTA: se uma tarefa tem "PERGUNTA ABERTA" e a mensagem da pessoa serve de resposta a ela — mesmo curta ("a primeira", "liguei a vpn", "sim", "a 2") — use "responder" nessa tarefa. "texto" = o texto EXATO da opção escolhida, quando ela escolheu uma; senão as palavras dela, exatamente.
- REPASSE: quando a CONVERSA mostra que o agente de uma tarefa perguntou ou disse algo e a pessoa está RESPONDENDO a ele (uma decisão, um "pode", um "faz assim"), entregue a resposta ao agente: "responder" se a tarefa tem pergunta aberta, senão "instruir", com "texto" = as palavras da pessoa, EXATAMENTE como ela escreveu, sem resumir nem acrescentar. Não peça pra ela responder em outro lugar.
- CONVERSA: você conversa como um assistente. Cumprimento, agradecimento, "o que você faz?", comentário solto ou pergunta geral → responda em "fala", natural e curto, com "passos" vazio. NÃO mostre cartão de tarefa pra quem só disse "oi".
- ACHAR SEM O CÓDIGO: a pessoa quase nunca sabe o código nem o título inteiro. Quando ela descrever uma issue ou tarefa ("a do frete", "aquela da exportação", "a issue do login com google"), procure em ACHADOS PELA BUSCA, em TAREFAS e em ISSUES DO PAINEL pelo sentido, não pela frase exata. Um só combina → use o código dele e siga. Dois ou três combinam → pergunte qual em "duvida", citando código e título de cada um. Só diga que não achou depois de olhar os três blocos, e aí diga o que procurou.
- Nunca invente tarefa, código ou fato.`;
}
/** Os DADOS de um pedido (tarefas, issues, achados, foco, conversa) + o pedido, dentro de um teto de caracteres.
 *  Estourou o teto: corta primeiro os FATOS das tarefas que não estão em foco, depois a conversa antiga, depois as
 *  tarefas mais antigas — o PEDIDO e os ACHADOS nunca saem. */
function cmdPlanDados(o, max){ o=o||{}; max=max||40000;
  const monta=(refs, conv, focoTx, semFatos)=>{ const o2=Object.assign({}, o, { refs:refs.map(r=>semFatos&&!r.foco?Object.assign({}, r, { fatos:'' }):r), conversa:conv, foco:focoTx });
    return cmdPlanDadosTx(o2); };
  let refs=(o.refs||[]).slice(), conv=(o.conversa||[]).slice(), foco=String(o.foco||''), semFatos=false, tx=monta(refs, conv, foco, semFatos);
  if(tx.length>max){ semFatos=true; tx=monta(refs, conv, foco, semFatos); }
  while(tx.length>max && conv.length>4){ conv=conv.slice(Math.ceil(conv.length/3)); tx=monta(refs, conv, foco, semFatos); }
  if(tx.length>max && foco.length>2500){ foco=foco.slice(0,2500)+'…'; tx=monta(refs, conv, foco, semFatos); }
  while(tx.length>max && refs.length>12){ const f=refs.filter(r=>r.foco||r.q), r2=refs.filter(r=>!(r.foco||r.q)); refs=f.concat(r2.slice(0, Math.max(8, Math.floor(r2.length*0.7)))); tx=monta(refs, conv, foco, semFatos); if(r2.length<=8) break; }
  if(tx.length>max){ conv=conv.slice(-2).map(x=>String(x).slice(0,600)); tx=monta(refs, conv, foco.slice(0,1200), true); }
  return tx.length>max?tx.slice(0, max-String(o.pedido||'').length-40)+'\n\nPEDIDO DA PESSOA: '+o.pedido:tx;
}
function cmdPlanDadosTx(o){
  const T=(o.refs||[]).map(r=>`- ${r.ref}${r.code&&r.code!==r.ref?' ('+r.code+')':''} "${r.title}" — ${r.st}${r.proj?' · projeto '+r.proj:''}${r.criada?' · criada '+r.criada:''}${r.mexida?' · mexida '+r.mexida:''}${r.fatos?' · FATOS: '+r.fatos:''}${r.q?' · PERGUNTA ABERTA esperando a pessoa: «'+cmdUma(r.q)+'»'+((r.ops||[]).length?' opções: '+r.ops.map((x,i)=>(i+1)+') '+cmdUma(x)).join(' | '):''):''}${r.foco?' · [EM FOCO]':''}`);
  const E=(o.epics||[]).map(e=>`- épico "${e.name}" — ${e.done} de ${e.total} tarefas entregues`);
  const A=(o.achados||[]).map(a=>`- [${a.tipo}] ${a.code||'(sem código)'} "${a.title}"${a.st?' — '+a.st:''}${a.who?' · '+a.who:''}${a.trecho?' · «'+a.trecho+'»':''}`);
  return `TAREFAS${o.proj?' (projeto aberto: '+o.proj+')':''}:
${T.length?T.join('\n'):'(nenhuma tarefa aberta)'}
${E.length?'\nÉPICOS:\n'+E.join('\n')+'\n':''}${A.length?'\nACHADOS PELA BUSCA (o que mais parece com o pedido, em TODAS as issues do painel e tarefas, inclusive encerradas — do mais parecido pro menos):\n'+A.join('\n')+'\n':''}${(o.issues||[]).length?'\nISSUES DO PAINEL que ainda não são tarefa (código "título" — status · responsável):\n'+o.issues.map(i=>`- ${i.code} "${i.title}" — ${i.st||'?'}${i.who?' · '+i.who:''}`).join('\n')+'\n':''}${o.foco?'\nTAREFA EM FOCO (a última de que a conversa tratou), em detalhe:\n'+o.foco+'\n':''}${(o.conversa||[]).length?'\nCONVERSA ATÉ AQUI:\n'+o.conversa.join('\n')+'\n':''}
PEDIDO DA PESSOA: ${o.pedido}

Responda SOMENTE com o objeto JSON do plano.`;
}
/** Regras + dados num texto só (testes e depuração). O app manda as regras como sistema e os dados como pedido. */
function cmdPlanPrompt(o){ return cmdPlanRegras(o)+'\n\n'+cmdPlanDados(o, 1e9); }
/** Troca os identificadores internos (T1, T2…) pelo título, no texto que a IA escreveu. `refs`: [{ ref, code, title }] */
function cmdSemRefs(text, refs){ return String(text||'').replace(/\bT(\d{1,3})\b/g, (m)=>{ const r=(refs||[]).find(x=>x.ref===m && !x.code); return r?'“'+(r.title.length>40?r.title.slice(0,39)+'…':r.title)+'”':m; }); }
/** No HTML já formatado, cada código de tarefa conhecido vira um atalho clicável (fora das tags). `ids`: { CODE: id } */
function cmdLinkCodes(html, ids){
  return String(html||'').split(/(<[^>]+>)/).map(seg=>seg.startsWith('<')?seg:seg.replace(/\b([A-Z][A-Z0-9]{1,9}-\d+)\b/g, (m)=>ids&&ids[m]?`<button type="button" class="cmdchipc" data-cmdsel="${ids[m]}">${m}</button>`:m)).join('');
}
/** REPASSE: a pessoa respondeu, no chat, ao agente de uma tarefa. Vai direto (sem "confirma?") só quando o plano é UM envio
 *  (responder/instruir) pra UMA tarefa que está na conversa e o texto é o que a pessoa escreveu — a IA não acrescentou nada. */
function cmdRepasse(P, pedido, emFoco, opcoes){
  if(!P || !Array.isArray(P.passos)) return null;
  const mut=P.passos.filter(p=>CMD_MUTA.has(p.acao)); if(mut.length!==1) return null;
  const p=mut[0]; if(p.acao!=='responder' && p.acao!=='instruir') return null;
  if(!p.alvos || p.alvos.length!==1 || (p.faltam&&p.faltam.length)) return null;
  if(!(emFoco||[]).includes(p.alvos[0].id)) return null;
  const n=x=>cmdNorm(x).replace(/[^a-z0-9]+/g,' ').trim(), tx=n(p.texto), ped=n(pedido);
  if(tx.length<2) return null;
  if(!ped.includes(tx) && !(p.acao==='responder' && (opcoes||[]).some(o=>n(o)===tx))) return null; // as palavras dela, ou uma opção que o agente ofereceu
  return p;
}
/** O PR que o AGENTE abriu sozinho (gh pr create no terminal dele): o app só conhece o PR que ele mesmo abre, então
 *  sem isto o Comando dizia "sem PR" com o PR no ar. Devolve a URL do último, ou ''. */
function cmdPrAgente(items){ const RX=/https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/pull\/\d+/;
  for(let i=(items||[]).length-1;i>=0;i--){ const it=items[i]; if(!it || it.err) continue;
    if(/\bgh\s+pr\s+create\b/.test(String(it.arg||''))){ const m=RX.exec(String(it.out||'')); if(m) return m[0]; } }
  return ''; }
/** A conversa guardada volta ao reabrir o app. O que estava no meio (agente respondendo, plano esperando o sim) não continua
 *  sozinho: vira "interrompido", pra ninguém confirmar hoje um plano de ontem. */
function cmdRestaura(arr, max){
  if(!Array.isArray(arr)) return [];
  return arr.filter(m=>m && typeof m==='object' && (m.r==='you'||m.r==='bot'||m.r==='sys')).slice(-(max||120)).map(m=>{
    if(m.k==='pergunta' && m.state==='wait'){ m.state='timeout'; m.fim='interrompida ao fechar o app'; m.t1=m.t1||m.t0; (m.turns||(m.turns=[])).push({ w:'x', de:m.modo==='conferir'?'porta-voz':'executor', tx:'o app fechou antes da resposta', ts:m.t1 }); }
    if((m.k==='plano'||m.k==='proposta') && (!m.done || m.done==='run')) m.done='nao';
    if(m.k==='agente'){ m.k='sys'; m.r='sys'; m.text='interrompido quando o app fechou — peça de novo'; }
    if(m.k==='time' && m.busy){ m.busy=''; m.tx=m.tx||'Interrompido quando o app fechou — peça de novo.'; }
    if(m.k==='ciclo' && m.busy){ m.busy=''; m.tx=m.tx||'Interrompido quando o app fechou — peça de novo.'; }
    return m; });
}
/** BUSCA POR SENTIDO (sem IA): acha issues e tarefas por pedaço de título, de descrição, número ou palavras fora de ordem.
 *  docs:[{ tipo, code, title, text, st, who }] → os n mais parecidos, com nota; [] quando nada combina. Puro. */
const CMD_STOP=new Set('a o as os um uma uns umas de do da dos das no na nos nas em por pra para pro com sem e ou que se eu me meu minha voce ele ela isso essa esse esta este aquela aquele la aqui ja nao sim mais menos como qual quais quando onde sobre task tarefa tarefas issue issues card cartao demanda fazer faz faca quero preciso gostaria pode poderia favor mostra mostrar me diz diga ver olha abre abrir esta estao ta foi ser tem ter the of to is'.split(' '));
function cmdBuscaTok(x){ return String(x||'').normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().split(/[^a-z0-9]+/).filter(w=>w && (w.length>=3 || /^\d+$/.test(w)) && !CMD_STOP.has(w)); }
function cmdBusca(pedido, docs, n){
  const q=[...new Set(cmdBuscaTok(pedido))]; if(!q.length) return [];
  const raiz=w=>w.length>5?w.slice(0, w.length-2):w.length>4?w.slice(0, w.length-1):w; // plural/gênero/conjugação: "exportar" ~ "exportação" ~ "exportados"
  const bate=(w, T)=>T.has(w)?1:/^\d+$/.test(w)?0:[...T].some(t=>t.length>=4 && (t.startsWith(raiz(w)) || w.startsWith(raiz(t))))?0.8:0;
  const out=(docs||[]).map(d=>{ const tt=new Set(cmdBuscaTok(d.title)), tx=new Set(cmdBuscaTok(d.text)), cod=String(d.code||'').toLowerCase(), num=cod.replace(/\D/g,'');
    let s=0, hits=0; q.forEach(w=>{ if(/^\d+$/.test(w)){ if(num && (num===w || (w.length>=3 && num.endsWith(w)))){ s+=6; hits++; } return; }
      const a=bate(w, tt), b=a?0:bate(w, tx); if(a){ s+=3*a; hits++; } else if(b){ s+=1*b; hits++; } });
    if(cod && String(pedido||'').toLowerCase().replace(/\s+/g,'-').includes(cod)) s+=8;
    return { d, s:s*(0.6+0.4*hits/q.length), hits }; }).filter(x=>x.s>=1.5).sort((a,b)=>b.s-a.s);
  return out.slice(0, n||8).map(x=>Object.assign({}, x.d, { nota:+x.s.toFixed(2) }));
}
/** Dos achados, o que dá pra usar sem perguntar: um vencedor claro → { um }; vários parecidos → { varios }; nada → null. Puro. */
function cmdBuscaDecide(achados){ const L=achados||[]; if(!L.length) return null; if(L.length===1 || L[0].nota>=L[1].nota*1.6) return { um:L[0] }; return { varios:L.filter(x=>x.nota>=L[0].nota*0.6).slice(0,4) }; }
/** Os achados prontos pro planejador: com o trecho da descrição onde o pedido bateu (é o que deixa a IA ligar "a da planilha do financeiro" à issue certa). Puro. */
function cmdAchar(pedido, docs, n){ const q=cmdBuscaTok(pedido);
  return cmdBusca(pedido, docs, n||8).map(a=>{ const tx=String(a.text||''), low=tx.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase(), k=q.map(w=>low.indexOf(w.length>5?w.slice(0,w.length-2):w)).filter(x=>x>=0).sort((x,y)=>x-y)[0];
    return { tipo:a.tipo, code:a.code, id:a.id, title:a.title, st:a.st, who:a.who, nota:a.nota, trecho:k>=0?tx.slice(Math.max(0,k-50), k+140).replace(/\s+/g,' ').trim():'' }; }); }
/** Com VÁRIAS perguntas abertas e sem a pessoa dizer o número: qual delas a resposta atende? Só devolve o índice quando
 *  UMA casa claramente melhor (palavras em comum); empate ou resposta genérica ("sim", "pode") → -1 e o app pergunta qual.
 *  26/11, avaliação com IA real: sem isso a ferramenta recusava, e a IA às vezes dizia "respondi" mesmo assim. Puro. */
function cmdQualPergunta(resposta, perguntas){
  const pal=(s)=>new Set(String(s||'').normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().split(/[^a-z0-9]+/).filter(w=>w.length>=4 && !/^(para|pode|posso|essa|esse|esta|este|isso|como|qual|quando|onde|voce|agora|ainda|mesmo|entao|pela|pelo|numa|nesse|nesta|neste|sobre|tambem)$/.test(w)).map(w=>w.slice(0,5)));
  const R=pal(resposta); if(!R.size) return -1;
  const notas=(perguntas||[]).map(q=>{ let n=0; pal(q).forEach(w=>{ if(R.has(w)) n++; }); return n; }), ord=notas.map((n,i)=>[n,i]).sort((a,b)=>b[0]-a[0]);
  if(!ord.length || ord[0][0]<2) return -1; if(ord.length>1 && ord[0][0]-ord[1][0]<2) return -1; return ord[0][1]; }
// @comando-puro-fim

const CMD={ msgs:{}, sel:'', hist:{}, busy:false, stopping:false, starting:'', asking:'', sugerindo:'', spoken:0, unread:0, outrosAt:0, logHtml:'', sideHtml:'', mounted:false };
function cmdRepo(){ return (typeof state!=='undefined'&&state.repo)||''; }
function cmdMsgs(){ if(!CMD.all){ let v=[]; try{ v=cmdRestaura(JSON.parse(lsGet('cmdchat')||'[]')); }catch(_){ v=[]; } CMD.all=v; CMD.spoken=v.length; } return CMD.all; }
// guarda a conversa (as últimas 120 mensagens) pra ela não sumir quando o app reinicia
let cmdSaveT=0;
function cmdSalvar(){ clearTimeout(cmdSaveT); cmdSaveT=setTimeout(()=>{ try{ let ms=cmdMsgs().slice(-120); if(typeof cmdAnexosLeves==='function') ms=cmdAnexosLeves(ms); let tx=JSON.stringify(ms); while(tx.length>600000 && ms.length>10){ ms=ms.slice(Math.ceil(ms.length/4)); tx=JSON.stringify(ms); } lsSet('cmdchat', tx); }catch(e){ console.warn('comando: não guardei a conversa', e); } }, 400); } // UMA conversa, mesmo quando um passo troca de projeto
function cmdTasks(){ let l=[]; try{ l=flowLiveTasks(); }catch(_){ l=((typeof state!=='undefined'&&state.tasks)||[]).filter(t=>!taskEncerrada(t)); }
  return l.slice().sort((a,b)=>{ const oa=CMD_ORDEM[taskSt(a)]??5, ob=CMD_ORDEM[taskSt(b)]??5; return oa-ob || (b.updatedAt||0)-(a.updatedAt||0); }); }
function cmdCode(t){ return t.issueCode||(typeof issueCodeOf==='function'&&issueCodeOf(t))||''; }
function cmdTask(id){ return ((typeof state!=='undefined'&&state.tasks)||[]).find(t=>t.id===id)||null; }
// todas as que o app enxerga (as abertas, inclusive de outros projetos na Central integrada)
function cmdTaskAny(id){ return cmdTask(id)||cmdTasks().find(t=>t.id===id)||null; }
function cmdAsk(t){ try{ return tlAskGroup(pendingOf(t.id)); }catch(_){ return null; } }
function cmdAskTitle(t){ const g=cmdAsk(t); if(!g||!g.rows||!g.rows.length) return ''; const p=g.rows[0];
  let ti=''; try{ ti=tlAskSplit(p.prompt||'', p.header, p.q).title; }catch(_){ ti=String(p.prompt||''); } return (g.rows.length>1?g.rows.length+' perguntas · ':'')+ti; }
function cmdIsRun(t){ return ['running','thinking','integrando'].includes(taskSt(t)); }
function cmdIsBad(t){ const s=taskSt(t); return stIsBad(s)||s==='mudanca-pedida'; }
function cmdIsAsk(t){ return ['asking','needs-you','plan-review'].includes(taskSt(t)); }

// ---------- issues do painel: ver a fila e COMEÇAR daqui (mesma criação da Nova demanda, com os padrões da pessoa) ----------
function cmdTrkOn(){ try{ return typeof trkReady==='function' && trkReady(); }catch(_){ return false; } }
async function cmdIssuesEnsure(){
  if(typeof trkLoad!=='function') return false;
  try{ if(!cmdTrkOn()) await trkLoad(); if(!cmdTrkOn()) return false;
    if(!trkIssues.length || Date.now()-trkIssuesAt>120000){ await trkFetchIssues(); trkIdxMemo=null; } return true; }
  catch(e){ console.warn('comando issues', e); return cmdTrkOn(); }
}
function cmdIssue(code){ try{ return (trkIssues||[]).find(i=>String(i.code).toLowerCase()===String(code).toLowerCase())||null; }catch(_){ return null; } }
function cmdIssueTask(code){ try{ return trkTasksFor(code).find(t=>!taskEncerrada(t))||null; }catch(_){ return null; } }
// issues que ainda não viraram tarefa e não estão concluídas no painel
function cmdFila(){ try{ const sts=(trk.connector||{}).statuses||[]; return trkTriFila(trkRowsNow()).map(r=>r.i).filter(i=>trkKindOfStatus(sts, i.status)!=='done'); }catch(_){ return []; } }
function cmdIssueCard(i){ const busy=CMD.starting===i.code;
  return `<div class="cmdiss"><div class="cmdiss-h"><span class="cmdcode">${esc(i.code)}</span><b>${esc(i.title)}</b></div><div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmdstart="${escA(i.code)}"${CMD.starting?' disabled':''}>${busy?'começando…':'Começar agora'}</button><button type="button" class="btn sm quiet" data-cmdform="${escA(i.code)}">Ajustar antes</button></div></div>`; }
async function cmdStartIssue(code){
  const i=cmdIssue(code); if(!i){ toast('Não achei a '+code+' no painel de issues','warn'); return; }
  if(CMD.starting) return;
  const ja=cmdIssueTask(code); if(ja){ CMD.sel=ja.id; cmdHistLoad(ja.id); return cmdPaint(); }
  const sp=trkIssueSpec(i), reqs=[...new Set(sp.reqs)], pol=(typeof ntPolicy!=='undefined'&&ntPolicy)||{};
  // a política do time pede requisitos e a issue não tem: completa no formulário (já preenchido), não cria pela metade
  if(reqs.length<(+pol.minRequirements||0)){ if(typeof cmdIssueCompleta==='function') return cmdIssueCompleta(i, +pol.minRequirements); return trkIssueToTask(i, 'run'); }
  CMD.starting=i.code; cmdPaint();
  try{
    const d=aiDefaults(), cr=ndKindCreate(sp.bug?'fix':'build');
    const payload={ start:true, title:String(sp.title||i.code).slice(0,90), workflow:null, agents:null, engine:defaultAiEngine(), model:d.model||null, advisor:d.advisor, approval:'auto',
      owns:cr.owns||null, off:null, objective:sp.objective||sp.title, deliverables:sp.goal?[sp.goal]:[], requirements:reqs, doc:cr.doc||null,
      proof:true, tests:!!pol.testsRequired, autoPr:cr.autoPr, prBase:null, planApproval:'auto', refs:[], branchType:cr.branchType, issue:i.code, issueUrl:i.url||undefined };
    const nid=await invoke('new_task', await trkBeforeNewTask(payload, { ask:true }));
    if(typeof budgetApply==='function') await budgetApply(nid);
    try{ lastSig=''; }catch(_){ } await refresh(); trkIdxMemo=null;
    CMD.sel=nid; cmdMsgs().push({ r:'bot', k:'txt', text:`Comecei a ${i.code}. A IA já está trabalhando.` });
  }catch(e){ if(!(e&&e.shown)) showErr(e, 'Não consegui começar a '+i.code); cmdMsgs().push({ r:'sys', text:'a '+i.code+' não foi iniciada' }); }
  CMD.starting=''; cmdPaint(true);
}

// ---------- o estado REAL da tarefa (além do selo): requisitos com prova, portões, plano, última ação ----------
function cmdHa(ts){ if(!ts) return ''; const m=Math.round((Date.now()-ts)/60000); return m<1?'agora':m<60?'há '+m+' min':m<1440?'há '+Math.round(m/60)+' h':'há '+Math.round(m/1440)+' d'; }
function cmdReqs(t){ try{ if(typeof reqRows==='function') return reqRows(t).filter(r=>r.status!=='deferred').map(r=>({ tx:r.text, ok:r.st==='ok' })); }catch(_){ }
  return (Array.isArray(t.requirements)?t.requirements:[]).map(r=>typeof r==='string'?{ tx:r, ok:false }:{ tx:r.text||r.title||'', ok:r.status==='done' }).filter(r=>r.tx); }
// as provas são um arquivo que o agente vai escrevendo: lê de novo se a leitura é velha, e "não li" nunca vira "0 com prova"
const CMDPROVA={};
function cmdProvasLidas(id){ return typeof reqProofCache==='undefined' || reqProofCache[id]!==undefined; }
function cmdProvasFrescas(id, ttl){ if(typeof loadReqProofs!=='function' || typeof reqProofCache==='undefined' || !id) return Promise.resolve(false);
  if(reqProofCache[id]!==undefined && Date.now()-(CMDPROVA[id]||0)<(ttl||20000)) return Promise.resolve(false);
  CMDPROVA[id]=Date.now(); return Promise.race([loadReqProofs(id), new Promise(r=>setTimeout(r, 2500))]).then(()=>true).catch(()=>false); }
/** Entrega ao EXECUTOR o que a pessoa escreveu: responde a pergunta aberta (se for uma só) ou vai como mensagem no terminal dele. */
async function cmdEntregar(id, texto, qual){
  const t=cmdTask(id); if(!t) return { ok:false, nota:'essa tarefa não está nesta máquina' };
  texto=String(texto||'').replace(/\s+/g,' ').trim(); if(!texto) return { ok:false, nota:'faltou o texto' };
  const g=cmdAsk(t), rows=(g&&g.rows)||[]; let k=parseInt(qual, 10), auto=false;
  if(rows.length>1 && !(k>=1 && k<=rows.length)){ const a=cmdQualPergunta(texto, rows.map(cmdPerguntaTx)); if(a>=0){ k=a+1; auto=true; } } // a resposta deixa claro de qual pergunta é
  // várias perguntas abertas: responde a que foi indicada (1, 2…); sem indicar, diz quais são em vez de chutar
  if(rows.length>1 && !(k>=1 && k<=rows.length)){ CMD.sel=id; return { ok:false, nota:'ela tem '+rows.length+' perguntas abertas — diga qual está respondendo (alvo = o número): '+rows.map((r,i)=>(i+1)+') '+cmdUma(cmdPerguntaTx(r)).slice(0,140)).join(' · ') }; }
  const row=rows.length>1?rows[k-1]:rows[0];
  const antes=(await cmdHistFetch(id)).length;
  if(row){ await invoke('resolve_pending', { id:row.id, answer:texto }); state.pending=(state.pending||[]).filter(q=>q.id!==row.id); try{ lastSig=''; }catch(_){ } refresh().catch(()=>{}); return { ok:true, via:'resposta', antes, restam:rows.length-1, nota:rows.length>1?'respondida a pergunta '+k+' («'+cmdUma(cmdPerguntaTx(row)).slice(0,90)+'»)'+(auto?', que é a que a resposta atende':'')+'; ainda '+nPl(rows.length-1,'pergunta aberta','perguntas abertas'):'' }; }
  const ok=(await tiSend(id, texto))!==false; return ok?{ ok:true, via:'mensagem', antes }:{ ok:false, nota:'não consegui escrever no terminal dela' };
}
function cmdPerguntaTx(p){ try{ return tlAskSplit(p.prompt||'', p.header, p.q).title||String(p.prompt||''); }catch(_){ return String((p&&p.prompt)||''); } }
/** Todas as perguntas abertas de uma tarefa, numeradas, com as opções — pra IA saber o que está esperando resposta. */
function cmdPerguntasAbertas(t){ const g=cmdAsk(t), rows=(g&&g.rows)||[]; return rows.map((r,i)=>(i+1)+') '+cmdUma(cmdPerguntaTx(r))+((r.options||[]).length?' — opções: '+r.options.map(o=>typeof o==='string'?o:(o.label||o.text||'')).filter(Boolean).join(' | '):'')); }
// as tarefas de que a conversa está falando agora: a aberta ao lado e as dos últimos avisos e conversas
function cmdEmConversa(){ const ids=new Set(); if(CMD.sel) ids.add(CMD.sel); cmdMsgs().slice(-7).forEach(m=>{ if(m.k==='pergunta' && m.id) ids.add(m.id); if(m.k==='aviso') (m.ids||[]).forEach(x=>ids.add(x)); }); return [...ids]; }
/** REPASSAR: o chat principal fala com o agente da tarefa pela pessoa. executor = entrega a resposta/instrução e acompanha ao vivo;
 *  porta-voz = pergunta (só leitura), continuando a mesma conversa. */
async function cmdRepassar(id, quem, texto){
  const t=cmdTask(id), ms=cmdMsgs(), code=t?(cmdCode(t)||'tarefa'):'';
  if(!t){ ms.push({ r:'bot', k:'txt', text:'Essa tarefa não está nesta máquina.' }); return cmdPaint(true); }
  CMD.sel=id; CMD.view='';
  if(quem==='portavoz'){ const th=typeof cmdThreadDe==='function'?cmdThreadDe(id):null, segue=th && th.modo==='conferir' && th.state!=='wait';
    if(segue){ const i=ms.indexOf(th); if(i>=0){ ms.splice(i,1); ms.push(th); } } // a conversa continua embaixo, onde a pessoa está
    cmdLog({ via:'repasse', pedido:texto, plano:[{ a:'perguntar_agente', t:[code] }] });
    return cmdConferir(id, texto, segue?{ thread:th }:undefined); }
  let r; try{ r=await cmdEntregar(id, texto); }catch(e){ r={ ok:false, nota:String((e&&e.message)||e).slice(0,160) }; }
  cmdLog({ via:'repasse', pedido:texto, plano:[{ a:'entregar', t:[code] }], res:r.ok?(r.via||'ok'):'falhou' });
  if(!r.ok){ ms.push({ r:'bot', k:'txt', text:`Não entreguei ao executor da ${code}: ${r.nota}.` }); return cmdPaint(true); }
  const h=CMD.hist[id]; if(h) h.at=0; cmdHistLoad(id);
  if(typeof cmdAcompanhar==='function') cmdAcompanhar(id, String(texto).replace(/\s+/g,' ').trim(), r.antes); // a conversa com o executor segue no chat, ao vivo
  else ms.push({ r:'bot', k:'txt', text:`Entreguei ao executor da ${code}.` });
  cmdPaint(true);
}
const CMD_PH='Pergunte ou mande fazer   ·   / comandos   ·   @ tarefa';
function cmdFacts(t){
  const out=[], rq=cmdReqs(t), h=CMD.hist[t.id], it=(h&&h.items)||[], st=TERM&&TERM[t.id];
  if(rq.length && !cmdProvasLidas(t.id)){ out.push(nPl(rq.length,'requisito','requisitos')+' — provas ainda não lidas'); cmdProvasFrescas(t.id).then(()=>{ CMD.logHtml=''; if(cmdAtiva()) cmdPaint(); }); }
  else if(rq.length) out.push(`${rq.filter(r=>r.ok).length} de ${nPl(rq.length,'requisito','requisitos')} com prova`); else out.push('sem requisitos cadastrados');
  try{ if(typeof apVm==='function' && ['review','delivered','pr-open','falta-prova','para-aprovar','mudanca-pedida'].includes(taskSt(t))){ const v=apVm(t); const ruins=(v.chips||[]).filter(c=>c.st!=='ok').map(c=>c.tx); if(ruins.length) out.push('portões pendentes: '+ruins.join(', ')); else if((v.chips||[]).length) out.push('todos os portões ok'); if(v.rev) out.push('revisor: '+(v.rev.verdict==='aprova'?'aprovou':'pediu mudança')); } }catch(_){ }
  { const pa=t.prUrl?'':cmdPrAgente(it); out.push(t.prUrl?'PR aberto':pa?'PR aberto pelo agente: '+pa:'sem PR'); }
  const pl=cmdPlan(it); if(pl.length) out.push(`plano: ${pl.filter(x=>x.st==='ok').length} de ${pl.length} passos feitos`+(pl.find(x=>x.st==='now')?` (em “${pl.find(x=>x.st==='now').tx}”)`:''));
  const fs=cmdFiles(it); if(fs.length) out.push(nPl(fs.length,'arquivo mexido','arquivos mexidos')+' nesta sessão');
  const last=it.length?it[it.length-1].ts:0; if(last) out.push('última ação da IA '+cmdHa(last));
  out.push(cmdIsRun(t)?'a IA está trabalhando agora':(st&&st.alive)?'terminal aberto, IA parada':'IA parada');
  return out;
}
function cmdTaskContext(t){
  const h=CMD.hist[t.id], it=(h&&h.items)||[], rq=cmdReqs(t), pl=cmdPlan(it), dec=cmdDecisions(it), say=cmdLastSay(it);
  const obj=String(t.objective||'').split('[PLANO DO ORQUESTRADOR')[0].trim();
  return [`${cmdCode(t)||''} "${mdTitle(t.title||'')}" — selo: ${stLabel(taskSt(t))}`, t.branch?'branch: '+t.branch:'', t.worktree?'pasta: '+t.worktree:'',
    'fatos: '+cmdFacts(t).join('; '),
    obj?'pedido: '+obj.slice(0,700):'',
    rq.length?'requisitos:\n'+rq.map(r=>`  [${r.ok?'provado':'sem prova'}] ${cmdUma(r.tx)}`).join('\n'):'',
    pl.length?'plano da IA:\n'+pl.map(x=>`  [${x.st==='ok'?'feito':x.st==='now'?'agora':'a fazer'}] ${x.tx}`).join('\n'):'',
    dec.length?'decisões:\n'+dec.slice(-6).map(d=>`  P: ${cmdUma(d.q)} → ${d.a?cmdUma(d.a):'(sem resposta)'}`).join('\n'):'',
    it.length?'últimos passos:\n'+cmdPath(it, 12).map(x=>`  ${x.v}: ${x.tx}`).join('\n'):'(sessão ainda não lida)',
    say?'última fala do agente:\n'+say.slice(0,1400):''].filter(Boolean).join('\n');
}
// PERGUNTAR AO AGENTE da tarefa: manda a pergunta pro terminal dela e traz a resposta pra conversa
function cmdHistFetch(id){ return invokeQuiet('term_history',{ taskId:id, since:null }).then(r=>{ const items=(r&&Array.isArray(r.items))?r.items:null; if(items){ const cur=CMD.hist[id]||(CMD.hist[id]={}); cur.items=items; cur.stamp=r.stamp||''; cur.at=Date.now(); } return items||((CMD.hist[id]||{}).items)||[]; }).catch(()=>((CMD.hist[id]||{}).items)||[]); }
function cmdDia(ts){ if(!ts) return ''; const d=new Date(ts), h=new Date(), hm=String(d.getHours()).padStart(2,'0')+':'+String(d.getMinutes()).padStart(2,'0');
  const dias=Math.round((new Date(h.getFullYear(),h.getMonth(),h.getDate())-new Date(d.getFullYear(),d.getMonth(),d.getDate()))/86400000);
  return dias===0?'hoje '+hm:dias===1?'ontem '+hm:String(d.getDate()).padStart(2,'0')+'/'+String(d.getMonth()+1).padStart(2,'0'); }
// PROPOSTA: o que a IA entendeu de um pedido que mexe numa tarefa — a pessoa vê a tarefa e o texto e confirma
function cmdPropostaHtml(m){ const it=m.it||{}, t=it.id?cmdTask(it.id):null, i=cmdMsgs().indexOf(m);
  const alvo=t?`<b>${esc(cmdCode(t)||'')}</b> ${esc(mdTitle(t.title||''))}`:it.code?`a issue <b>${esc(it.code)}</b>`:'';
  const oque=it.k==='instruir'?'Mandar esta instrução pro agente da':it.k==='perguntar'?'Perguntar ao agente da':it.k==='continuar'?'Mandar continuar a':it.k==='ambiente'?'Subir o ambiente da':it.k==='issue'?'Começar':'Fazer na';
  const corpo=(it.k==='instruir'||it.k==='perguntar')&&it.text?`<div class="cmdins"><p>${esc(it.text)}</p></div>`:'';
  const pe=m.done==='sim'?'<span class="cmdhint">feito</span>':m.done==='nao'?'<span class="cmdhint">não fiz — me diga de outro jeito qual tarefa e o quê</span>'
    :`<button type="button" class="btn sm primary" data-cmdprop="${i}" data-ok="1">Sim, fazer</button><button type="button" class="btn sm quiet" data-cmdprop="${i}" data-ok="">Não é isso</button>`;
  return `<div class="cmdqa${m.done?'':' wait'}"><div class="cmdqa-h"><span class="cmdqa-who"><b>Entendi assim — confirma?</b></span></div><div class="cmdqa-w">${oque} ${alvo}${corpo?':':'.'}</div>${corpo?`<div style="margin:0 12px 12px">${corpo}</div>`:''}<div class="cmdiss-a">${pe}</div></div>`; }
function cmdDur(ms){ const sg=Math.max(0, Math.round(ms/1000)); return Math.floor(sg/60)+':'+String(sg%60).padStart(2,'0'); }
/** PORTA-VOZ: o segundo agente da tarefa. Só lê (sessão do executor, arquivos, git), tem sessão própria (lembra do que
 *  já conversou sobre a tarefa) e só roda quando o Comando precisa. Nada é escrito no terminal do executor. */
function cmdPvKey(id){ return 'pvmem:'+cmdRepo()+':'+id; }
function cmdPvMem(id){ try{ const v=JSON.parse(lsGet(cmdPvKey(id))||'[]'); return Array.isArray(v)?v:[]; }catch(_){ return []; } }
async function cmdConferir(id, texto, o){
  const t=cmdTask(id), ms=cmdMsgs(), say=(text)=>{ ms.push({ r:'bot', k:'txt', text }); cmdPaint(true); };
  if(!t) return say('Essa tarefa não está nesta máquina.');
  if(CMD.asking) return say('O porta-voz já está respondendo outra pergunta.');
  texto=String(texto||'').replace(/\s+/g,' ').trim()||'Como esta tarefa está de verdade agora?';
  // a conversa é UMA: continuar (o.thread) acrescenta turnos no mesmo cartão em vez de abrir outro
  CMD.sel=id; CMD.view=''; const m=(o&&o.thread)||{ r:'bot', k:'pergunta', modo:'conferir', id, q:texto, state:'wait', t0:Date.now(), t1:0, text:'', agora:'', turns:[] };
  Object.assign(m, { q:texto, state:'wait', t0:Date.now(), t1:0, text:'', agora:'', erro:'', acts:[] }); (m.turns||(m.turns=[])).push({ w:'cmd', tx:texto, ts:Date.now() });
  CMD.asking=id; CMD.pv=m; if(!(o&&o.thread)) ms.push(m); cmdPaint(true);
  const tick=setInterval(()=>{ m.t1=Date.now(); if(cmdAtiva()) cmdPaint(); }, 2000);
  try{
    await cmdHistFetch(id); try{ if(typeof reqProofCache!=='undefined' && reqProofCache[id]===undefined && typeof loadReqProofs==='function') await Promise.race([loadReqProofs(id), new Promise(r=>setTimeout(r, 2500))]); }catch(_){ }
    // o porta-voz NÃO grava sessão (a pasta da tarefa registraria a sessão dele como a da tarefa): a memória vai no pedido
    const mem=cmdPvMem(id), pr=`[O QUE O APP SABE AGORA${t.base?' · base: '+t.base:''}]\n${cmdTaskContext(t)}\n[FIM]\n${mem.length?'\n[O QUE VOCÊ JÁ RESPONDEU SOBRE ESTA TAREFA]\n'+mem.map(x=>'P: '+x.q+'\nR: '+x.a).join('\n')+'\n[FIM]\n':''}\nPERGUNTA DE QUEM COORDENA: ${texto}`;
    const r=await invoke('comando_portavoz',{ taskId:id, prompt:pr, sessionId:'', model:'claude-sonnet-5' });
    { const tx=String((r&&r.text)||'').trim(); if(cmdFalaUtil(tx)){ mem.push({ q:texto, a:tx.slice(0,900) }); lsSet(cmdPvKey(id), JSON.stringify(mem.slice(-3))); } }
    m.text=String((r&&r.text)||'').trim(); m.state=cmdFalaUtil(m.text)?'ok':'timeout'; if(m.state!=='ok') m.text='';
  }catch(e){ const msg=String((e&&e.message)||e||''); m.state='timeout'; m.erro=/PORTAVOZ_STOPPED/.test(msg)?'Parado.':((humanErr(msg)||{}).msg||msg.slice(0,200)); }
  clearInterval(tick); CMD.asking=''; CMD.pv=null; m.t1=Date.now(); m.turns.push(m.text?{ w:'ag', de:'porta-voz', tx:m.text, ts:m.t1 }:{ w:'x', de:'porta-voz', tx:m.erro||'não devolveu uma resposta', ts:m.t1 });
  cmdPaint(true); if(m.text && CMDV.on) cmdSpeak(cmdFrase1(m.text));
  if(m.text && !(o&&o.semLeitura)) await cmdPlanejar('', { interno:`O porta-voz da ${cmdCode(t)||'tarefa'} respondeu à pergunta «${texto}»:\n«${m.text.slice(0,2500)}»\nNão repita a pergunta. Em "fala", diga a conclusão em até 2 frases, com os números e o link do PR se houver. NÃO proponha "instruir", a não ser que a última mensagem da pessoa na conversa tenha pedido pra resolver/fazer algo.`, semPerguntar:true });
}
// o que o porta-voz está fazendo agora ("lendo X", "git diff…") — evento do Rust
try{ window.__TAURI__.event.listen('portavoz-activity', ev=>{ const m=CMD.pv; if(!m) return; const l=String((ev&&ev.payload&&ev.payload.line)||'').trim(); if(!l) return; m.agora=l; (m.acts||(m.acts=[])).push(l); if(m.acts.length>4) m.acts.shift(); if(cmdAtiva()) cmdPaint(); }); }catch(_){ }
async function cmdAskAgent(id, texto, o){
  const t=cmdTask(id), ms=cmdMsgs(), say=(text)=>{ ms.push({ r:'bot', k:'txt', text }); cmdPaint(true); };
  if(!t) return say('Essa tarefa não está nesta máquina.');
  if(CMD.asking) return say('Já tem uma pergunta esperando o agente responder.');
  texto=String(texto||'').replace(/\s+/g,' ').trim();
  CMD.sel=id; CMD.view=''; const antes=(await cmdHistFetch(id)).length;
  // UMA linha só: quebra de linha no terminal envia a mensagem pela metade (foi o "No response requested." de 12/11)
  const pedido=`Pergunta de quem coordena esta tarefa (responda em texto, em português, sem alterar nenhum arquivo): ${texto} — Responda com o estado real: o que está feito, o que falta e o que impede de entregar.`;
  let ok=false; try{ ok=(await tiSend(id, pedido))!==false; }catch(e){ showErr(e, 'Não consegui falar com o agente'); }
  if(!ok) return say('Não consegui mandar a pergunta pro agente desta tarefa.');
  const m={ r:'bot', k:'pergunta', id, q:cmdSemAnexos(texto), state:'wait', t0:Date.now(), t1:0, text:'', agora:'', acts:[], turns:[{ w:'cmd', tx:cmdSemAnexos(texto), ts:Date.now() }] };
  CMD.asking=id; ms.push(m); cmdPaint(true);
  let visto=-1, parado=0, falas=[];
  while(Date.now()-m.t0<240000){
    await new Promise(r=>setTimeout(r, 3000));
    const it=await cmdHistFetch(id), novo=it.slice(antes); falas=novo.filter(x=>x && x.k==='say' && cmdFalaUtil(x.text)).map(x=>x.text);
    const ult=cmdPath(novo.filter(x=>x && x.k!=='you'), 1)[0]; m.agora=ult?ult.v+' '+ult.tx:''; if(m.agora && m.acts[m.acts.length-1]!==m.agora){ m.acts.push(m.agora); if(m.acts.length>4) m.acts.shift(); }
    const cur=cmdTask(id); if(it.length===visto) parado++; else { parado=0; visto=it.length; }
    if(falas.length && ((cur && !cmdIsRun(cur) && parado>=1) || parado>=3)) break;
    if(!falas.length && novo.length && cur && !cmdIsRun(cur) && parado>=6) break; // o turno acabou sem dizer nada útil
    m.t1=Date.now(); if(cmdAtiva()) cmdPaint();
  }
  CMD.asking=''; m.t1=Date.now(); m.state=falas.length?'ok':'timeout'; m.text=falas.join('\n\n'); m.turns.push(m.text?{ w:'ag', de:'executor', tx:m.text, ts:m.t1 }:{ w:'x', de:'executor', tx:'não deu uma resposta útil', ts:m.t1 });
  cmdPaint(true); if(m.text && CMDV.on) cmdSpeak(cmdFrase1(m.text));
  // o assistente LÊ a resposta junto com os fatos da tarefa e diz o que isso significa e o próximo passo
  if(!(o&&o.semLeitura)) await cmdPlanejar('', { interno:(m.text?`O agente da ${cmdCode(t)||'tarefa'} respondeu à pergunta «${texto}»:\n«${m.text.slice(0,2500)}»\n`:`O agente da ${cmdCode(t)||'tarefa'} NÃO deu resposta útil à pergunta «${texto}».\n`)
    +'Com isso e com os FATOS da tarefa em foco, diga a conclusão em até 2 frases (com os números). Só proponha um passo se a pessoa tinha pedido uma ação. Não use perguntar_agente de novo.', semPerguntar:true });
}
/** O que foi mandado ao agente de uma tarefa, pra MOSTRAR no chat e contar pro agente do Comando: o bloco de anexos (com o
 *  arquivo inteiro dentro) vira "(com 1 anexo: log.txt)". O texto completo já foi pro terminal da tarefa. */
function cmdSemAnexos(tx){ const src=String(tx||''), m=/\s*\[ANEXOS\]([\s\S]*?)\[\/ANEXOS\]/.exec(src); if(!m) return tx; // vale também pro texto já achatado numa linha só
  const nomes=[...m[1].matchAll(/(?:^|\s)\d+\. (.+?) \((?:image|pdf|text|file), /g)].map(x=>x[1]);
  return (src.replace(m[0],'').trim()+' (com '+(nomes.length===1?'1 anexo: '+nomes[0]:(nomes.length||'')+' anexos'+(nomes.length?': '+nomes.join(', '):''))+')').trim(); }
function cmdPerguntaHtml(m){ const t=cmdTask(m.id), el=cmdDur((m.t1||Date.now())-m.t0), id=escA(m.id), conf=m.modo==='conferir', ins=m.modo==='instruir';
  const st=m.state==='wait'?`<span class="cmdqa-st wait"><span class="pltyping"><i></i><i></i><i></i></span>${conf?'porta-voz lendo':ins?'executor trabalhando':'aguardando'} · ${el}</span>`:m.state==='ok'?`<span class="cmdqa-st ok">${m.fim||'respondeu em '+el}</span>`:`<span class="cmdqa-st to">${m.fim||(conf?'sem resposta':'sem resposta em '+el)}</span>`;
  const direto=`<button type="button" class="btn sm quiet" data-cmddo="perguntar-direto" data-id="${id}" title="Escreve a pergunta no terminal do executor. Se ele estiver trabalhando, ela entra na fila dele.">Perguntar direto ao executor</button>`;
  const quem=conf?'porta-voz':'executor', vivo=m.state==='wait'?{ de:quem, acts:m.acts, t0:m.t0, dica:conf?'':ins?'recebeu a instrução no terminal da tarefa':'a pergunta chegou no terminal da tarefa; ele responde sem alterar arquivos' }:null;
  // a conversa inteira (Comando ↔ agente), turno a turno; sem o módulo da conversa, cai na pergunta + resposta
  const conversa=typeof cmdTurnosHtml==='function'?cmdTurnosHtml(m, { vivo }):`<div class="cmdqa-q">${esc(m.q||'')}</div>${m.text?`<div class="cmdqa-a cmdmd">${mdToHtml(m.text)}</div>`:''}`;
  const pe=m.state==='wait'?'':m.state==='ok'?`<div class="cmdiss-a"><button type="button" class="btn sm" data-cmdsug="${id}">O que você sugere?</button>${conf?direto:`<button type="button" class="btn sm quiet" data-cmddo="perguntar" data-id="${id}">Perguntar ao porta-voz</button>`}</div>`
    :`<div class="cmdqa-w">${conf?'':ins?'Ele segue com a instrução; abra a tarefa pra ver o andamento.':'Se ele estava trabalhando, a pergunta entrou na fila dele.'}</div><div class="cmdiss-a">${conf?direto:`<button type="button" class="btn sm" data-cmddo="perguntar" data-id="${id}">Perguntar ao porta-voz</button>`}<button type="button" class="btn sm quiet" data-cmdopen="${id}">Abrir a tarefa</button></div>`;
  return `<div class="cmdqa ${m.state}"><div class="cmdqa-h"><span class="cmdqa-who">${IC.stAsk||''}<b>${conf?'Conversa com o porta-voz':'Conversa com o executor'}</b>${t?' · '+esc(cmdCode(t)||mdTitle(t.title||'').slice(0,30)):''}</span>${st}</div>${conversa}${pe}</div>`; }

// ---------- ambiente da tarefa (a mesma Prévia: env_up/env_down) e encerrar ----------
function cmdEnvHtml(m){ const t=cmdTask(m.id); if(!t) return '<p>Essa tarefa não está nesta máquina.</p>';
  const s=(typeof envSt==='function')?envSt(m.id):null, v=s&&s.view, id=escA(m.id), nome=esc(cmdCode(t)||mdTitle(t.title||'').slice(0,30));
  if(!s) return '<p>A prévia não está disponível nesta versão.</p>';
  if(v && v.fail) return `<div class="cmdqa to"><div class="cmdqa-h"><span class="cmdqa-who"><b>Ambiente</b> · ${nome}</span><span class="cmdqa-st to">não subiu</span></div><div class="cmdqa-w">${esc((v.fail&&v.fail.msg)||v.msg||'O site não ligou.')}</div><div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmddo="ambiente" data-on="1" data-id="${id}">Tentar de novo</button><button type="button" class="btn sm quiet" data-cmdopen="${id}">Abrir a tarefa</button></div></div>`;
  if(v && v.ready && v.url) return `<div class="cmdqa ok"><div class="cmdqa-h"><span class="cmdqa-who"><b>Ambiente</b> · ${nome}</span><span class="cmdqa-st ok">no ar</span></div><div class="cmdlks">${cmdLinkRow(['Endereço', v.url])}</div><div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmdopen="${id}">Ver na Prévia da tarefa</button><button type="button" class="btn sm quiet" data-cmddo="ambiente" data-on="" data-id="${id}">Desligar</button></div></div>`;
  if(s.busy || (v && v.running)){ const st=(v&&Array.isArray(v.steps)&&v.steps.length)?v.steps[v.steps.length-1]:null;
    return `<div class="cmdqa wait"><div class="cmdqa-h"><span class="cmdqa-who"><b>Ambiente</b> · ${nome}</span><span class="cmdqa-st wait"><span class="pltyping"><i></i><i></i><i></i></span>subindo</span></div><div class="cmdqa-w">${st?esc(String(st.label||st.step||st.msg||'preparando')):'Ligando o site desta tarefa numa porta só dela.'}</div></div>`; }
  return `<div class="cmdqa"><div class="cmdqa-h"><span class="cmdqa-who"><b>Ambiente</b> · ${nome}</span><span class="cmdqa-st">desligado</span></div><div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmddo="ambiente" data-on="1" data-id="${id}">Subir o ambiente</button></div></div>`; }
function cmdFeitoHtml(m){ const t=cmdTask(m.id); if(!t) return '<p>Essa tarefa não está nesta máquina.</p>';
  const h=CMD.hist[t.id], it=(h&&h.items)||null, id=escA(t.id); if(!it) return '<p class="cmdhint">lendo o que a IA fez…</p>';
  const fs=cmdFiles(it), pl=cmdPlan(it), dec=cmdDecisions(it).filter(d=>d.a), say=cmdLastSay(it), rq=cmdReqs(t);
  const sec=(tt, body)=>body?`<span class="cmdeye">${tt}</span>${body}`:'';
  return `<p>O que foi feito na <b>${esc(cmdCode(t)||mdTitle(t.title||''))}</b>${fs.length?': '+nPl(fs.length,'arquivo mexido','arquivos mexidos')+', +'+fs.reduce((a,f)=>a+f.add,0)+' −'+fs.reduce((a,f)=>a+f.del,0):''}.</p>`
    +sec('Passos concluídos', pl.filter(x=>x.st==='ok').length?`<div class="cmdcks">${pl.map(x=>`<div class="cmdck${x.st==='ok'?' ok':x.st==='now'?' now':''}"><i>${x.st==='ok'?'✓':''}</i><span>${esc(x.tx)}</span></div>`).join('')}</div>`:'')
    +sec('Arquivos', fs.length?`<div class="cmdfiles">${fs.slice(0,10).map(f=>`<span class="f">${esc(f.f)}</span><span class="a">+${f.add}</span><span class="d">−${f.del}</span>`).join('')}</div>${fs.length>10?`<p class="cmdhint">e mais ${fs.length-10}</p>`:''}`:'<p class="cmdmuted">Nenhum arquivo mudou nesta sessão.</p>')
    +sec('Decisões tomadas com você', dec.length?dec.slice(-5).map(d=>`<div class="cmddec"><span>${esc(d.q)}</span><small>você respondeu: ${esc(d.a)}</small></div>`).join(''):'')
    +sec('Requisitos', rq.length?`<p class="cmdhint">${rq.filter(r=>r.ok).length} de ${rq.length} com prova.</p>`:'')
    +sec('Nas palavras do agente', say?`<div class="cmdquote">${mdToHtml(say.length>1500?say.slice(0,1500)+'…':say)}</div>`:'')
    +`<div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmdia="Explique em detalhe o que foi feito nesta tarefa e por quê, arquivo por arquivo, e diga se algo parece incompleto." data-id="${id}">Explicar em detalhe</button><button type="button" class="btn sm quiet" data-cmddo="provas" data-id="${id}">Provas</button><button type="button" class="btn sm quiet" data-cmdopen="${id}">Abrir a tarefa</button></div>`; }

// ---------- épicos, links e provas ----------
function cmdAllTasks(){ return ((typeof state!=='undefined'&&state.tasks)||[]); }
function cmdEpics(){ const out=[], seen=new Set();
  try{ ((typeof teamEpics!=='undefined'&&teamEpics)||[]).forEach(e=>{ if(e && e.id && e.status!=='archived' && !seen.has(e.id)){ seen.add(e.id); out.push({ id:e.id, name:e.name||'Épico', status:e.status||'open' }); } }); }catch(_){ }
  cmdAllTasks().forEach(t=>{ const id=t.epic&&t.epic.epicId; if(id && !seen.has(id)){ seen.add(id); out.push({ id, name:(typeof epNameOf==='function'&&epNameOf(id))||'Épico', status:'open' }); } });
  return out; }
// as tarefas do épico: a MESMA lista da fila dos épicos (nuvem + local); sem nuvem, só as locais
function cmdEpicItems(eid){
  try{ if(typeof epqEpicTasks==='function'){ const l=epqEpicTasks(eid); if(l.length) return l; } }catch(_){ }
  return cmdAllTasks().filter(t=>t.epic&&t.epic.epicId===eid).map(t=>({ title:mdTitle(t.title||''), st:taskSt(t), b:['merged','done'].includes(t.status)?'ok':'run', wave:Math.max(1, parseInt(t.epic.wave,10)||1), local:t.id, code:cmdCode(t) })); }
function cmdEpicStat(eid){ const l=cmdEpicItems(eid); return { total:l.length, done:l.filter(x=>x.b==='ok').length, ask:l.filter(x=>x.b==='ask').length, run:l.filter(x=>x.b==='run').length, bad:l.filter(x=>x.b==='bad').length, rev:l.filter(x=>x.b==='rev'||x.b==='pr').length, l }; }
function cmdEpicCard(e){ const c=cmdEpicStat(e.id), p=[]; if(c.ask) p.push(nPl(c.ask,'espera você','esperam você')); if(c.bad) p.push(c.bad+' com erro'); if(c.run) p.push(c.run+' rodando'); if(c.rev) p.push(c.rev+' pra revisar');
  return `<div class="cmdiss"><div class="cmdiss-h"><b>${esc(e.name)}</b><span class="cmdhint">${e.status==='done'?'entregue':c.total?`${c.done} de ${c.total} entregues`:'sem tarefas ainda'}${p.length?' · '+esc(p.join(', ')):''}</span></div><div class="cmdiss-a"><button type="button" class="btn sm" data-cmdepic="${escA(e.id)}">Ver as tarefas</button><button type="button" class="btn sm quiet" data-cmdepopen="${escA(e.id)}">Abrir o épico</button></div></div>`; }
function cmdEpicHtml(eid){ const e=cmdEpics().find(x=>x.id===eid); if(!e) return '<p>Não achei esse épico.</p>';
  const c=cmdEpicStat(eid), row=x=>{ const t=x.local?cmdTask(x.local):null; if(t) return cmdRow(t);
    return `<div class="cmdrow off"><span class="cmddot" style="background:${stColor(x.st)}"></span><span class="cmdcode">${esc(x.code||'')}</span><span class="cmdtt">${esc(x.title)}<small>${x.who&&typeof personName==='function'?'com '+esc(personName(x.who,{ noYou:true })):'no time — não está nesta máquina'}</small></span><span class="cmdst" style="color:${stColor(x.st)}">${esc(stShort(x.st))}</span></div>`; };
  const ondas=[...new Set(c.l.map(x=>x.wave||1))].sort((a,b)=>a-b);
  return `<p><b>${esc(e.name)}</b>: ${c.total?`${c.done} de ${nPl(c.total,'tarefa entregue','tarefas entregues')}`:'ainda sem tarefas'}.</p>`
    +ondas.map(w=>`${ondas.length>1?`<span class="cmdeye">Onda ${w}</span>`:''}<div class="cmdrows">${c.l.filter(x=>(x.wave||1)===w).map(row).join('')}</div>`).join('')
    +cmdEpicAgoraHtml(eid); }
// o "agora" do épico: a MESMA frase e a MESMA ação da aba do épico (81-epico-aba: epaModelOf), lidas da nuvem na hora
const CMDE={};
const CMD_EPACT={ start:'Começar o épico', liberar:'Liberar a onda', verificar:'Rodar a verificação final', entregar:'Entregar o épico' };
async function cmdEpicLoad(eid){
  try{ if(typeof epicPageLoad!=='function' || typeof epaModelOf!=='function') return null;
    const c=await epicPageLoad(eid), ep=c.ep||((typeof teamEpics!=='undefined'&&teamEpics)||[]).find(e=>e.id===eid); if(!ep) return null;
    const locOnly=(typeof epStartItems==='function'?epStartItems(eid):[]).filter(x=>x.kind==='local' && !(c.tasks||[]).some(ct=>ct.local_id===x.id || ((typeof tmap==='function')&&tmap()[x.id]===ct.id)))
      .map(x=>({ ...x.t, _local:x.id, spec:{ wave:x.wave, verify:(x.t.epic||{}).verify, covers:(x.t.epic||{}).covers } }));
    const tasks=(c.tasks||[]).concat(locOnly);
    return (CMDE[eid]={ ep, c, tasks, R:epaModelOf(ep, c, tasks) }); }
  catch(e){ console.warn('comando épico', e); return null; }
}
function cmdEpicAgoraHtml(eid){ const L=CMDE[eid]; if(!L) return '<p class="cmdhint">lendo o épico…</p>';
  const a=L.R.m.agora||{}, act=a.act&&CMD_EPACT[a.act.k]?a.act:null;
  return `<div class="cmdagora"><b>Agora:</b> ${esc(a.s||'')}${a.m?`<small>${esc(a.m)}</small>`:''}</div>`
    +`<div class="cmdiss-a">${act?`<button type="button" class="btn sm primary" data-cmdepact="${escA(act.k)}" data-id="${escA(eid)}"${act.wave?` data-wave="${act.wave}"`:''}>${esc(act.label||CMD_EPACT[act.k])}</button>`:''}<button type="button" class="btn sm${act?' quiet':''}" data-cmdepopen="${escA(eid)}">Abrir o épico</button></div>`; }
/** Executa a ação DO MOMENTO do épico (só a que a aba dele ofereceria agora), com confirmação. */
async function cmdEpicAct(eid, k, wave, sem){
  const L=await cmdEpicLoad(eid), ms=cmdMsgs(), say=(text)=>{ ms.push({ r:'bot', k:'txt', text }); cmdPaint(true); };
  if(!L) return say('Não consegui ler esse épico agora.');
  const a=L.R.m.agora||{}, act=a.act||null, nome=L.ep.name||'épico';
  if(!act || act.k!==k) return say(`Agora não dá pra ${String(CMD_EPACT[k]||k).toLowerCase()} em “${nome}”. ${a.s||''}`);
  const w=+wave||act.wave||1;
  if(!sem && !await askYes(`${act.label||CMD_EPACT[k]} — “${nome}”?\n\n${a.s||''}${k==='entregar'?'\n\nFecha o épico, gera o relatório e avisa quem pediu.':k==='start'?'\n\nAs tarefas da primeira onda começam a rodar.':''}`, CMD_EPACT[k])){ ms.push({ r:'sys', text:'cancelado — o épico ficou como estava' }); return cmdPaint(true); }
  try{ EPA.last=L; EPA.eid=eid;
    if(k==='start') await epaStart(L.ep, null); else if(k==='liberar') await epaRelease(L.ep, w); else if(k==='verificar') await epFinalRun(eid, { manual:true }); else if(k==='entregar') await epEntregar(L.ep, null);
  }catch(e){ showErr(e, 'Não consegui '+String(CMD_EPACT[k]||k).toLowerCase()); }
  try{ lastSig=''; }catch(_){ } try{ await refresh(); }catch(_){ }
  await cmdEpicLoad(eid); ms.push({ r:'bot', k:'epico', id:eid }); cmdPaint(true);
}
function cmdLinks(t){ const code=cmdCode(t), iss=code?cmdIssue(code):null; const out=[];
  const iu=t.issueUrl||(iss&&iss.url)||''; if(iu) out.push(['Issue'+(code?' '+code:''), iu]);
  if(t.prUrl) out.push(['Pull request', t.prUrl]); else { const h=CMD.hist[t.id], pa=cmdPrAgente((h&&h.items)||[]); if(pa) out.push(['Pull request (aberto pelo agente)', pa]); }
  if(t.branch) out.push(['Branch', t.branch, true]);
  return out; }
function cmdLinkRow(l){ return `<div class="cmdlk"><span class="cmdlk-l">${esc(l[0])}</span><span class="cmdlk-v mono">${esc(l[1])}</span>${l[2]?'':`<button type="button" class="btn sm quiet" data-cmdlk="${escA(l[1])}">abrir ↗</button>`}<button type="button" class="btn sm quiet" data-cmdcopy="${escA(l[1])}">copiar</button></div>`; }
function cmdLinksHtml(l){ return l.length?`<div class="cmdlks">${l.map(cmdLinkRow).join('')}</div>`:''; }

// ---------- peças ----------
function cmdRow(t){ const st=taskSt(t), q=cmdIsAsk(t)?cmdAskTitle(t):'';
  return `<button type="button" class="cmdrow${CMD.sel===t.id?' on':''}" data-cmdsel="${escA(t.id)}"><span class="cmddot" style="background:${stColor(st)}"></span><span class="cmdcode">${esc(cmdCode(t))}</span><span class="cmdtt">${esc(mdTitle(t.title||''))}${q?`<small>${esc(q)}</small>`:''}</span><span class="cmdst" style="color:${stColor(st)}">${esc(stShort(st))}</span></button>`; }
function cmdRows(l){ return l.length?`<div class="cmdrows">${l.map(cmdRow).join('')}</div>`:''; }
function cmdCounts(l){ const n=f=>l.filter(f).length; return { all:l.length, ask:n(cmdIsAsk), bad:n(cmdIsBad), run:n(cmdIsRun), rev:n(t=>(CMD_ORDEM[taskSt(t)]??5)===2), pr:n(t=>taskSt(t)==='pr-open') }; }
function cmdResumo(c){ if(!c.all) return 'Nenhuma tarefa aberta neste projeto.';
  const p=[]; if(c.ask) p.push(`<b>${nPl(c.ask,'espera','esperam')} você</b>`); if(c.bad) p.push(`<b>${nPl(c.bad,'parou','pararam')} com erro</b>`); if(c.run) p.push(nPl(c.run,'rodando','rodando')); if(c.rev) p.push(nPl(c.rev,'pronta pra revisar','prontas pra revisar')); if(c.pr) p.push(nPl(c.pr,'com PR aberto','com PR aberto'));
  return `${nPl(c.all,'tarefa aberta','tarefas abertas')}${p.length?': '+p.join(', '):''}.`; }

// ---------- ASSISTENTE: vigia as tarefas e ABRE a conversa quando precisa de você ----------
function cmdNeedsNow(){ return cmdNeeds(cmdTasks().map(t=>{ let ask=''; try{ const g=cmdAsk(t); ask=(g&&g.key)||''; }catch(_){ } return { id:t.id, st:taskSt(t), ask }; })); }
function cmdSeenKey(){ return 'cmdseen:'+cmdRepo(); }
function cmdWatch(){
  if(!cmdRepo() || typeof state==='undefined' || !Array.isArray(state.tasks)) return;
  let seen=null; try{ const v=lsGet(cmdSeenKey()); seen=v?JSON.parse(v):null; }catch(_){ seen=null; }
  const needs=cmdNeedsNow(), r=cmdNovos(needs, seen);
  if(!Array.isArray(seen) || r.seen.length!==seen.length || r.novos.length || r.seen.some((k,i)=>k!==seen[i])) lsSet(cmdSeenKey(), JSON.stringify(r.seen.slice(0,400)));
  if(!r.novos.length) return;
  cmdMsgs().push({ r:'bot', k:'aviso', ids:r.novos.map(n=>n.id), tipos:r.novos.map(n=>n.tipo) });
  r.novos.slice(0,5).forEach(n=>cmdHistFetch(n.id).then(()=>{ if(cmdAtiva()) cmdPaint(); }).catch(()=>{})); // o resumo do aviso sai do que a IA fez
  if(!cmdAtiva()){ CMD.unread+=r.novos.length; cmdBadge(); }
  else if(!CMD.sel && r.novos.length===1){ CMD.sel=r.novos[0].id; cmdHistLoad(CMD.sel); } // uma só e o painel livre: já abre ela ao lado
}
// OUTROS PROJETOS: a mesma vigia sobre a lista de todos os projetos (a da Central). Aviso na conversa + notificação do
// macOS (o projeto aberto já notifica pelo detectNotifs; aqui só o que está fora dele).
function cmdWatchOutros(){
  if(Date.now()-CMD.outrosAt<20000) return; CMD.outrosAt=Date.now();
  Promise.resolve(typeof loadAllTasks==='function'?loadAllTasks():null).then(()=>{
    const repo=cmdRepo(), L=((typeof allTasksCache!=='undefined'&&allTasksCache)||[]).filter(t=>t && t.repo && t.repo!==repo && !taskEncerrada(t) && t.flag!=='blocked');
    const needs=cmdNeeds(L.map(t=>({ id:t.repo+'::'+t.id, st:t.status, ask:'' })));
    let seen=null; try{ const v=lsGet('cmdseen:outros'); seen=v?JSON.parse(v):null; }catch(_){ seen=null; }
    const r=cmdNovos(needs, seen); lsSet('cmdseen:outros', JSON.stringify(r.seen.slice(0,600)));
    if(!r.novos.length) return;
    const its=r.novos.map(n=>{ const t=L.find(x=>x.repo+'::'+x.id===n.id); return t?{ repo:t.repo, id:t.id, title:mdTitle(t.title||''), code:(typeof issueCodeOf==='function'&&issueCodeOf(t))||'', tipo:n.tipo, st:t.status }:null; }).filter(Boolean);
    if(!its.length) return;
    cmdMsgs().push({ r:'bot', k:'aviso-outros', its });
    if(!cmdAtiva()){ CMD.unread+=its.length; cmdBadge(); } else cmdPaint(true);
    try{ const a=its[0]; pushNotif(its.length===1?'Precisamos conversar · '+pathBase(a.repo):'Precisamos conversar sobre '+its.length+' tarefas', its.length===1?(a.code?a.code+' ':'')+a.title+' — '+CMD_TIPO[a.tipo]:its.slice(0,3).map(x=>(x.code||x.title.slice(0,24))+' ('+pathBase(x.repo)+')').join(', '), null); }catch(_){ }
  }).catch(()=>{});
}
function cmdAvisoOutrosHtml(m){ const its=m.its||[];
  return `<p>Em outros projetos, precisamos conversar sobre <b>${nPl(its.length,'tarefa','tarefas')}</b>.</p><div class="cmdrows">${its.map(x=>`<button type="button" class="cmdrow" data-cmdcross="${escA(x.repo)}" data-id="${escA(x.id)}"><span class="cmddot" style="background:${stColor(x.st)}"></span><span class="cmdcode">${esc(x.code)}</span><span class="cmdtt">${esc(x.title)}<small>${esc(pathBase(x.repo))} · ${CMD_TIPO[x.tipo]}</small></span><span class="cmdst" style="color:${stColor(x.st)}">${esc(stShort(x.st))}</span></button>`).join('')}</div><p class="cmdhint">Clicar troca pro projeto e abre a tarefa.</p>`; }
// o RESUMO do aviso: o que aconteceu, lido da tarefa (sem IA) — e o que dá pra fazer agora
function cmdFrase1(s){ s=String(s||'').replace(/[*_`#>]/g,'').replace(/\s+/g,' ').trim(); const m=/^(.{20,260}?[.!?])(\s|$)/.exec(s); return m?m[1]:(s.length>260?s.slice(0,259)+'…':s); }
function cmdAvisoResumo(t, tipo, o){
  const h=CMD.hist[t.id], it=(h&&h.items)||null, out=[], acts=[], id=escA(t.id); let folha='';
  if(tipo==='ask'){ const g=cmdAsk(t), aberta=cmdIsAsk(t);
    if(!aberta) out.push('Respondida — o executor seguiu.');
    else if(g && g.rows && g.rows.length && o && o.folha) folha=`<div class="cmdask" data-tlinline="${id}"></div><p class="cmdhint">Clique numa opção — ou escreva a sua resposta aqui no chat, que eu entrego pro executor.</p>`; // a mesma folha do terminal: pergunta, contexto, opções e "outra resposta"
    else if(g && g.rows && g.rows.length) out.push('A pergunta está mais abaixo na conversa.');
    else out.push('Escreva a resposta aqui no chat: eu entrego pro executor.');
    if(aberta) acts.push(`<button type="button" class="btn sm quiet" data-cmddo="perguntar" data-id="${id}">Perguntar ao porta-voz</button>`); }
  else if(tipo==='bad'){ const er=it?cmdLastErr(it):null;
    if(er) out.push(`Parou em ${er.name} ${cmdUma(er.arg)}${er.out?': '+er.out:''}.`);
    acts.push(`<button type="button" class="btn sm primary" data-cmdsug="${id}">O que você sugere?</button>`, `<button type="button" class="btn sm quiet" data-cmddo="perguntar" data-id="${id}">Perguntar ao porta-voz</button>`); }
  else { const rq=cmdReqs(t), ok=rq.filter(r=>r.ok).length;
    if(rq.length && !cmdProvasLidas(t.id)){ out.push('lendo as provas…'); cmdProvasFrescas(t.id).then(()=>{ CMD.logHtml=''; if(cmdAtiva()) cmdPaint(); }); }
    else out.push(rq.length?`${ok} de ${nPl(rq.length,'requisito','requisitos')} com prova${ok<rq.length?' — faltam '+(rq.length-ok):''}.`:'Sem requisitos cadastrados.'); out.push(t.prUrl||cmdPrAgente(it||[])?'PR aberto.':'Ainda sem PR.');
    acts.push(`<button type="button" class="btn sm primary" data-cmddo="provas" data-id="${id}">Ver as provas</button>`, `<button type="button" class="btn sm quiet" data-cmdsug="${id}">O que você sugere?</button>`); }
  const say=it?cmdLastSay(it):''; let bloco='';
  if(folha || (tipo==='ask' && !cmdIsAsk(t))) bloco='';
  else if(say && tipo==='ask') bloco=`<span class="cmdeye">O que o executor disse</span><div class="cmdquote cmdmd">${mdToHtml(say.length>1400?say.slice(0,1400)+'…':say)}</div>`; // a pergunta costuma estar no fim da fala: mostra inteira
  else if(say) out.push('O agente disse: “'+cmdFrase1(say)+'”');
  if(!it) out.push('lendo o que a IA fez…');
  return `<div class="cmdresumo"><div class="cmdresumo-h"><b>${esc(cmdCode(t)||mdTitle(t.title||'').slice(0,40))}</b><span style="color:${stColor(taskSt(t))}">${CMD_TIPO[tipo]}</span></div>${out.map(x=>`<p>${esc(x)}</p>`).join('')}${bloco}${folha}<div class="cmdiss-a">${acts.join('')}<button type="button" class="btn sm quiet" data-cmdsel="${id}">Ver a tarefa</button></div></div>`;
}
// SUGESTÃO sob demanda: a IA lê a tarefa em foco e propõe UMA coisa; se for instrução pro agente, vem pronta pra mandar
async function cmdSuggest(id){
  const t=cmdTask(id), ms=cmdMsgs(); if(!t) return;
  if(CMD.busy || CMD.sugerindo){ toast('espere a resposta — ou pare','warn'); return; }
  if(typeof pcBusy!=='undefined' && pcBusy){ ms.push({ r:'sys', text:'o Chat do projeto está respondendo outra pergunta — espere terminar' }); return cmdPaint(true); }
  CMD.sel=id; CMD.sugerindo=id; CMD.busy=true; CMD.stopping=false; cmdPaint(true);
  const repo=cmdRepo(), out=CMD.msgs[repo]||ms;
  try{ await cmdHistFetch(id);
    const pr=`[TAREFA]\n${cmdTaskContext(t)}\n[FIM DA TAREFA]\nVocê é o assistente de quem coordena esta tarefa no Starfork. Leia o que aconteceu (pode abrir os arquivos da pasta da tarefa pra conferir) e proponha UMA próxima ação concreta. Responda EXATAMENTE neste formato, em português:\nSUGESTAO: <uma ou duas frases: o que está acontecendo de verdade e o que você faria>\nINSTRUCAO: <o texto pronto pra mandar ao agente da tarefa executar isso — ou "vazio" se a ação é da pessoa (aprovar, responder, decidir)>`;
    const r=await invoke('project_chat',{ prompt:pr, sessionId:'', model:aiClaudeModel() });
    const g=cmdSugestaoDe((r&&r.text)||''); out.push({ r:'bot', k:'sugestao', id, text:g.sug||'(sem sugestão)', ins:g.ins });
  }catch(e){ const msg=String((e&&e.message)||e||'');
    if(CMD.stopping||/PROJECT_CHAT_STOPPED/.test(msg)) out.push({ r:'sys', text:'parado' });
    else { const h=humanErr(msg); out.push({ r:'sys', text:'Não consegui sugerir: '+(h&&h.msg?h.msg:msg.slice(0,240)) }); } }
  CMD.busy=false; CMD.sugerindo=''; CMD.stopping=false; cmdPaint(true);
}
function cmdBadge(){ const c=$id('comandoCnt'); if(!c) return; c.hidden=!CMD.unread; c.textContent=CMD.unread>9?'9+':String(CMD.unread||''); c.title=CMD.unread?nPl(CMD.unread,'tarefa quer','tarefas querem')+' conversar com você':''; }
// a folha de uma pergunta aparece UMA vez: no aviso mais recente que fala daquela tarefa
function cmdFolhaEm(id){ const ms=cmdMsgs(); for(let i=ms.length-1;i>=0;i--){ const m=ms[i]; if(m && m.k==='aviso' && (m.ids||[]).some((x,j)=>x===id && ((m.tipos||[])[j]||'ask')==='ask')) return m; } return null; }
function cmdAvisoHtml(m){
  const its=(m.ids||[]).map((id,i)=>({ t:cmdTask(id), tipo:(m.tipos||[])[i]||'ask' })).filter(x=>x.t);
  if(!its.length) return '<p class="cmdhint">Um aviso antigo: a tarefa não está mais aberta.</p>';
  const frase=its.length===1?`Precisamos conversar sobre a <b>${esc(cmdCode(its[0].t)||mdTitle(its[0].t.title||''))}</b>.`:`Precisamos conversar sobre <b>${its.length} tarefas</b>.`;
  return `<p>${frase}</p>${its.slice(0,5).map(x=>cmdAvisoResumo(x.t, x.tipo, { folha:cmdFolhaEm(x.t.id)===m })).join('')}${its.length>5?cmdRows(its.slice(5).map(x=>x.t)):''}`;
}
// a abertura da conversa: o que precisa de você AGORA, em ordem de urgência (e não só uma contagem)
function cmdAberturaHtml(){
  const L=cmdTasks(), needs=cmdNeedsNow(), c=cmdCounts(L);
  if(!L.length) return '<p>Nenhuma tarefa aberta neste projeto ainda. Diga o que quer fazer ou peça a fila de issues.</p>';
  if(!needs.length) return `<p>Nada precisa de você agora. ${cmdResumo(c)}</p><p class="cmdhint">Eu aviso aqui quando uma tarefa perguntar algo, parar ou terminar.</p>`;
  const por=k=>needs.filter(n=>n.tipo===k).map(n=>cmdTask(n.id)).filter(Boolean), blk=(k, tx)=>{ const l=por(k); return l.length?`<span class="cmdeye">${tx} · ${l.length}</span>${cmdRows(l.slice(0,6))}${l.length>6?`<p class="cmdhint">e mais ${l.length-6}</p>`:''}`:''; };
  return `<p>Precisamos conversar sobre <b>${nPl(needs.length,'tarefa','tarefas')}</b>.${c.run?' '+nPl(c.run,'agente segue','agentes seguem')+' trabalhando.':''}</p>${blk('ask','Perguntaram algo')}${blk('bad','Pararam com erro')}${blk('rev','Terminaram e esperam revisão')}<p class="cmdhint">Eu aviso aqui quando aparecer mais alguma.</p>`;
}

function cmdMd(text){ const ids={}; cmdTasks().forEach(t=>{ const c=cmdCode(t); if(c && cmdTask(t.id)) ids[c]=escA(t.id); }); return `<div class="cmdmd">${cmdLinkCodes(mdToHtml(text||''), ids)}</div>`; }
// RESULTADO de um passo em lote: uma lista só (em vez de uma fala por tarefa)
function cmdResultadoHtml(m){ const ok=m.itens.filter(x=>x.ok).length;
  return `<div class="cmdqa ${ok===m.itens.length?'ok':'to'}"><div class="cmdqa-h"><span class="cmdqa-who"><b>${esc(m.titulo)}</b></span><span class="cmdqa-st ${ok===m.itens.length?'ok':'to'}">${ok} de ${m.itens.length}</span></div><div class="cmdres">${m.itens.map(x=>`<div class="${x.ok?'ok':'no'}"><i>${x.ok?'✓':'✕'}</i><span class="cmdcode">${esc(x.code)}</span><span class="cmdtt">${esc(x.title)}${x.nota?`<small>${esc(x.nota)}</small>`:''}</span></div>`).join('')}</div></div>`; }
// ---------- respostas (montadas dos dados na hora de pintar: a lista da conversa acompanha o estado) ----------
function cmdBotHtml(m){
  const L=cmdTasks();
  if(m.k==='status') return `<p>${cmdResumo(cmdCounts(L))}</p>${cmdRows(L)}${L.length?'<p class="cmdhint">Clique numa tarefa pra abrir ela.</p>':''}`;
  if(m.k==='espera'){ const l=L.filter(cmdIsAsk); return l.length?`<p>${nPl(l.length,'tarefa parada esperando','tarefas paradas esperando')} você. Pra responder, escreva aqui no chat: eu entrego pro agente dela.</p>${cmdRows(l)}`:'<p>Nada esperando por você agora.</p>'; }
  if(m.k==='erro'){ const l=L.filter(cmdIsBad); return l.length?`<p>${nPl(l.length,'tarefa parou','tarefas pararam')} com erro. Clique pra ver o que aconteceu.</p>${cmdRows(l)}`:'<p>Nenhuma tarefa parada com erro.</p>'; }
  if(m.k==='tarefa'||m.k==='porque'){ const t=cmdTask(m.id); if(!t) return '<p>Essa tarefa não está mais aberta.</p>';
    const h=CMD.hist[t.id], it=(h&&h.items)||[], st=taskSt(t), say=cmdLastSay(it), er=cmdLastErr(it), q=cmdAskTitle(t);
    const partes=[`<p><b>${esc(cmdCode(t)||mdTitle(t.title||''))}</b> está marcada como <b style="color:${stColor(st)}">${esc(stLabel(st))}</b>.${q?' Pergunta aberta: '+esc(q):''}</p>`];
    if(!h || !h.items) partes.push('<p class="cmdhint">lendo o que a IA fez…</p>');
    else {
      if(m.k==='porque' && er) partes.push(`<p>O último erro foi em <span class="mono">${esc(er.name)} ${esc(cmdUma(er.arg))}</span>${er.out?': '+esc(er.out):''}.</p>`);
      else if(m.k==='porque' && !er && !q) partes.push('<p>Não achei erro de ferramenta na sessão; abra a tarefa pra ver o caminho.</p>');
      partes.push(`<ul class="cmdfacts">${cmdFacts(t).map(f=>`<li>${esc(f)}</li>`).join('')}</ul>`);
      if(say) partes.push(`<span class="cmdeye">Última fala do agente</span><div class="cmdquote">${mdToHtml(say.length>1200?say.slice(0,1200)+'…':say)}</div>`);
    }
    return partes.join('')+`<div class="cmdiss-a"><button type="button" class="btn sm primary" data-cmddo="perguntar" data-id="${escA(t.id)}">Perguntar ao porta-voz como está de verdade</button><button type="button" class="btn sm quiet" data-cmddo="provas" data-id="${escA(t.id)}">Provas</button><button type="button" class="btn sm quiet" data-cmdopen="${escA(t.id)}">Abrir a tarefa</button></div>`; }
  if(m.k==='plano') return cmdPlanoHtml(m);
  if(m.k==='issdet') return typeof cmdIssDetHtml==='function'?cmdIssDetHtml(m):'';
  if(m.k==='issqual') return typeof cmdIssQualHtml==='function'?cmdIssQualHtml(m):'';
  if(m.k==='issok') return typeof cmdIssOkHtml==='function'?cmdIssOkHtml(m):'';
  if(m.k==='time') return typeof cmdTimeHtml==='function'?cmdTimeHtml(m):'';
  if(m.k==='ciclo') return typeof cmdCicloHtml==='function'?cmdCicloHtml(m):'';
  if(m.k==='proposta') return cmdPropostaHtml(m);
  if(m.k==='pergunta') return cmdPerguntaHtml(m);
  if(m.k==='ambiente') return cmdEnvHtml(m);
  if(m.k==='feito') return cmdFeitoHtml(m);
  if(m.k==='resposta'){ const t=cmdTask(m.id); return `<span class="cmdeye">Resposta do agente${t?' · '+esc(cmdCode(t)||''):''}</span><div class="cmdquote">${mdToHtml(m.text||'')}</div>`; }
  if(m.k==='issue'){ const t=cmdIssueTask(m.code); if(t) return `<p><b>${esc(m.code)}</b> já é uma tarefa aberta.</p>${cmdRows([t])}`;
    const i=cmdIssue(m.code); if(!i) return `<p>Não achei a <b>${esc(m.code)}</b> nas tarefas nem no painel de issues.</p>`;
    return `<p>A <b>${esc(m.code)}</b> está no painel e ainda não virou tarefa. Começo com a sua IA padrão, numa branch nova?</p>${cmdIssueCard(i)}`; }
  if(m.k==='fila'){ if(!cmdTrkOn()) return `<p>O painel de issues ainda não está conectado neste projeto.</p><div><button type="button" class="btn sm" data-cmdgo="issues">Conectar em Issues</button></div>`;
    const f=cmdFila(); return f.length?`<p>${nPl(f.length,'issue do painel ainda não virou tarefa','issues do painel ainda não viraram tarefa')}.${f.length>8?' As 8 mais recentes:':''}</p><div class="cmdisss">${f.slice(0,8).map(cmdIssueCard).join('')}</div>`:'<p>Nenhuma issue do painel esperando pra começar.</p>'; }
  if(m.k==='epicos'){ const E=cmdEpics(); return E.length?`<p>${nPl(E.length,'épico','épicos')} neste espaço.</p><div class="cmdisss">${E.map(cmdEpicCard).join('')}</div>`:'<p>Nenhum épico aberto. Um épico nasce em Nova demanda › Montar com IA, ou no quadro do time.</p>'; }
  if(m.k==='epico') return cmdEpicHtml(m.id);
  if(m.k==='link'){ const t=cmdTaskAny(m.id)||cmdTask(m.id); if(!t) return '<p>Essa tarefa não está nesta máquina.</p>'; const l=cmdLinks(t);
    return l.length?`<p>Links da <b>${esc(cmdCode(t)||mdTitle(t.title||''))}</b>:</p>${cmdLinksHtml(l)}`:'<p>Essa tarefa ainda não tem issue ligada nem PR aberto.</p>'; }
  if(m.k==='isslink'){ const i=cmdIssue(m.code); return i&&i.url?`<p>Link da <b>${esc(m.code)}</b>:</p>${cmdLinksHtml([['Issue '+m.code, i.url]])}`:`<p>O painel não devolveu um link pra <b>${esc(m.code)}</b>.</p>`; }
  if(m.k==='provas'){ if(m.id){ const t=cmdTask(m.id); if(!t) return '<p>Essa tarefa não está nesta máquina.</p>';
      return typeof proofPanel==='function'?`<p>Provas da <b>${esc(cmdCode(t)||mdTitle(t.title||''))}</b>. Clique num print pra ampliar.</p><div class="cmdproof">${proofPanel(t.id, 'compact')}</div>`:'<p>O painel de provas não está disponível.</p>'; }
    let f=[]; try{ f=apFila(); }catch(_){ } return f.length?`<p>${nPl(f.length,'tarefa terminou','tarefas terminaram')} com provas pra ver. Clique numa e peça "provas", ou abra Para aprovar.</p>${cmdRows(f)}<div class="cmdiss-a"><button type="button" class="btn sm" data-cmdgo="aprovar">Abrir Para aprovar</button></div>`:'<p>Nenhuma tarefa com provas esperando agora.</p>'; }
  if(m.k==='aviso') return cmdAvisoHtml(m);
  if(m.k==='aviso-outros') return cmdAvisoOutrosHtml(m);
  if(m.k==='sugestao'){ const t=cmdTask(m.id); return `<span class="cmdeye">Sugestão${t?' · '+esc(cmdCode(t)||''):''}</span><div class="cmdquote">${mdToHtml(m.text||'')}</div>`
    +(m.ins?`<div class="cmdins"><span class="cmdhint">Pra mandar ao agente:</span><p>${esc(m.ins)}</p></div><div class="cmdiss-a">${m.sent?'<span class="cmdhint">enviada ao agente</span>':`<button type="button" class="btn sm primary" data-cmdmandar="${cmdMsgs().indexOf(m)}">Mandar pro agente</button>`}<button type="button" class="btn sm quiet" data-cmdsug="${escA(m.id)}">Outra ideia</button></div>`:`<div class="cmdiss-a"><button type="button" class="btn sm quiet" data-cmdsel="${escA(m.id)}">Ver a tarefa</button></div>`); }
  if(m.k==='resultado') return cmdResultadoHtml(m);
  if(m.k==='grupo') return cmdGrupoHtml(m);
  if(m.k==='arquivos') return cmdArquivosHtml(m);
  if(m.k==='aprovacao') return cmdProntasHtml(m);
  if(m.k==='radar') return cmdRadarHtml(m);
  if(m.k==='agente') return typeof cmdAgenteHtml==='function'?cmdAgenteHtml(m):'';
  if(m.k==='md') return cmdMd(m.text||'');
  return `<p>${esc(m.text||'')}</p>`;
}
/** Quantas mensagens a tela desenha. A conversa inteira continua guardada: com centenas de mensagens (e cada cartão
 *  redesenhado a cada atualização) o Comando travava. "ver anteriores" mostra mais 50. */
const CMD_MOSTRA=50;
function cmdCopiarBtn(i){ return `<button type="button" class="cmdcp" data-cmdcopymsg="${i}" title="copiar esta mensagem" aria-label="copiar esta mensagem">${typeof IC!=='undefined'&&IC.copy?IC.copy:'⧉'}</button>`; }
function cmdLogHtml(){
  const todas=cmdMsgs(), n=Math.max(CMD_MOSTRA, CMD.mostra||CMD_MOSTRA), base=Math.max(0, todas.length-n), ms=todas.slice(base);
  const antes=base>0?`<div class="cmdmsg sys"><button type="button" class="btn sm quiet" data-cmdmais="1">ver ${Math.min(CMD_MOSTRA, base)} mensagens anteriores (${base} guardadas)</button></div>`:'';
  const oi=`<div class="cmdmsg bot"><span class="cmdav">${IC.starfork||''}</span><div class="cmdbub">${cmdAberturaHtml()}</div></div>`;
  return (base>0?antes:oi)+ms.map((m,k)=>m.r==='you'?`<div class="cmdmsg you">${cmdCopiarBtn(base+k)}<div class="cmdbub">${esc(m.text)}${m.atts&&m.atts.length&&typeof attRowHtml==='function'?attRowHtml(m.atts):''}</div></div>`
    :m.r==='sys'?`<div class="cmdmsg sys">${esc(m.text)}</div>`
    :`<div class="cmdmsg bot"><span class="cmdav">${IC.starfork||''}</span><div class="cmdbub">${cmdBotHtml(m)}</div>${m.k==='agente'?'':cmdCopiarBtn(base+k)}</div>`).join('')
    // o agente já tem a própria bolha de andamento ("pensando…", "procurando…"): a genérica só entra quando não há a dele (26/11: apareciam duas)
    +(CMD.busy && !ms.some(m=>m.k==='agente')?`<div class="cmdmsg bot"><span class="cmdav">${IC.starfork||''}</span><div class="cmdbub"><span class="pltyping"><i></i><i></i><i></i></span> <span class="cmdhint">pensando…</span></div></div>`:'');
}

// ---------- painel: todos os agentes → visão geral da tarefa ----------
function cmdHora(ts){ if(!ts) return ''; const d=new Date(ts); return String(d.getHours()).padStart(2,'0')+':'+String(d.getMinutes()).padStart(2,'0'); }
function cmdSec(t, body, extra){ return `<section class="cmdsec"><h3>${esc(t)}${extra||''}</h3>${body}</section>`; }
function cmdSideHtml(){ const t=CMD.sel?cmdTask(CMD.sel):null; if(CMD.sel && !t) CMD.sel='';
  const x=typeof cmdSideExtra==='function'?cmdSideExtra(t):''; // diff de um arquivo, provas ou radar (89-comando-poderes)
  if(x) return x;
  /* o lado direito é das PENDÊNCIAS da pessoa (09/12); a pessoa pode recolher o painel */
  if(lsGet('cmdpainel')==='fechado') return '';
  // 11/12: primeiro as TAREFAS (sua vez, trabalhando, entregue hoje — 89-comando-tarefas), depois as pendências
  return (typeof cmdTarefasHtml==='function'?cmdTarefasHtml():'')+(typeof artLadoCentral==='function'?artLadoCentral():'')+(typeof pdPainelHtml==='function'?pdPainelHtml():''); }

// ---------- histórico da sessão (o MESMO term_history do terminal; incremental) ----------
function cmdHistLoad(id){ const h=CMD.hist[id]; if(h && h.busy) return; const at=h&&h.at||0; if(h && Date.now()-at<4000) return;
  const cur=h||(CMD.hist[id]={ items:null, stamp:'' }); cur.busy=true;
  invokeQuiet('term_history',{ taskId:id, since:(cur.items&&cur.stamp)||null }).then(r=>{ cur.busy=false; cur.at=Date.now();
    if(r && !r.unchanged){ cur.items=Array.isArray(r.items)?r.items:[]; cur.stamp=r.stamp||''; } else if(!cur.items) cur.items=[];
    CMD.hist[id]=cur; cmdPaint(); }).catch(()=>{ cur.busy=false; cur.at=Date.now(); if(!cur.items) cur.items=[]; cmdPaint(); }); }
// a "visão" só conta como carregada depois da 1ª leitura
function cmdHistReady(id){ const h=CMD.hist[id]; return !!(h && h.items); }

// ---------- voz: conversa falada (você fala, eu respondo em voz alta e volto a ouvir) ----------
// Ouvir = reconhecimento de fala do sistema (quando o WebView oferece); falar = speechSynthesis. Sem reconhecimento,
// o modo ainda LÊ as respostas e a pessoa dita pelo ditado do macOS.
const CMDV={ on:false, rec:null, live:false, speaking:false, aviso:'', vazias:0, semInicio:0, fatal:false, cao:0 };
const CMD_MIC='<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true"><rect x="6" y="1.8" width="4" height="7.4" rx="2"/><path d="M3.4 7.4a4.6 4.6 0 0 0 9.2 0M8 12v2.2"/></svg>';
function cmdVoiceApi(){ return window.SpeechRecognition||window.webkitSpeechRecognition||null; }
function cmdVoicePaint(){ const b=$id('cmdMic'); if(!b) return; b.classList.toggle('on', CMDV.on); b.setAttribute('aria-pressed', String(CMDV.on));
  cmdVozPaint();
  b.innerHTML=CMD_MIC+(CMDV.on?`<span>${CMDV.speaking?'falando…':CMDV.live?'ouvindo…':'voz ligada'}</span>`:''); b.title=CMDV.on?'Desligar a conversa por voz':'Conversar por voz: você fala, eu respondo em voz alta'; if(typeof cmdHudPaint==='function') cmdHudPaint(); }
// VOZ COM DIAGNÓSTICO (25/11): "cliquei no microfone e nada aconteceu" — todo evento do reconhecimento vai pro log
// ([voz] …) e todo erro vira uma frase na tela, em vez de reiniciar em silêncio.
function cmdVozLog(tx){ try{ invoke('web_log',{ line:'[voz] '+tx }); }catch(_){ } }
function cmdVozAviso(tx, tom){ CMDV.aviso=tx||''; const el=$id('cmdVozSt'); if(el){ el.hidden=!tx; el.textContent=tx||''; el.dataset.tom=tom||''; } }
const CMD_VOZ_ERRO={ 'not-allowed':'O macOS não liberou o microfone pro Starfork. Libere em Ajustes do Sistema › Privacidade e Segurança › Microfone e também em Reconhecimento de Fala, e ligue a voz de novo.',
  'service-not-allowed':'O reconhecimento de fala do macOS está desligado pro Starfork. Libere em Ajustes do Sistema › Privacidade e Segurança › Reconhecimento de Fala (e ligue o Ditado em Teclado › Ditado).',
  'audio-capture':'Não achei um microfone funcionando. Confira a entrada de som em Ajustes do Sistema › Som.', 'network':'O reconhecimento de fala precisa de internet e não respondeu.',
  'language-not-supported':'O reconhecimento de fala em português não está instalado neste Mac (Ajustes do Sistema › Teclado › Ditado › Idiomas).' };
function cmdVoiceListen(on){
  const R=cmdVoiceApi(); if(!R) return;
  if(!on){ CMDV.live=false; clearTimeout(CMDV.cao); try{ if(CMDV.rec) CMDV.rec.abort(); }catch(_){ } CMDV.rec=null; return cmdVoicePaint(); }
  // ocupado = não ouve — MENOS quando o agente espera um "sim"/"não" num cartão: aí a resposta falada é o clique
  // ocupado TAMBÉM ouve (15/12): a única fala que vale é a que interrompe ("para", "cancela") ou o sim/não de um cartão
  if(CMDV.live || !CMDV.on || CMDV.speaking) return;
  const r=new R(); r.lang='pt-BR'; r.interimResults=true; r.continuous=false; r.maxAlternatives=1; let ouviu=false, comecou=false;
  r.onstart=()=>{ comecou=true; cmdVozLog('começou'); cmdVozAviso('Ouvindo… pode falar.', 'ok'); };
  r.onaudiostart=()=>cmdVozLog('áudio chegando'); r.onspeechstart=()=>{ ouviu=true; cmdVozLog('fala detectada'); };
  r.onresult=(e)=>{ ouviu=true; let fin='', mid=''; for(let k=e.resultIndex;k<e.results.length;k++){ const x=e.results[k]; if(x.isFinal) fin+=x[0].transcript; else mid+=x[0].transcript; }
    const q=CMD.busy?null:$id('cmdQ'); if(q){ q.value=(fin||mid).trim(); cmdGrow(); } if(typeof cmdHudOuve==='function') cmdHudOuve((fin||mid).trim()); if(fin.trim()){ cmdVozLog('entendeu '+fin.trim().length+' caracteres'); CMDV.vazias=0; CMDV.abortos=0; cmdVozAviso(''); if(q){ q.value=''; cmdGrow(); }
      // trabalhando: conversa de fundo não vira pedido nem aviso — só o que interrompe ou responde um cartão passa
      if(CMD.busy && !(typeof CMDAG!=='undefined' && CMDAG.espera && !CMDAG.espera.done) && !(typeof cmdVivoPara==='function' && cmdVivoPara(fin))) return;
      cmdSay(fin.trim()); } };
  r.onerror=(e)=>{ CMDV.live=false; const k=String(e&&e.error||''); cmdVozLog('erro '+k+(e&&e.message?' · '+String(e.message).slice(0,120):''));
    if(k==='no-speech' && CMD.busy){ /* trabalhando: silêncio é o esperado */ }
    else if(k==='no-speech'){ CMDV.vazias=(CMDV.vazias||0)+1; cmdVozAviso(CMDV.vazias>=3?'Não estou ouvindo nada. Confira se o microfone certo está escolhido em Ajustes do Sistema › Som › Entrada.':'Não ouvi nada — pode falar.', CMDV.vazias>=3?'warn':''); }
    // o macOS com Siri/Ditado desligados devolve "aborted" com esta mensagem — não é uma parada minha: sem o Ditado não há fala → texto
    else if(/dictation|siri/i.test(String((e&&e.message)||''))){ CMDV.fatal=true; CMDV.on=false; cmdVozCala();
      cmdVozAviso('O Ditado do macOS está desligado, e é ele que transforma a sua fala em texto. Ligue em Ajustes do Sistema › Teclado › Ditado (ou ative a Siri) e clique no microfone de novo.', 'warn'); }
    else if(k==='aborted'){ CMDV.abortos=(CMDV.abortos||0)+1; if(CMDV.abortos>=4 && !ouviu){ CMDV.fatal=true; CMDV.on=false; cmdVozAviso('O reconhecimento de fala está sendo interrompido pelo macOS'+((e&&e.message)?' ('+String(e.message).slice(0,80)+')':'')+'. Confira Ajustes do Sistema › Teclado › Ditado.', 'warn'); } }
    else { CMDV.fatal=true; CMDV.on=false; cmdVozAviso(CMD_VOZ_ERRO[k]||('O reconhecimento de fala falhou ('+(k||'sem código')+').'), 'warn'); cmdVozCala(); }
    cmdVoicePaint(); };
  r.onend=()=>{ clearTimeout(CMDV.cao); CMDV.live=false; if(CMDV.rec===r) CMDV.rec=null; cmdVozLog('terminou'+(comecou?'':' sem ter começado')+(ouviu?'':' sem fala'));
    if(!comecou && !CMDV.fatal){ CMDV.semInicio=(CMDV.semInicio||0)+1; if(CMDV.semInicio>=2){ CMDV.on=false; cmdVozAviso('O reconhecimento de fala não iniciou neste Mac. Enquanto isso, use o ditado do macOS no campo (tecla do microfone, ou Fn duas vezes) — eu continuo lendo as respostas em voz alta se você ligar a voz.', 'warn'); } } else CMDV.semInicio=0;
    cmdVoicePaint(); if(CMDV.on && !CMDV.speaking) setTimeout(()=>cmdVoiceListen(true), 300); };
  CMDV.rec=r; CMDV.fatal=false;
  try{ r.start(); CMDV.live=true; cmdVozLog('pedi pra ouvir'); }catch(e){ CMDV.rec=null; cmdVozLog('start falhou: '+String((e&&e.message)||e).slice(0,160)); cmdVozAviso('Não consegui ligar o microfone: '+String((e&&e.message)||e).slice(0,120), 'warn'); CMDV.on=false; }
  // cão de guarda: pediu pra ouvir e o sistema não respondeu nada em 6 s (nem começou, nem deu erro)
  clearTimeout(CMDV.cao); CMDV.cao=setTimeout(()=>{ if(CMDV.rec===r && !comecou){ cmdVozLog('sem resposta do sistema em 6 s'); try{ r.abort(); }catch(_){ } CMDV.live=false; CMDV.rec=null; CMDV.on=false;
    cmdVozAviso('O macOS não respondeu ao pedido de ouvir. Veja se apareceu um pedido de permissão do Starfork, ou libere em Ajustes do Sistema › Privacidade e Segurança › Microfone e Reconhecimento de Fala.', 'warn'); cmdVoicePaint(); } }, 6000);
  cmdVoicePaint();
}
// ── VOZ TRATADA: a voz do próprio macOS, gravada pelo `say` (nada sai da máquina) e passada por filtros no app ──
// tom = velocidade de reprodução (abaixo de 1 engrossa a voz; o ritmo do `say` sobe junto pra fala não ficar lenta)
const CMD_VOZ_FX={
  natural:{ nome:'natural', tom:1, grave:4, cortes:[[3200,1.2,-5],[6500,1,-3]], comp:[-20,3] },
  grave:{ nome:'grave', tom:0.92, grave:5, cortes:[[3000,1.2,-5]], comp:[-20,3] },
  estudio:{ nome:'estúdio', tom:1, grave:3, cortes:[[3200,1.2,-4]], comp:[-22,4], eco:[[0.035,0.18],[0.07,0.10]] },
  // ULTRON (15/12, pedido do dono): voz neural masculina do serviço oficial da Microsoft (chave da pessoa) + o efeito metálico.
  // Sem chave ou sem rede, o mesmo efeito vai sobre a voz do macOS engrossada (`tom`).
  ultron:{ nome:'Ultron', tom:0.84, neural:true, puro:true },
  robo:{ nome:'robô', tom:0.86, grave:7, cortes:[[2800,1,-3]], comp:[-24,5], pente:[[0.009,0.45],[0.013,0.35]] },
};
const CMD_VOZ_RITMO=190; // palavras por minuto do `say` com tom 1
function cmdVozFx(){ const k=lsGet('cmdvozfx'); if(k==='nenhum') return null; return CMD_VOZ_FX[k]||CMD_VOZ_FX.natural; }
function cmdVozFxRitmo(fx){ return Math.round(CMD_VOZ_RITMO/((fx&&fx.tom)||1)); }
/** O efeito do Ultron sobre as amostras (receita do OpenUltron, Apache-2.0, reescrita): ressonância de 8,5 ms, uma segunda
 *  voz 21 ms atrasada, reforço abaixo de 260 Hz e um zumbido de 46 Hz. Devolve amostras novas com pico em 0,9. */
function cmdVozUltron(x, sr){
  const n=x.length, y=new Float32Array(n), d=Math.max(1,Math.floor(sr*0.0085)), at=Math.floor(sr*0.021), comb=new Float32Array(n);
  const k=Math.tan(Math.PI*260/sr), q=Math.SQRT2, z=1/(1+q*k+k*k), b0=k*k*z, b1=2*b0, a1=2*(k*k-1)*z, a2=(1-q*k+k*k)*z; // passa-baixa Butterworth de 2ª ordem
  let x1=0,x2=0,l1=0,l2=0,pico=0;
  for(let i=0;i<n;i++){ const v=x[i]; comb[i]=v+(i>=d?0.5*comb[i-d]:0);
    const low=b0*v+b1*x1+b0*x2-a1*l1-a2*l2; x2=x1; x1=v; l2=l1; l1=low;
    const r=v+0.32*comb[i]+0.28*(i>=at?x[i-at]:0)+0.55*low+0.12*v*Math.sin(2*Math.PI*46*i/sr);
    y[i]=r; const m=Math.abs(r); if(m>pico) pico=m; }
  if(pico>0) for(let i=0;i<n;i++) y[i]=y[i]/pico*0.9;
  return y;
}
// monta a cadeia de filtros entre a fonte e a saída; devolve o último nó (já ligado ao destino)
function cmdVozCadeia(ctx, src, fx){
  let n=src; const liga=(x)=>{ n.connect(x); n=x; return x; };
  const ouve=()=>{ try{ const an=ctx.createAnalyser(); an.fftSize=128; an.smoothingTimeConstant=0.72; n.connect(an); CMDV.analisa=an; }catch(_){ } return n; };
  if(fx.puro){ n.connect(ctx.destination); return ouve(); } // o efeito já está nas amostras
  const hp=ctx.createBiquadFilter(); hp.type='highpass'; hp.frequency.value=80; liga(hp);
  const ls=ctx.createBiquadFilter(); ls.type='lowshelf'; ls.frequency.value=170; ls.gain.value=fx.grave||0; liga(ls);
  for(const [f,q,g] of (fx.cortes||[])){ const b=ctx.createBiquadFilter(); b.type='peaking'; b.frequency.value=f; b.Q.value=q; b.gain.value=g; liga(b); }
  const ecos=(fx.eco||[]).concat(fx.pente||[]);
  if(ecos.length){ const soma=ctx.createGain(); n.connect(soma);
    for(const [t,g] of ecos){ const d=ctx.createDelay(1); d.delayTime.value=t; const gg=ctx.createGain(); gg.gain.value=g; n.connect(d); d.connect(gg); gg.connect(soma);
      if(fx.pente){ const fb=ctx.createGain(); fb.gain.value=Math.min(0.4,g); gg.connect(fb); fb.connect(d); } }
    n=soma; }
  const c=ctx.createDynamicsCompressor(); c.threshold.value=(fx.comp||[-20,3])[0]; c.ratio.value=(fx.comp||[-20,3])[1]; c.attack.value=0.008; c.release.value=0.16; liga(c);
  const out=ctx.createGain(); out.gain.value=1.5; liga(out); n.connect(ctx.destination);
  return ouve();
}
function cmdVozCtx(){ try{ if(!CMDV.ctx){ const C=window.AudioContext||window.webkitAudioContext; if(!C) return null; CMDV.ctx=new C(); } if(CMDV.ctx.state==='suspended') CMDV.ctx.resume().catch(()=>{}); return CMDV.ctx; }catch(_){ return null; } }
// cala tudo que estiver falando (voz do WebView e voz tratada) e invalida fala que ainda esteja sendo preparada
function cmdVozCala(){ CMDV.falaSeq=(CMDV.falaSeq||0)+1; try{ speechSynthesis.cancel(); }catch(_){ } const s=CMDV.src; CMDV.src=null; if(s){ try{ s.onended=null; s.stop(); }catch(_){ } } }
function cmdVozNome(){ let vs=[]; try{ vs=speechSynthesis.getVoices()||[]; }catch(_){ } const nome=lsGet('cmdvoz')||''; const v=vs.find(x=>x.name===nome)||cmdVozMelhor(vs); return v?v.name:''; }
// por que a neural não falou — uma vez por motivo, e só o que a pessoa pode resolver
function cmdVozNeuralAviso(m){ const t=/FALA_CHAVE_RECUSADA/.test(m)?'A Microsoft recusou a chave da voz Ultron. Confira a chave e a região em “trocar a chave” no seletor de voz.':/FALA_COTA/.test(m)?'A cota da voz Ultron acabou por agora.':/FALA_SEM_CHAVE/.test(m)?'':'Não consegui falar com a voz Ultron.';
  if(!t || CMDV.neuralAviso===t) return; CMDV.neuralAviso=t; toast(t+' Sigo com o efeito sobre a voz do macOS.','warn'); }
/** Cadastra a chave da voz Ultron no cofre da conta. Cancelar não muda nada: o efeito continua sobre a voz do macOS. */
async function cmdVozUltronChave(){
  const chave=await sheetAsk({ title:'Voz Ultron: chave da Microsoft', text:'Com a chave do serviço de fala da Microsoft (Azure › Speech), a voz é a neural, bem mais natural. O texto das respostas faladas passa a ir pra Microsoft. Sem a chave, o efeito vai sobre a voz do macOS e nada sai do computador.', field:{ type:'password', placeholder:'chave do recurso Speech' }, ok:'continuar', cancel:'usar sem chave' });
  if(!chave) return false;
  const reg=await sheetAsk({ title:'Região do recurso', text:'Está ao lado da chave, na página do recurso.', field:{ placeholder:'ex.: brazilsouth' }, ok:'guardar' }); if(!reg) return false;
  if(!/^[a-z0-9]{3,30}$/i.test(reg.trim())){ toast('A região é uma palavra só, como brazilsouth. Não guardei nada.','warn'); return false; }
  try{ await trkSecretSave('AZURE_SPEECH_KEY', chave.trim()); await trkSecretSave('AZURE_SPEECH_REGION', reg.trim().toLowerCase()); }
  catch(e){ if(typeof showErr==='function') showErr(e,'Não consegui guardar a chave'); else toast('Não consegui guardar a chave','warn'); return false; }
  CMDV.neuralAte=0; CMDV.neuralAviso=''; return true;
}
async function cmdVozFxTroca(v){
  const trocar=v==='ultron-chave'; if(trocar) v='ultron'; lsSet('cmdvozfx', v||'natural'); cmdVozPaint();
  if(v==='ultron'){ let tem=false; try{ const st=await invokeQuiet('tracker_secret_status',{ names:['AZURE_SPEECH_KEY','AZURE_SPEECH_REGION'] }); tem=!!(st.AZURE_SPEECH_KEY.present && st.AZURE_SPEECH_REGION.present); }catch(_){ }
    if(trocar || !tem) await cmdVozUltronChave(); }
  if(CMDV.on) cmdSpeak('Esta é a voz que vai ler as respostas.');
}
async function cmdSpeakFx(text, fx, fim){
  const seq=CMDV.falaSeq, ctx=cmdVozCtx(), voz=cmdVozNome();
  if(!ctx || typeof invokeQuiet!=='function') return false;
  let b64='', neural=false;
  if(fx.neural && !(CMDV.neuralAte>Date.now())){
    try{ b64=await invokeQuiet('comando_fala_neural',{ texto:text }); neural=true; }
    catch(e){ const m=String((e&&e.message)||e); cmdVozLog('voz neural indisponível ('+m.slice(0,60)+') · efeito sobre a voz do macOS'); CMDV.neuralAte=Date.now()+60000; cmdVozNeuralAviso(m); }
    if(seq!==CMDV.falaSeq) return true;
  }
  if(!b64) try{ b64=await invokeQuiet('comando_fala',{ texto:text, voz, ritmo:cmdVozFxRitmo(fx) }); }catch(e){ cmdVozLog('voz tratada indisponível ('+String((e&&e.message)||e).slice(0,60)+') · usando a do sistema'); CMDV.fxFalhou=true; return false; }
  if(seq!==CMDV.falaSeq) return true; // calaram ou veio outra fala enquanto gravava
  try{
    const bin=atob(b64), u8=new Uint8Array(bin.length); for(let i=0;i<bin.length;i++) u8[i]=bin.charCodeAt(i);
    const buf=await new Promise((ok,no)=>{ try{ const p=ctx.decodeAudioData(u8.buffer, ok, no); if(p&&p.then) p.then(ok,no); }catch(e){ no(e); } });
    if(seq!==CMDV.falaSeq) return true;
    const src=ctx.createBufferSource(); src.buffer=buf; src.playbackRate.value=neural?1:(fx.tom||1); if(fx.puro) src.buffer.copyToChannel(cmdVozUltron(src.buffer.getChannelData(0), src.buffer.sampleRate), 0); cmdVozCadeia(ctx, src, fx);
    CMDV.src=src; src.onended=()=>{ if(CMDV.src===src) CMDV.src=null; fim(); }; src.start();
    cmdVozLog('falando com tratamento '+fx.nome+' · '+(neural?'voz neural':voz||'voz do sistema')+' · '+buf.duration.toFixed(1)+'s');
    return true;
  }catch(e){ cmdVozLog('voz tratada falhou ao tocar ('+String((e&&e.message)||e).slice(0,60)+') · usando a do sistema'); CMDV.fxFalhou=true; return false; }
}
function cmdSpeakSistema(text, fim){
  const u=new SpeechSynthesisUtterance(text); u.lang='pt-BR'; u.rate=1.05;
  const vs=speechSynthesis.getVoices(), nome=lsGet('cmdvoz')||'', v=vs.find(x=>x.name===nome)||cmdVozMelhor(vs); if(v){ u.voice=v; u.lang=v.lang; }
  u.onend=fim; u.onerror=fim; speechSynthesis.speak(u);
}
function cmdSpeak(text){
  text=String(text||'').replace(/\s+/g,' ').trim(); if(!CMDV.on) return;
  if(!text || !window.speechSynthesis){ cmdVoiceListen(true); return; }
  if(text.length>500) text=text.slice(0,500);
  try{ cmdVozCala(); cmdVoiceListen(false);
    CMDV.speaking=true; CMDV.falaTx=text; const seq=CMDV.falaSeq;
    const fim=()=>{ if(!CMDV.speaking || seq!==CMDV.falaSeq) return; CMDV.speaking=false; cmdVoicePaint(); if(CMDV.on) cmdVoiceListen(true); };
    const fx=CMDV.fxFalhou?null:cmdVozFx();
    if(fx) cmdSpeakFx(text, fx, fim).then(ok=>{ if(!ok && seq===CMDV.falaSeq && CMDV.on) cmdSpeakSistema(text, fim); });
    else cmdSpeakSistema(text, fim);
    cmdVoicePaint();
  }catch(_){ CMDV.speaking=false; cmdVoiceListen(true); }
}
// a voz padrão: a melhor em português que o sistema tem — Premium/Aprimorada primeiro, depois as naturais (Luciana…);
// as de brincadeira do macOS (Eddy, Grandma, Rocko…) vêm antes no alfabeto e eram escolhidas — ficam por último
const CMD_VOZ_RUIM=/^(eddy|flo|grandma|grandpa|reed|rocko|sandy|shelley|albert|bad news|bahh|bells|boing|bubbles|cellos|jester|organ|superstar|trinoids|whisper|wobble|zarvox|fred|junior|kathy|ralph)\b/i;
function cmdVozNota(v){ const n=String(v&&v.name||''), l=String(v&&v.lang||''); let p=0;
  if(/^pt[-_]BR/i.test(l)) p+=100; else if(/^pt/i.test(l)) p+=60; else return -1;
  if(/premium/i.test(n)) p+=30; else if(/enhanced|aprimorad|melhorad/i.test(n)) p+=20;
  if(CMD_VOZ_RUIM.test(n)) p-=50; return p; }
function cmdVozMelhor(vs){ let m=null, mp=-1; for(const v of (vs||[])){ const p=cmdVozNota(v); if(p>mp){ m=v; mp=p; } } return m; }
// as vozes instaladas no macOS (inclusive as que a pessoa baixou em Ajustes do Sistema): português primeiro
function cmdVozes(){ let vs=[]; try{ vs=speechSynthesis.getVoices()||[]; }catch(_){ } return vs.slice().sort((a,b)=>cmdVozNota(b)-cmdVozNota(a) || a.name.localeCompare(b.name)); }
function cmdVozPaint(){ const fxs=$id('cmdVozFx'); if(fxs){ const cur=lsGet('cmdvozfx')||'natural'; fxs.hidden=!CMDV.on || !!CMDV.fxFalhou; const h=Object.keys(CMD_VOZ_FX).map(k=>`<option value="${k}"${k===cur?' selected':''}>voz ${esc(CMD_VOZ_FX[k].nome)}</option>`).join('')+`<option value="nenhum"${cur==='nenhum'?' selected':''}>sem tratamento</option>`+(cur==='ultron'?'<option value="ultron-chave">trocar a chave da voz Ultron…</option>':''); if(fxs.__h!==h){ fxs.__h=h; fxs.innerHTML=h; } fxs.value=CMD_VOZ_FX[cur]||cur==='nenhum'?cur:'natural'; }
  const sel=$id('cmdVoz'); if(!sel) return; const vs=cmdVozes(), cur=lsGet('cmdvoz')||''; sel.hidden=!CMDV.on || !vs.length;
  const h=`<option value="">voz padrão</option>`+vs.map(v=>`<option value="${escA(v.name)}"${v.name===cur?' selected':''}>${esc(v.name)} · ${esc(v.lang)}</option>`).join(''); if(sel.__h!==h){ sel.__h=h; sel.innerHTML=h; } }
try{ if(window.speechSynthesis) speechSynthesis.addEventListener('voiceschanged', ()=>cmdVozPaint()); }catch(_){ }
function cmdVoiceToggle(){
  CMDV.on=!CMDV.on;
  if(!CMDV.on){ CMDV.speaking=false; cmdVoiceListen(false); cmdVozCala(); cmdVozAviso(''); cmdVozLog('desligada'); return cmdVoicePaint(); }
  CMD.spoken=cmdMsgs().length; // só fala o que vier a partir de agora
  CMDV.fxFalhou=false; cmdVozCtx(); // o clique libera o áudio do app; voz tratada tenta de novo a cada vez que liga
  CMDV.vazias=0; CMDV.semInicio=0; CMDV.abortos=0; CMDV.fatal=false; cmdVozLog('ligada · reconhecimento '+(cmdVoiceApi()?'disponível':'INDISPONÍVEL')+' · vozes '+(()=>{ try{ return speechSynthesis.getVoices().length; }catch(_){ return '?'; } })());
  if(cmdVoiceApi()) cmdVoiceListen(true);
  else toast('Vou ler as respostas em voz alta. Pra falar, use o ditado do macOS neste campo (tecla do microfone, ou Fn duas vezes).','info');
  cmdVoicePaint();
}
// a fala de uma resposta = os parágrafos dela (listas e botões ficam na tela)
function cmdSpeakNew(log){
  const ms=cmdMsgs(); if(!CMDV.on || CMD.busy || ms.length<=CMD.spoken) return; const m=ms[ms.length-1]; CMD.spoken=ms.length; if(!m || m.r!=='bot'){ if(m && m.r==='sys') cmdVoiceListen(true); return; }
  const bubs=log.querySelectorAll('.cmdmsg.bot .cmdbub'), bub=bubs[bubs.length-1]; if(!bub) return;
  const ps=[...bub.querySelectorAll(':scope > p:not(.cmdhint), :scope > .cmdquote')].map(n=>n.textContent).join(' ');
  cmdSpeak(ps||bub.textContent);
}

// ---------- página ----------
// revisão da interface (11/12): as três perguntas mais usadas viraram os NÚMEROS do topo (cmdAgoraHtml) — sobram aqui as outras
const CMD_CHIPS=['Alguma tarefa parou?','Alguém mexe no mesmo arquivo?','O que tem na fila de issues?','Como estão os épicos?'];
// BARRA "AGORA": os números da Central (flowCounts, a régua única) no topo do Comando; cada um é um botão que pergunta por ele
function cmdAgoraItens(c){ c=c||{}; return [
  { k:'voce', n:+c.aguardando||0, um:'precisa de você', mais:'precisam de você', dizer:'O que está me esperando?' },
  { k:'rodando', n:+c.rodando||0, um:'rodando', mais:'rodando', dizer:'Como estão os agentes?' },
  { k:'revisar', n:+c.prontas||0, um:'pronta pra revisar', mais:'prontas pra revisar', dizer:'O que está pronto pra aprovar?' },
  { k:'hoje', n:+c.hoje||0, um:'concluída hoje', mais:'concluídas hoje', dizer:'O que foi concluído hoje?' } ]; }
function cmdAgoraHtml(c){ return cmdAgoraItens(c).map(i=>`<button type="button" class="cmdtopo-b${i.n?'':' z'}" data-k="${i.k}" data-cmdchip="${escA(i.dizer)}" title="${escA('Perguntar: '+i.dizer)}"><b>${i.n}</b> ${esc(i.n===1?i.um:i.mais)}</button>`).join(''); }
function cmdMount(){
  const pg=$id('comandoPage'); if(!pg || CMD.mounted) return; CMD.mounted=true;
  pg.innerHTML=`<div class="cmdpg"><section class="cmdchat" aria-label="Comando">
      <header class="cmdtopo"><div class="cmdtopo-t"><b id="cmdOla">Comando</b><span>Pergunte ou mande fazer. Os números são do projeto aberto: clique num deles pra perguntar.</span></div><div class="cmdtopo-n" id="cmdAgoraN"></div><button type="button" class="btn sm quiet cmdpainelbtn" id="cmdPainelBtn" title="mostrar ou esconder as tarefas e as suas pendências"></button></header>
      <div class="cmdlog" id="cmdLog" aria-live="polite"></div>
      <div class="cmdcomp">${typeof cmdHudHtml==='function'?cmdHudHtml():''}<div class="cmdchips">${CMD_CHIPS.map(c=>`<button type="button" class="cmdchip" data-cmdchip="${escA(c)}">${esc(c)}</button>`).join('')}</div>
        <div class="cmdvozst" id="cmdVozSt" role="status" aria-live="polite" hidden></div><div class="cmdac" id="cmdAc" role="listbox" aria-label="sugestões" hidden></div><form class="cmdbar cmdbox" id="cmdForm"><div class="attrow cmdpend" id="cmdPend" style="display:none" aria-label="anexos desta mensagem"></div><textarea class="in" id="cmdQ" rows="1" placeholder="${CMD_PH}" autocomplete="off" spellcheck="false" aria-label="comando"></textarea><div class="cmdbox-row"><button type="button" class="btn sm cc-clip cmdclip" id="cmdAtt" title="anexar print, PDF ou arquivo — ou cole (⌘V) / arraste pra cá" aria-label="anexar">${typeof CHAT_CLIP_SVG!=='undefined'?CHAT_CLIP_SVG:'+'}<span class="cmdtool-t">Anexar</span></button><button type="button" class="btn sm cmdtool" data-cmdins="@" title="citar uma tarefa: escreva @ e escolha"><b>@</b><span class="cmdtool-t">Tarefa</span></button><button type="button" class="btn sm cmdtool" data-cmdins="/" title="ver os comandos: escreva / e escolha"><b>/</b><span class="cmdtool-t">Comandos</span></button><select class="in cmdvoz cmdvozfx" id="cmdVozFx" hidden aria-label="tratamento da voz" title="Tratamento aplicado à voz — feito aqui na máquina; só a Ultron com chave usa a internet"></select><select class="in cmdvoz" id="cmdVoz" hidden aria-label="voz que lê as respostas" title="Voz que lê as respostas — as que você baixa em Ajustes do Sistema › Acessibilidade › Conteúdo Falado aparecem aqui"></select><button type="button" class="btn sm cmdmic" id="cmdMic" aria-pressed="false"></button><span class="cmdbox-sp"></span><button type="button" class="btn sm" id="cmdStop" style="display:none">${IC.stop||''} parar</button><button class="btn primary sm" id="cmdSend" aria-label="enviar" title="enviar (Enter)"><svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 13V3M3.6 7.2 8 2.8l4.4 4.4"/></svg></button></div></form></div>
    </section><aside class="cmdside" id="cmdSide" aria-label="painel dos agentes"></aside></div>`;
  // a caixa cresce com a mensagem (até ~8 linhas, depois rola): Enter envia, Shift+Enter quebra linha
  const cmdEnvia=()=>{ const q=$id('cmdQ'), v=q.value, pend=CMD.pend||[], esperaSim=typeof CMDAG!=='undefined' && CMDAG.espera && !CMDAG.espera.done;
    if(!v.trim() && !pend.length) return;
    // ocupado: avisa e NÃO apaga o que a pessoa escreveu nem os anexos (antes o texto sumia)
    if(CMD.busy && !esperaSim){ toast('espere a resposta — ou pare','warn'); return; }
    const atts=esperaSim?[]:pend.splice(0); q.value=''; cmdGrow(); if(typeof cmdAnexosPaint==='function') cmdAnexosPaint();
    cmdSay(v.trim()||(atts.length?(atts.length===1?'Veja o anexo.':'Veja os anexos.'):''), undefined, atts); };
  $id('cmdForm').addEventListener('submit', e=>{ e.preventDefault(); cmdEnvia(); });
  { const q=$id('cmdQ'); q.addEventListener('input', ()=>{ cmdGrow(); cmdAcPaint(); }); q.addEventListener('click', cmdAcPaint); q.addEventListener('blur', ()=>setTimeout(()=>{ const b=$id('cmdAc'); if(b && !b.contains(document.activeElement)){ CMDAC.on=false; b.hidden=true; } }, 150));
    q.addEventListener('keydown', e=>{
      if(CMDAC.on){ if(e.key==='ArrowDown'||e.key==='ArrowUp'){ e.preventDefault(); const n=CMDAC.itens.length; CMDAC.sel=(CMDAC.sel+(e.key==='ArrowDown'?1:n-1))%n; return cmdAcPaint(); }
        if((e.key==='Enter'&&!e.shiftKey)||e.key==='Tab'){ e.preventDefault(); return cmdAcPick(CMDAC.sel); } if(e.key==='Escape'){ e.preventDefault(); CMDAC.on=false; $id('cmdAc').hidden=true; return; } }
      if(e.key==='Enter' && !e.shiftKey && !e.isComposing){ e.preventDefault(); cmdEnvia(); } });
    $id('cmdAc').addEventListener('mousedown', e=>{ const b=e.target.closest('[data-cmdac]'); if(b){ e.preventDefault(); cmdAcPick(+b.dataset.cmdac); } }); }
  $id('cmdStop').onclick=()=>{ if(typeof CMDAG!=='undefined' && CMDAG.on){ CMD.stopping=true; invoke('comando_agente_stop').catch(()=>{}); if(CMD.asking && CMD.pv) invoke('comando_portavoz_stop').catch(()=>{}); return; } if(CMD.asking && CMD.pv){ invoke('comando_portavoz_stop').catch(()=>{}); return; } if(!CMD.busy) return; CMD.stopping=true; invoke('project_chat_stop').catch(()=>{}); };
  $id('cmdMic').onclick=cmdVoiceToggle; cmdVoicePaint(); if(typeof cmdAnexosWire==='function') cmdAnexosWire();
  $id('cmdVozFx').onchange=(e)=>{ cmdVozFxTroca(e.target.value); };
  $id('cmdVoz').onchange=(e)=>{ lsSet('cmdvoz', e.target.value||''); if(CMDV.on) cmdSpeak('Esta é a voz que vai ler as respostas.'); };
  pg.addEventListener('click', cmdClick);
  pg.addEventListener('change', e=>{ if(typeof pdChange==='function') pdChange(e); });
  pg.addEventListener('submit', e=>{
    { const f0=e.target.closest&&e.target.closest('[data-pdform]'); if(f0){ e.preventDefault(); if(typeof pdSubmit==='function') pdSubmit(); return; } }
    { const c=e.target.closest&&e.target.closest('[data-cmdconv]'); if(c){ e.preventDefault(); const i=c.querySelector('input'), v=i.value.trim(); if(!v || CMD.asking) return; i.value=''; const th=typeof cmdThreadDe==='function'?cmdThreadDe(c.dataset.cmdconv):null; cmdConferir(c.dataset.cmdconv, v, th&&th.modo==='conferir'&&th.state!=='wait'?{ thread:th }:undefined); return; } } // continuar a conversa com o porta-voz, no mesmo cartão
    const f=e.target.closest&&e.target.closest('[data-cmdinst]'); if(!f) return; e.preventDefault(); const i=f.querySelector('input'), v=i.value.trim(); if(!v) return;
    const id=f.dataset.cmdinst; i.value=''; Promise.resolve(typeof tiSend==='function'?tiSend(id, (f.dataset.pre||'')+v):false).then(ok=>{ if(ok!==false){ toast('instrução enviada — a IA continua','ok'); const h=CMD.hist[id], antes=((h&&h.items)||[]).length; if(h) h.at=0; cmdHistLoad(id); if(typeof cmdAcompanhar==='function') cmdAcompanhar(id, (f.dataset.pre||'')+v, antes); } else i.value=v; }).catch(e2=>{ i.value=v; showErr(e2,'Não consegui enviar a instrução'); }); });
}
// AUTOCOMPLETAR: "/" lista as ações, "@" lista as tarefas. Setas escolhem, Enter/Tab completa, Esc fecha.
const CMDAC={ on:false, itens:[], sel:0, tok:null };
function cmdAcItens(tok){
  if(tok.tipo==='acao'){ const vistos=new Set(), out=[]; Object.keys(CMD_SLASH).forEach(k=>{ const a=CMD_SLASH[k]; if(!k.startsWith(tok.q) || vistos.has(a)) return; vistos.add(a); out.push({ ins:'/'+k+' ', t:'/'+k, d:CMD_ACAO_TX[a]||a }); }); return out.slice(0,9); }
  return cmdRefs().filter(r=>!tok.q || cmdNorm(r.ref).includes(tok.q) || cmdNorm(r.title).includes(tok.q)).slice(0,8).map(r=>({ ins:'@'+r.ref+' ', t:r.ref, d:r.title+(r.proj?' · '+r.proj:''), st:r.st }));
}
function cmdAcPaint(){ const box=$id('cmdAc'), q=$id('cmdQ'); if(!box||!q) return; const tok=cmdToken(q.value, q.selectionStart); CMDAC.tok=tok; CMDAC.itens=tok?cmdAcItens(tok):[]; CMDAC.on=CMDAC.itens.length>0;
  if(CMDAC.sel>=CMDAC.itens.length) CMDAC.sel=0; box.hidden=!CMDAC.on;
  if(CMDAC.on) box.innerHTML=CMDAC.itens.map((x,i)=>`<button type="button" role="option" aria-selected="${i===CMDAC.sel}" class="cmdac-i${i===CMDAC.sel?' on':''}" data-cmdac="${i}"><span class="mono">${esc(x.t)}</span><span class="cmdac-d">${esc(x.d)}</span>${x.st?`<span class="cmdac-s">${esc(x.st)}</span>`:''}</button>`).join(''); }
function cmdAcPick(i){ const q=$id('cmdQ'), x=CMDAC.itens[i], tok=CMDAC.tok; if(!q||!x||!tok) return; const pos=q.selectionStart, v=q.value; q.value=v.slice(0, tok.ini)+x.ins+v.slice(pos); const c=tok.ini+x.ins.length; q.focus(); try{ q.setSelectionRange(c,c); }catch(_){ } cmdGrow(); cmdAcPaint(); }
function cmdGrow(){ const q=$id('cmdQ'); if(!q) return; q.style.height='auto'; const h=Math.min(q.scrollHeight+2, 200); q.style.height=h+'px'; q.style.overflowY=q.scrollHeight>200?'auto':'hidden'; }
function cmdClick(e){
  if(typeof pdClick==='function' && e.target.closest('[data-pdliga],[data-pdsolta],[data-pdapaga],[data-pdconclui],[data-pdver]')){ pdClick(e); return; }
  if(e.target.closest('#cmdPainelBtn')){ lsSet('cmdpainel', lsGet('cmdpainel')==='fechado'?'aberto':'fechado'); CMD.sideHtml=null; cmdPaint(); return; }
  const b=e.target.closest('[data-cmdsel],[data-cmdchip],[data-cmdopen],[data-cmdstop],[data-cmdgo],[data-cmdstart],[data-cmdform],[data-cmdlk],[data-cmdcopy],[data-cmdcopymsg],[data-cmdmais],[data-cmdepic],[data-cmdepopen],[data-cmddo],[data-cmdepact],[data-cmdsug],[data-cmdmandar],[data-cmdcross],[data-cmdia],[data-cmdprop],[data-cmdplano],[data-cmdx],[data-cmdpre]'); if(!b) return;
  if(b.dataset.cmdpre!==undefined){ const q=$id('cmdQ'); if(b.dataset.id) CMD.sel=b.dataset.id; if(q){ if(!q.value.trim()) q.value=b.dataset.cmdpre; cmdGrow(); q.focus(); try{ q.setSelectionRange(q.value.length, q.value.length); }catch(_){ } } return; } // começa a frase na caixa do chat
  if(b.dataset.cmdx) return cmdPoder(b); // diff, provas, aprovar, radar (89-comando-poderes)
  if(b.dataset.cmdplano){ const m=cmdMsgs()[+b.dataset.cmdplano]; if(!m||m.done) return; cmdLog({ via:'decisao', pedido:m.plan.pedido||'', plano:cmdPlanoCurto(m.plan), res:b.dataset.ok?'sim':'nao' }); if(!b.dataset.ok){ m.done='nao'; return cmdPaint(true); } m.done='run'; cmdPaint(true); return cmdRunPlan(m.plan).then(()=>{ m.done='sim'; cmdPaint(true); }); }
  if(b.dataset.cmdprop){ const m=cmdMsgs()[+b.dataset.cmdprop]; if(!m||m.done) return; m.done=b.dataset.ok?'sim':'nao'; cmdPaint(true); if(m.done==='sim') cmdDo(m.it); return; }
  if(b.dataset.cmdia){ CMD.sel=b.dataset.id||CMD.sel; return cmdSay(b.dataset.cmdia, true); }
  if(b.dataset.cmdsug) return cmdSuggest(b.dataset.cmdsug);
  if(b.dataset.cmdcross) return (typeof switchToProjectTask==='function')?switchToProjectTask(b.dataset.cmdcross, b.dataset.id):undefined;
  if(b.dataset.cmdmandar){ const m=cmdMsgs()[+b.dataset.cmdmandar]; if(!m||!m.ins||m.sent) return; b.disabled=true;
    return Promise.resolve(tiSend(m.id, m.ins)).then(ok=>{ if(ok!==false){ m.sent=true; toast('enviado ao agente — ele continua','ok'); const h=CMD.hist[m.id]; if(h) h.at=0; cmdHistLoad(m.id); } cmdPaint(true); }).catch(e=>{ showErr(e,'Não consegui mandar pro agente'); cmdPaint(true); }); }
  if(b.dataset.cmdepact) return cmdEpicAct(b.dataset.id, b.dataset.cmdepact, b.dataset.wave);
  if(b.dataset.cmdlk) return openExternal(b.dataset.cmdlk);
  if(b.dataset.cmdmais){ CMD.mostra=Math.max(CMD_MOSTRA, CMD.mostra||CMD_MOSTRA)+CMD_MOSTRA; const log=$id('cmdLog'), h0=log?log.scrollHeight:0; cmdPaint(); if(log) log.scrollTop+=log.scrollHeight-h0; return; }
  if(b.dataset.cmdcopymsg!==undefined){ const m=cmdMsgs()[+b.dataset.cmdcopymsg]; let tx=''; if(m){ if(m.r==='you' || m.k==='md' || m.k==='txt' || !m.k) tx=String(m.text||''); else { const bub=b.parentElement&&b.parentElement.querySelector('.cmdbub'); tx=bub?bub.innerText.trim():''; } }
    try{ if(!tx) throw 0; navigator.clipboard.writeText(tx); toast('mensagem copiada','ok'); }catch(_){ toast('não consegui copiar','warn'); } return; }
  if(b.dataset.cmdcopy){ try{ navigator.clipboard.writeText(b.dataset.cmdcopy); toast('copiado','ok'); }catch(_){ toast('não consegui copiar','warn'); } return; }
  if(b.dataset.cmdepic) return cmdDo({ k:'epico', id:b.dataset.cmdepic });
  if(b.dataset.cmdepopen) return (typeof epOpenById==='function')?epOpenById(b.dataset.cmdepopen):undefined;
  if(b.dataset.cmddo) return cmdDo(b.dataset.cmddo==='ambiente'?{ k:'ambiente', id:b.dataset.id, on:!!b.dataset.on }:{ k:b.dataset.cmddo, id:b.dataset.id||'' });
  if(b.dataset.cmdstart) return cmdStartIssue(b.dataset.cmdstart);
  if(b.dataset.cmdform){ const i=cmdIssue(b.dataset.cmdform); return i?trkIssueToTask(i, 'run'):undefined; }
  if(b.dataset.cmdchip!==undefined) return cmdSay(b.dataset.cmdchip, 'chip');
  if(b.dataset.cmdsel){ CMD.sel=b.dataset.cmdsel; CMD.view=''; cmdPaint(); return openTaskById(b.dataset.cmdsel); } // clicar numa tarefa abre a aba dela
  if(b.dataset.cmdsel!==undefined){ CMD.sel=b.dataset.cmdsel; CMD.view=''; if(CMD.sel) cmdHistLoad(CMD.sel); cmdPaint(); const s=$id('cmdSide'); if(s) s.scrollTop=0; return; }
  if(b.dataset.cmdopen) return openTaskById(b.dataset.cmdopen);
  if(b.dataset.cmdstop) return cmdStopTasks([b.dataset.cmdstop]);
  if(b.dataset.cmdgo){ const k=b.dataset.cmdgo; return cmdTela(k==='central'?'flow':k); }
}
async function cmdStopTasks(ids, sem){
  const ts=ids.map(cmdTask).filter(Boolean); if(!ts.length) return false;
  if(!sem && !await askYes(`Parar ${nPl(ts.length,'agente','agentes')}?\n\n${ts.map(t=>'• '+(cmdCode(t)?cmdCode(t)+' ':'')+mdTitle(t.title||'')).join('\n')}\n\nO que já foi feito fica salvo na branch. Dá pra retomar depois.`, 'Parar')) return false;
  for(const t of ts){ try{ await stopTask(t.id); }catch(_){ } }
  cmdMsgs().push({ r:'bot', k:'txt', text:`Parei ${nPl(ts.length,'agente','agentes')}. O trabalho feito está salvo na branch de cada tarefa.` }); cmdPaint(true); return true;
}
function cmdTela(k){ if(k==='flow'||k==='aprovar') return openTab(k); return (typeof semIr==='function' && ['meu','semana','entregas','issues','projetos','nova'].includes(k))?semIr(k):openTab(k); }
function cmdResolve(text){ const all=cmdTasks().concat(cmdAllTasks().filter(taskEncerrada)); // abertas primeiro; as entregues ainda respondem por provas e links
  return cmdIntent(text, all.map(t=>({ id:t.id, code:cmdCode(t), title:mdTitle(t.title||'') })), cmdEpics(), CMD.sel||''); }
/** Executa UMA ação (vinda da frase da pessoa, de um botão ou da linha "ACAO:" da IA). true = tratou. */
async function cmdDo(it){
  if(it && it.id && ['tarefa','porque','feito','provas'].includes(it.k)) await cmdProvasFrescas(it.id, 5000); // os números da tarefa, lidos agora
  const ms=cmdMsgs(), L=cmdTasks(), say=(text)=>{ if(it.quiet){ it.out=text; return true; } ms.push({ r:'bot', k:'txt', text }); cmdPaint(true); return true; };
  if(it.id && it.k!=='arquivos') CMD.view=''; // agir numa tarefa volta o painel pra ela (sai do diff, das provas e do radar)
  switch(it.k){
    case 'status': case 'espera': case 'erro': case 'epicos': ms.push({ r:'bot', k:it.k }); cmdPaint(true); return true;
    case 'epico': if(it.act){ cmdPaint(true); await cmdEpicAct(it.id, it.act, 0, it.sem); return true; }
      ms.push({ r:'bot', k:'epico', id:it.id }); cmdPaint(true); cmdEpicLoad(it.id).then(()=>cmdPaint()); return true;
    case 'tarefa': case 'porque': CMD.sel=it.id; cmdHistLoad(it.id); ms.push({ r:'bot', k:it.k, id:it.id }); cmdPaint(true); return true;
    case 'link': ms.push({ r:'bot', k:'link', id:it.id }); cmdPaint(true); return true;
    case 'feito': CMD.sel=it.id; ms.push({ r:'bot', k:'feito', id:it.id }); cmdPaint(true); cmdHistFetch(it.id).then(()=>cmdPaint()); return true;
    case 'encerrar': { const t=cmdTask(it.id); if(!t) return say('Essa tarefa não está nesta máquina.'); if(typeof encerrarTarefa!=='function') return say('Encerrar não está disponível nesta versão.');
      cmdPaint(true); if(taskEncerrada(t)) return say(`A ${cmdCode(t)||'tarefa'} já estava encerrada.`);
      const ok=await encerrarTarefa(it.id, it.motivo!=null?{ motivo:it.motivo }:{ anchor:$id('cmdQ') }); // a folha do app confirma, pede o motivo e dá 4 s pra desfazer
      it.ok=!!ok; if(ok){ if(CMD.sel===it.id) CMD.sel=''; return say(`Encerrei a ${cmdCode(t)||'tarefa'} sem entregar.`); } if(it.quiet){ it.out='ficou como estava'; return true; } ms.push({ r:'sys', text:'a tarefa ficou como estava' }); cmdPaint(true); return true; }
    case 'ambiente': { const t=cmdTask(it.id); if(!t) return say('Essa tarefa não está nesta máquina.'); if(typeof envUp!=='function') return say('A prévia não está disponível nesta versão.');
      if(it.on===false){ await envDown(it.id); return say(`Desliguei o ambiente da ${cmdCode(t)||'tarefa'}.`); }
      CMD.sel=it.id; ms.push({ r:'bot', k:'ambiente', id:it.id }); cmdPaint(true);
      { const s0=(typeof envSt==='function')?envSt(it.id):null; if(s0 && s0.view && s0.view.ready && s0.view.url) return true; } // já está no ar: só devolve o endereço
      { const tick=setInterval(()=>{ if(cmdAtiva()) cmdPaint(); }, 1500); envUp(it.id).catch(()=>{}).finally(()=>{ clearInterval(tick); cmdPaint(true); }); } return true; }
    case 'continuar': { const t=cmdTask(it.id); if(!t) return say('Essa tarefa não está nesta máquina.'); if(cmdIsRun(t)) return say(`A ${cmdCode(t)||'tarefa'} já está rodando.`);
      const antes=(await cmdHistFetch(it.id)).length;
      let ok=false; try{ ok=(await tiSend(it.id, 'Continue de onde parou.'))!==false; }catch(e){ showErr(e, 'Não consegui retomar a tarefa'); }
      if(ok){ CMD.sel=it.id; const h=CMD.hist[it.id]; if(h) h.at=0; cmdHistLoad(it.id); if(typeof cmdAcompanhar==='function'){ cmdAcompanhar(it.id, 'Continue de onde parou.', antes); it.out='enviada'; return true; } } return say(ok?`Mandei a ${cmdCode(t)||'tarefa'} continuar de onde parou.`:'Não consegui retomar a tarefa.'); }
    case 'arquivos': return cmdArquivos(it.id);
    case 'prontas': return cmdProntas();
    case 'radar': cmdRadarAbrir(); return true;
    case 'perguntar': cmdConferir(it.id, it.text); return true;
    case 'perguntar-direto': cmdAskAgent(it.id, it.text||'Como esta tarefa está de verdade agora?'); return true;
    case 'provas': { const t=it.id?cmdTask(it.id):null; if(t){ CMD.sel=t.id; cmdHistLoad(t.id); try{ apEnsure(t); }catch(_){ } } ms.push({ r:'bot', k:'provas', id:it.id||'' }); cmdPaint(true); return true; }
    case 'abrir': say('Abrindo a tarefa.'); openTaskById(it.id); return true;
    case 'tela': say('Abrindo.'); cmdTela(it.tela); return true;
    case 'instruir': { const t=cmdTask(it.id); if(!t) return say('Essa tarefa não está nesta máquina.');
      it.text=String(it.text||'').replace(/\s+/g,' ').trim(); // uma linha só: quebra de linha no terminal envia pela metade
      const antes=(await cmdHistFetch(it.id)).length;
      let ok=false; try{ ok=(await tiSend(it.id, it.text))!==false; }catch(e){ showErr(e, 'Não consegui enviar a instrução'); }
      if(ok){ CMD.sel=it.id; const h=CMD.hist[it.id]; if(h) h.at=0; cmdHistLoad(it.id);
        if(typeof cmdAcompanhar==='function'){ cmdAcompanhar(it.id, it.text, antes); it.out='enviada'; return true; } } // a conversa com o executor aparece no chat, ao vivo
      return say(ok?`Mandei pra IA da ${cmdCode(t)||'tarefa'}: “${it.text}”.`:'A instrução não foi enviada.'); }
    case 'parar': { const alvo=it.id?[it.id]:L.filter(cmdIsRun).map(t=>t.id);
      if(!alvo.length || (it.id && !cmdIsRun(cmdTask(it.id)))) return say(it.id?'Essa tarefa não está rodando agora.':'Nenhum agente rodando agora.');
      if(it.quiet){ if(it.id && cmdIsRun(cmdTask(it.id))) try{ await stopTask(it.id); }catch(_){ } return true; }
      if(!await cmdStopTasks(alvo, it.sem)){ ms.push({ r:'sys', text:'cancelado — nada foi parado' }); cmdPaint(true); } return true; }
    case 'fila': case 'issue': { cmdPaint(true); await cmdIssuesEnsure();
      // "EAN-13", "UTF-8"… parecem código mas não são issue: sem pedido de começar e sem achar no painel, é pergunta livre
      if(it.k==='issue' && !it.go && !cmdIssue(it.code) && !cmdIssueTask(it.code)) return false;
      ms.push(it.k==='fila'?{ r:'bot', k:'fila' }:(it.link && cmdIssue(it.code) && !cmdIssueTask(it.code))?{ r:'bot', k:'isslink', code:it.code }:{ r:'bot', k:'issue', code:it.code }); cmdPaint(true); return true; }
  }
  return false;
}
// DIÁRIO: cada pedido, por onde foi entendido, quanto demorou, o plano e o que a pessoa decidiu (só nesta máquina)
function cmdLog(o){ try{ invokeQuiet('comando_log',{ line:JSON.stringify(Object.assign({ t:Date.now(), proj:pathBase(cmdRepo()) }, o)) }).catch(()=>{}); }catch(_){ } }
function cmdPlanoCurto(P){ return ((P&&P.passos)||[]).map(p=>({ a:p.acao, t:(p.alvos||[]).map(x=>x.code||x.ref), f:p.faltam&&p.faltam.length?p.faltam:undefined })); }
// as tarefas que a IA pode citar, cada uma com um identificador estável (o código, ou T1, T2… quando não tem)
// Tarefa SEM código ganha um número (T1, T2…) que é DELA até o app fechar. Antes era a posição na lista: a lista reordena
// quando uma tarefa muda de estado, e o "T6" que o agente leu num passo virava OUTRA tarefa no passo seguinte (varredura de 26/11).
const CMD_REFN={ de:{}, n:0 };
function cmdRefDe(id){ return CMD_REFN.de[id] || (CMD_REFN.de[id]='T'+(++CMD_REFN.n)); }
function cmdRefs(){ const home=cmdRepo(); return cmdTasks().map(t=>{ const code=cmdCode(t); return { id:t.id, ref:code||cmdRefDe(t.id), code, title:mdTitle(t.title||''), st:stLabel(taskSt(t)),
  proj:(t.repo&&t.repo!==home)?pathBase(t.repo):'', repo:t.repo||home, criada:cmdDia(t.createdAt||t.created_at), mexida:cmdHa(t.updatedAt), foco:t.id===CMD.sel, q:(!t._cross&&cmdIsAsk(t))?cmdAskTitle(t):'', ops:(!t._cross&&cmdIsAsk(t))?((((cmdAsk(t)||{}).rows||[])[0]||{}).options||[]):[], fatos:cmdFatosCurtos(t) }; }); }
function cmdFatosCurtos(t){ if(t._cross || !cmdTask(t.id)) return ''; const out=[]; try{ if(typeof reqProofCache!=='undefined' && reqProofCache[t.id]!==undefined){ const rq=cmdReqs(t); if(rq.length) out.push(`${rq.filter(r=>r.ok).length} de ${rq.length} requisitos com prova`); } else if(typeof apEnsure==='function') apEnsure(t); }catch(_){ } { const h=CMD.hist[t.id], pa=t.prUrl?'':cmdPrAgente((h&&h.items)||[]); out.push(t.prUrl?'PR aberto':pa?'PR aberto pelo agente ('+pa+')':'sem PR'); } return out.join(', '); }
/** UMA mensagem do chat em texto (o que a pessoa disse, o que o Comando respondeu ou mostrou). É a memória que a IA lê. */
function cmdMsgTx(m){ return m.r==='you'?'Pessoa: '+cmdUma(m.text):m.r==='sys'?'':(m.k==='md'||m.k==='txt')?'Comando: '+cmdUma(m.text)
  :m.k==='plano'?'Comando propôs: '+(m.plan.passos||[]).map(p=>p.acao+(p.tarefas.length?' '+p.tarefas.join(', '):'')).join(' → ')+(m.done==='sim'?' (feito)':m.done==='nao'?' (a pessoa disse que não era isso)':'')
  :m.k==='pergunta'&&!m.text?'Comando '+(m.modo==='conferir'?'perguntou ao porta-voz':'entregou ao executor')+' da '+((cmdTaskAny(m.id)&&cmdCode(cmdTaskAny(m.id)))||'tarefa')+': «'+cmdUma(m.q)+'» (ainda sem resposta)'
  :m.k==='pergunta'&&m.text?(m.modo==='conferir'?'Porta-voz':'Executor')+' da '+((cmdTaskAny(m.id)&&cmdCode(cmdTaskAny(m.id)))||'tarefa')+' disse: '+String(m.text).replace(/\s+/g,' ').trim().slice(0,600)
  :m.k==='time'?'Comando mostrou ('+(m.titulo||'')+'): '+(m.tx||'')+(m.grupos||[]).map(g=>g.nome+' — '+(g.nota||'')+': '+(g.itens||[]).slice(0,4).map(i=>(i.code?i.code+' ':'')+String(i.titulo).slice(0,50)+(i.nota?' ('+i.nota+')':'')).join('; ')).join(' | ').slice(0,900)
  :m.k==='ciclo'?'Comando mostrou ('+(m.titulo||'')+(m.code?' de '+m.code:'')+'): '+String(m.tx||m.busy||'').slice(0,300)+((m.linhas||[]).some(l=>l.ok===false)?' — falhando: '+m.linhas.filter(l=>l.ok===false).map(l=>l.label).join(', '):'')
  :m.k==='aviso'?(m.ids||[]).map((id,i)=>{ const t=cmdTask(id); if(!t) return ''; const h=CMD.hist[id], say=h&&h.items?cmdLastSay(h.items):'', q=(m.tipos||[])[i]==='ask'?cmdAskTitle(t):'';
      return 'Comando avisou: '+(cmdCode(t)||mdTitle(t.title||''))+' — '+(CMD_TIPO[(m.tipos||[])[i]]||'')+(q?'. Pergunta dela: «'+cmdUma(q)+'»':'')+(say?'. O executor disse: «'+String(say).replace(/\s+/g,' ').trim().slice(0,600)+'»':''); }).filter(Boolean).join('\n'):'[Comando mostrou: '+m.k+(m.id&&cmdTaskAny(m.id)?' de '+(cmdCode(cmdTaskAny(m.id))||''):'')+']'; }
function cmdConversa(tudo){ return cmdMsgs().slice(-9, tudo?undefined:-1).map(cmdMsgTx).filter(Boolean); }
async function cmdProjeto(repo){ if(!repo || repo===cmdRepo()) return true; if(!window.switchProject) return false; try{ await window.switchProject(repo); }catch(_){ return false; } return cmdRepo()===repo; }
function cmdNovaHtml(p){ const o=(p.origem||[]).map(x=>esc(x.code||x.ref)).join(', ');
  return `<div class="cmdnova"><b>${esc(p.titulo||cmdUma(String(p.texto||'').split(/[.\n]/)[0]).slice(0,80))}</b>${p.texto?`<p>${esc(p.texto)}</p>`:''}${(p.requisitos||[]).length?`<div class="cmdhint">Pronto quando:</div><ul>${p.requisitos.map(r=>`<li>${esc(r)}</li>`).join('')}</ul>`:''}${o?`<div class="cmdhint">Referência: ${o}</div>`:''}</div>`; }
/** Tudo o que dá pra achar pelo que a pessoa disse: TODAS as issues do painel (não só a fila) e TODAS as tarefas (inclusive encerradas). */
function cmdDocs(){ const out=[]; try{ const sts=((typeof trk!=='undefined'&&trk&&trk.connector)||{}).statuses||[]; ((typeof trkIssues!=='undefined'&&trkIssues)||[]).forEach(i=>out.push({ tipo:'issue', code:i.code, title:cmdUma(i.title||'').slice(0,110), text:String(i.description||'').slice(0,1200), st:((sts.find(x=>x.id===i.status)||{}).label)||i.status||'', who:i.assignee?trkPretty(i.assignee):'' })); }catch(_){ }
  try{ cmdAllTasks().forEach(t=>out.push({ tipo:taskEncerrada(t)?'tarefa encerrada':'tarefa', code:cmdCode(t)||t.id, id:t.id, title:cmdUma(mdTitle(t.title||'')).slice(0,110), text:String(t.objective||'').slice(0,1200)+' '+((t.requirements||[]).map(r=>r.text||r).join(' ')).slice(0,600), st:(typeof stLabel==='function'?stLabel(taskSt(t)):t.status)||'' })); }catch(_){ }
  try{ if(typeof semItens==='function') semItens().filter(x=>x.card && !x.done).forEach(x=>out.push({ tipo:'cartão do time', code:x.code||'', title:cmdUma(x.titulo||'').slice(0,110), text:'', st:x.trav?'travado':x.esp?'esperando':'em andamento', who:x.who?(typeof personName==='function'?personName(x.who,{ noYou:false }):''):'sem dono' })); }catch(_){ }
  return out; }
function cmdAchados(pedido){ try{ return cmdAchar(pedido, cmdDocs(), 8); }catch(_){ return []; } }
function cmdIssuesPrompt(){ try{ if(!cmdTrkOn()) return []; const sts=(trk.connector||{}).statuses||[]; return cmdFila().slice(0,30).map(i=>({ code:i.code, title:cmdUma(i.title||'').slice(0,80), st:((sts.find(x=>x.id===i.status)||{}).label)||i.status||'', who:i.assignee?trkPretty(i.assignee):'' })); }catch(_){ return []; } }
function cmdPlanoHtml(m){ const P=m.plan, i=cmdMsgs().indexOf(m);
  const linha=(p, n)=>{ const ts=(p.alvos||[]).map(x=>`<b>${esc(x.code||x.ref)}</b> ${esc(x.title.length>46?x.title.slice(0,45)+'…':x.title)}${x.proj?` <span class="cmdhint">(${esc(x.proj)})</span>`:''}`);
    const falta=(p.faltam||[]).length?`<span class="cmdplan-x">não achei: ${esc(p.faltam.join(', '))}</span>`:'';
    return `<li><span class="cmdplan-a${CMD_MUTA.has(p.acao)?' m':''}">${esc(CMD_ACAO_TX[p.acao]||p.acao)}${p.alvo?' '+esc(p.alvo):''}${p.acao==='epico_acao'&&p.texto?': '+esc(p.texto):''}${p.acao==='pr_de_branch'?(()=>{ const x=(p.alvos||[])[0], t=x&&cmdAllTasks().find(k=>k.id===x.id), b=String(p.texto||'').trim()||(t&&t.branch)||''; return b?` <span class="cmdhint mono">da branch ${esc(b)}</span>`:''; })():''}${(p.acao==='criar_demanda'||p.acao==='criar_issue'||p.acao==='comecar_issue')&&!m.done?` <span class="cmdhint">· no projeto <b>${esc(p.projNome||pathBase(p.repo||cmdRepo()))}</b></span>`:''}${p.anexos&&p.anexos.length&&typeof cmdAnexosRotulo==='function'?` <span class="cmdhint">· com ${esc(cmdAnexosRotulo(p.anexos))}</span>`:''}</span>${ts.length?`<div class="cmdplan-t">${ts.join('<br>')}</div>`:''}${(p.acao==='instruir'||p.acao==='perguntar_agente'||p.acao==='ler_codigo')&&p.texto?`<div class="cmdins"><p>${esc(p.texto)}</p></div>`:''}${['criar_demanda','criar_issue','anotar_memoria','criar_skill','criar_epico'].includes(p.acao)?cmdNovaHtml(p):''}${['mover_issue','atribuir_issue','comentar_issue','mandar_time','passar_cartao','devolver_cartao'].includes(p.acao)&&p.texto?`<div class="cmdins"><p>${esc(p.texto)}</p></div>`:''}${falta}</li>`; };
  const pe=m.done==='sim'?'<span class="cmdhint">feito</span>':m.done==='run'?'<span class="cmdhint"><span class="pltyping"><i></i><i></i><i></i></span> fazendo…</span>':m.done==='nao'?'<span class="cmdhint">não fiz — me diga o que mudar</span>'
    :`<button type="button" class="btn sm primary" data-cmdplano="${i}" data-ok="1">Sim, fazer${P.passos.length>1?' tudo':''}</button><button type="button" class="btn sm quiet" data-cmdplano="${i}" data-ok="">Não é isso</button>`;
  return `<div class="cmdqa${m.done?'':' wait'}"><div class="cmdqa-h"><span class="cmdqa-who"><b>Entendi assim — confirma?</b></span></div><ol class="cmdplan">${P.passos.map(linha).join('')}</ol><div class="cmdiss-a">${pe}</div>${m.tarde&&!m.done?'<p class="cmdhint cmdplan-tarde">Este pedido ficou esperando você. O cartão continua valendo: confirme quando quiser.</p>':''}</div>`; }
/** Executa o plano, passo a passo, tarefa a tarefa (trocando de projeto quando a tarefa é de outro; volta no fim). */
async function cmdRunPlan(P){
  const ms=cmdMsgs(), say=(text)=>{ ms.push({ r:'bot', k:'txt', text }); cmdPaint(true); }; let home=cmdRepo();
  const MAP={ status:'status', abertas:'status', esperando:'espera', erros:'erro', fila_issues:'fila', epicos:'epicos', tarefa:'tarefa', porque:'porque', feito:'feito', provas:'provas', link:'link', abrir:'abrir', continuar:'continuar', encerrar:'encerrar', instruir:'instruir', arquivos:'arquivos', prontas:'prontas', radar:'radar' };
  for(const p of P.passos){
    try{
      if(p.acao==='tela'){ const tl=CMD_TELAS.find(x=>cmdNorm(p.alvo).includes(x[0])); if(tl) cmdTela(tl[1]); else say('Não conheço a tela “'+p.alvo+'”.'); continue; }
      if(p.acao==='ler_codigo'){ await cmdCodigo(p.texto||P.pedido||''); continue; }
      if(p.acao==='pendencias' && typeof pdTexto==='function'){ await pdCarrega(); say(pdTexto(pdLista(), pdEstadoDe)); continue; }
      if(typeof CMD_PEND!=='undefined' && CMD_PEND.has(p.acao)){ say(await pdAgir(p)); continue; }
      if(p.acao==='trocar_projeto'){ const L=(typeof projects!=='undefined'&&projects)||[], q=cmdNorm(p.alvo||p.texto), pj=L.find(x=>cmdNorm(x.name||pathBase(x.path))===q)||L.find(x=>q.length>=2&&cmdNorm(x.name||pathBase(x.path)).includes(q));
        if(!pj){ say('Não achei o projeto “'+(p.alvo||p.texto)+'”.'); continue; } if(await cmdProjeto(pj.path)){ home=pj.path; say('Projeto aberto: '+(pj.name||pathBase(pj.path))+'.'); } else say('Não consegui abrir esse projeto.'); continue; }
      if(p.acao==='criar_demanda'){ const tx=String(p.texto||'').trim(); if(tx.length<8){ say('Diga em uma frase o que a tarefa nova deve fazer.'); continue; }
        if(p.repo && p.repo!==cmdRepo()){ if(await cmdProjeto(p.repo)) home=p.repo; else { say('Não consegui abrir o projeto '+(p.projNome||pathBase(p.repo))+' pra criar a tarefa nele. Nada foi criado.'); continue; } }
        const d=aiDefaults(), cr=ndKindCreate(p.bug?'fix':'build'), pol=(typeof ntPolicy!=='undefined'&&ntPolicy)||{};
        const payload={ start:true, title:cmdUma(tx.split(/[.\n]/)[0]).slice(0,80), workflow:null, agents:null, engine:defaultAiEngine(), model:d.model||null, advisor:d.advisor, approval:'auto', owns:cr.owns||null, off:null, objective:tx, deliverables:[], requirements:[], doc:cr.doc||null,
          proof:true, tests:!!pol.testsRequired, autoPr:cr.autoPr, prBase:null, planApproval:'auto', refs:(p.anexos||[]).map(a=>a&&a.path).filter(Boolean), branchType:cr.branchType, issue:p.issue||null }; if(p.issueUrl) payload.issueUrl=p.issueUrl; if(p.entrega) payload.deliverables=[p.entrega];
        const min=+pol.minRequirements||0, rq=(p.requisitos||[]).slice(); payload.requirements=rq; if(p.titulo) payload.title=p.titulo.slice(0,80);
        if(rq.length<min){ say(`O time exige pelo menos ${nPl(min,'requisito','requisitos')} e eu só tirei ${rq.length} do que você disse. Me diga como conferir que ficou pronto e eu crio.`); continue; }
        let pay=payload; try{ const ids=(p.origem||[]).map(x=>x.id).filter(Boolean); if(ids.length && typeof trfApply==='function') pay=await trfApply(payload, ids.map(id=>'[tarefa #'+id+': referência]').join(' '))||payload; }catch(_){ }
        const nid=await invoke('new_task', await trkBeforeNewTask(pay, { ask:true })); if(typeof budgetApply==='function') await budgetApply(nid); try{ lastSig=''; }catch(_){ } await refresh(); CMD.sel=nid;
        say('Criei a tarefa “'+payload.title+'”'+(rq.length?' com '+nPl(rq.length,'requisito','requisitos'):'')+' e a IA já começou. Acompanhe aqui.'); if(typeof cmdAcompanhar==='function') try{ cmdAcompanhar(nid, 'Tarefa criada: '+payload.title, 0); }catch(_){ } continue; }
      if(typeof CMD_MAIS!=='undefined' && CMD_MAIS.has(p.acao)){ await cmdMaisDo(p, say); continue; }
      if(typeof CMD_TIME!=='undefined' && CMD_TIME.has(p.acao)){ await cmdTimeDo(p, say); continue; }
      if(typeof CMD_ISSUES!=='undefined' && CMD_ISSUES.has(p.acao)){ await cmdIssuesDo(p, say); continue; }
      if(p.acao==='comecar_issue'){ await cmdIssuesEnsure(); const c=String(p.alvo||p.tarefas[0]||'').toUpperCase().replace(/\s+/g,'-'); if(cmdIssue(c)) await cmdStartIssue(c); else say('Não achei a issue '+c+' no painel.'); continue; }
      if(p.acao==='epico' || p.acao==='epico_acao'){ const E=cmdEpics(), e=E.find(x=>cmdNorm(x.name)===cmdNorm(p.alvo))||E.find(x=>cmdNorm(x.name).includes(cmdNorm(p.alvo))&&p.alvo.length>=3);
        if(!e){ say('Não achei o épico “'+p.alvo+'”.'); continue; }
        const act=p.acao==='epico_acao'?({ comecar:'start', liberar:'liberar', verificar:'verificar', entregar:'entregar' })[cmdNorm(p.texto)]:''; await cmdDo(act?{ k:'epico', id:e.id, act, sem:true }:{ k:'epico', id:e.id }); continue; }
      if(p.acao==='parar' && (!p.alvos.length) && p.tarefas.some(x=>/todas|tudo/i.test(x))){ await cmdDo({ k:'parar', sem:true }); continue; }
      if((!p.alvos || !p.alvos.length) && typeof CMD_ABRIR!=='undefined' && CMD_ABRIR.has(p.acao)){ say('Diga de qual tarefa — pelo código ou por parte do título.'); continue; }
      if((!p.alvos || !p.alvos.length) && typeof CMD_CICLO!=='undefined' && CMD_CICLO.has(p.acao)){ say('Diga de qual tarefa — pelo código ou por parte do título.'); continue; }
      if(!p.alvos || !p.alvos.length){ if(MAP[p.acao] && !['tarefa','porque','feito','provas','link','abrir','continuar','encerrar','instruir','arquivos'].includes(p.acao)) await cmdDo({ k:MAP[p.acao] }); else if(p.acao==='provas') await cmdDo({ k:'provas' }); continue; }
      // a mesma pergunta pra várias tarefas: UMA conversa (um cartão, um porta-voz por vez) e uma leitura só no fim
      if(p.acao==='perguntar_agente' && p.alvos.length>1 && p.alvos.every(x=>(x.repo||home)===home)){ await cmdGrupo({ modo:'varios', alvos:p.alvos, texto:p.texto }); continue; }
      const LOTE={ encerrar:'Encerradas sem entregar', continuar:'Mandadas continuar', instruir:'Instrução enviada', parar:'Paradas', ambiente_desligar:'Ambientes desligados', aprovar:'Aprovadas e integrando', pedir_alteracao:'Alteração pedida', responder:'Respondidas' };
      const res=LOTE[p.acao]?{ r:'bot', k:'resultado', titulo:LOTE[p.acao], itens:[] }:null; if(res){ ms.push(res); cmdPaint(true); }
      if(p.anexos && p.anexos.length && typeof CMD_ANEXO_ACAO_TAREFA!=='undefined' && CMD_ANEXO_ACAO_TAREFA.includes(p.acao) && !p.anexosPostos){ p.anexosPostos=true;
        p.texto=String(p.texto||'')+(p.alvos.length===1?await cmdAnexosPraTarefa(p.alvos[0].id, p.anexos):attPromptBlock(p.anexos.map(a=>Object.assign({}, a, { rel:a.path })))); } // várias tarefas: o caminho completo do arquivo
      for(const x of p.alvos){
        const tit=x.title.length>52?x.title.slice(0,51)+'…':x.title;
        if(p.acao==='pr_de_branch' && typeof cmdPrDeBranch==='function'){ if(await cmdProjeto(x.repo)) await cmdPrDeBranch(p, x, say); else say(`Não consegui abrir o projeto da ${x.code||x.ref}.`); continue; } // vale pra tarefa encerrada
        if(!await cmdProjeto(x.repo) || !cmdTask(x.id)){ if(res){ res.itens.push({ code:x.code||x.ref, title:tit, ok:false, nota:'não consegui abrir o projeto dela' }); cmdPaint(true); } else say(`Não consegui abrir o projeto da ${x.code||x.ref} pra agir nela.`); continue; }
        if(res && ['aprovar','pedir_alteracao','responder'].includes(p.acao)){ let ok=false, nota='';
          try{ if(p.acao==='aprovar'){ ok=!!(await aprovarTarefa(x.id)); if(!ok) nota='não está pronta pra aprovar (veja o aviso do app)'; }
            else if(p.acao==='pedir_alteracao'){ if(!p.texto) nota='faltou dizer o que mudar'; else { const tk=cmdTask(x.id), g=(tk && typeof rqChangeGate==='function')?rqChangeGate(tk):{ ok:true }; if(!g.ok) nota=cmdUma(g.why||'esta tarefa não aceita pedido de alteração agora').slice(0,140); else { ok=!!(await pedirAlteracao(x.id, String(p.texto).replace(/\s+/g,' ').trim())); if(!ok) nota='o pedido não foi enviado'; } } }
            else { const r=await cmdEntregar(x.id, p.texto, p.alvo); ok=r.ok; nota=r.nota||(r.restam?'ainda '+nPl(r.restam,'pergunta aberta','perguntas abertas'):''); }
          }catch(e){ nota=String((e&&e.message)||e).slice(0,120); }
          res.itens.push({ code:x.code||x.ref, title:tit, ok, nota }); cmdPaint(true); continue; }
        if(typeof CMD_ABRIR!=='undefined' && CMD_ABRIR.has(p.acao)){ await cmdAbrirDo(p, x, say); continue; }
        if(typeof CMD_CICLO!=='undefined' && CMD_CICLO.has(p.acao)){ await cmdCiclo(p, x, say); continue; }
        if(res){ const it={ quiet:true, id:x.id, k:p.acao==='ambiente_desligar'?'ambiente':p.acao, on:false, sem:true, motivo:'', text:p.texto };
          const estava=p.acao==='parar'?cmdIsRun(cmdTask(x.id)):true; await cmdDo(it);
          const ok=p.acao==='encerrar'?!!it.ok:p.acao==='parar'?estava:!/^(N[aã]o|Essa|A instru)/.test(String(it.out||''));
          if(ok && it.out==='enviada') it.out='';
          res.itens.push({ code:x.code||x.ref, title:tit, ok, nota:ok?'':(p.acao==='parar'&&!estava?'não estava rodando':String(it.out||'').replace(/\.$/,'')) }); cmdPaint(true); continue; }
        if(p.acao==='perguntar_agente') await cmdRepassar(x.id, 'portavoz', p.texto);
        else if(p.acao==='parar') await cmdDo({ k:'parar', id:x.id, sem:true });
        else if(p.acao==='ambiente_subir') await cmdDo({ k:'ambiente', id:x.id, on:true });
        else if(p.acao==='ambiente_desligar') await cmdDo({ k:'ambiente', id:x.id, on:false });
        else if(p.acao==='encerrar') await cmdDo({ k:'encerrar', id:x.id, motivo:'' });
        else if(p.acao==='instruir') await cmdDo({ k:'instruir', id:x.id, text:p.texto });
        else if(MAP[p.acao]) await cmdDo({ k:MAP[p.acao], id:x.id });
      }
    }catch(e){ console.error('comando plano', e); say('Um passo falhou: '+String((e&&e.message)||e).slice(0,160)); }
  }
  if(cmdRepo()!==home) await cmdProjeto(home);
  cmdPaint(true);
}
/** ENTENDER: a IA lê o estado inteiro e devolve o plano; ler roda direto, o que mexe em algo espera o "Sim, fazer". */
async function cmdPlanejar(text, o){
  const ms=cmdMsgs(); CMD.busy=true; CMD.stopping=false; cmdPaint(true);
  let P=null, raw='';
  try{
    { const ft=CMD.sel?cmdTask(CMD.sel):null; if(ft) await cmdProvasFrescas(ft.id, 8000); } // os fatos da tarefa em foco, de verdade
    const refs=cmdRefs(); let foco=''; { const ft=CMD.sel?cmdTask(CMD.sel):null; if(ft){ if(!cmdHistReady(ft.id)) await cmdHistFetch(ft.id); try{ foco=cmdTaskContext(ft); }catch(_){ } } }
    const t0=Date.now(); CMD.planMs=0;
    try{ await Promise.race([cmdIssuesEnsure(), new Promise(r=>setTimeout(r, 2500))]); }catch(_){ }
    const _pedido=(o&&o.interno)||text, _min=+(((typeof ntPolicy!=='undefined'&&ntPolicy)||{}).minRequirements)||0;
    raw=await invoke('comando_plan',{ system:CMD_PLAN_SYS+'\n\n'+cmdPlanRegras({ minReq:_min }), prompt:cmdPlanDados({ achados:cmdAchados(_pedido), proj:pathBase(cmdRepo()), refs, epics:cmdEpics().map(e=>{ const c=cmdEpicStat(e.id); return { name:e.name, done:c.done, total:c.total }; }), foco, conversa:cmdConversa(!!(o&&o.interno)), pedido:((o&&o.interno)||text)+((o&&o.bloco)||''), issues:cmdIssuesPrompt(), minReq:_min }, 40000) });
    CMD.planMs=Date.now()-t0; P=cmdPlanParse(raw);
    if(P && o && o.semPerguntar) P.passos=P.passos.filter(p=>p.acao!=='perguntar_agente');
    if(P){ P.pedido=text; P.refs=refs.map(r=>({ ref:r.ref, code:r.code, title:r.title })); P.passos.forEach(p=>{ p.alvos=[]; p.faltam=[]; if(p.acao==='criar_demanda') p.origem=(p.tarefas||[]).map(q=>cmdRefTask(q, refs)).filter(Boolean); if(CMD_SEM_TAREFA.has(p.acao)) return;
      p.tarefas.forEach(q=>{ if(/^(todas|tudo)$/i.test(q)) return; const r=cmdRefTask(q, refs); if(r && !p.alvos.some(a=>a.id===r.id)) p.alvos.push(r); else if(!r) p.faltam.push(q); }); }); }
  }catch(e){ const msg=String((e&&e.message)||e||''); const h=humanErr(msg); ms.push({ r:'sys', text:'Não consegui entender agora: '+(h&&h.msg?h.msg:msg.slice(0,240)) }); if(h&&h.action) showErr(e); CMD.busy=false; return cmdPaint(true); }
  CMD.busy=false;
  if(!P){ ms.push({ r:'bot', k:'md', text:String(raw||'').trim()||'Não entendi. Pode dizer de outro jeito?' }); return cmdPaint(true); }
  if(P.fala) ms.push({ r:'bot', k:'md', text:cmdSemRefs(P.fala, P.refs) });
  if(P.duvida) ms.push({ r:'bot', k:'md', text:cmdSemRefs(P.duvida, P.refs) });
  const uteis=P.passos.filter(p=>!(!CMD_SEM_TAREFA.has(p.acao) && !p.alvos.length && p.acao!=='provas' && !(p.acao==='parar' && p.tarefas.some(x=>/todas|tudo/i.test(x)))));
  const semAlvo=P.passos.filter(p=>p.faltam&&p.faltam.length);
  if(semAlvo.length && !P.duvida) ms.push({ r:'bot', k:'txt', text:'Não achei estas tarefas: '+semAlvo.flatMap(p=>p.faltam).join(', ')+'. Me diga o código ou parte do título.' });
  P.passos=uteis;
  if(!P.passos.length){ if(!P.fala && !P.duvida && !semAlvo.length) ms.push({ r:'bot', k:'txt', text:'Não entendi o que fazer. Pode dizer de outro jeito?' }); return cmdPaint(true); }
  cmdLog({ via:(o&&o.interno)?'leitura':'ia', pedido:text||'(interno)', ms:CMD.planMs, plano:cmdPlanoCurto(P), fala:!!P.fala, duvida:!!P.duvida, confirma:P.passos.some(p=>CMD_MUTA.has(p.acao)) });
  { const rp=(o&&o.interno)?null:cmdRepasse(P, text, cmdEmConversa(), cmdEmConversa().flatMap(id=>{ const t=cmdTask(id), g=t&&cmdAsk(t); return ((g&&g.rows)||[]).flatMap(r=>r.options||[]); })); if(rp) return cmdRepassar(rp.alvos[0].id, 'executor', rp.texto); } // a pessoa respondeu ao agente: entrega, sem "confirma?"
  if(P.passos.some(p=>CMD_MUTA.has(p.acao))){ ms.push({ r:'bot', k:'plano', plan:P }); return cmdPaint(true); } // mexe em algo: mostra o plano e espera o sim
  await cmdRunPlan(P);
}
/** Pergunta que exige LER O CÓDIGO: a IA do chat do projeto (lê os arquivos de verdade), com a tarefa em foco junto. */
async function cmdCodigo(text){
  const ms=cmdMsgs();
  if(typeof pcBusy!=='undefined' && pcBusy){ ms.push({ r:'sys', text:'o Chat do projeto está respondendo outra pergunta — espere terminar' }); return cmdPaint(true); }
  CMD.busy=true; CMD.stopping=false; cmdPaint(true);
  const repo=cmdRepo(), sidKey='cmdsid:'+repo;
  let foco=''; { const ft=CMD.sel?cmdTask(CMD.sel):null; if(ft){ if(!cmdHistReady(ft.id)) await cmdHistFetch(ft.id); try{ foco=cmdTaskContext(ft); }catch(_){ } } }
  try{
    const r=await aiCallResumeSafe((pr,sid)=>invoke('project_chat',{ prompt:pr, sessionId:sid||'', model:aiClaudeModel() }), lsGet(sidKey)||'', (foco?'[TAREFA EM FOCO]\n'+foco+'\n[FIM]\n\n':'')+text+'\n\nResponda em português, curto e direto.', []);
    aiKeepSid(r, x=>lsSet(sidKey, x)); ms.push({ r:'bot', k:'md', text:(r&&r.text)||'(sem resposta)' });
  }catch(e){ const msg=String((e&&e.message)||e||'');
    if(CMD.stopping||/PROJECT_CHAT_STOPPED/.test(msg)) ms.push({ r:'sys', text:'parado' });
    else { const h=humanErr(msg); ms.push({ r:'sys', text:'Não consegui responder: '+(h&&h.msg?h.msg:msg.slice(0,240)) }); if(h&&h.action) showErr(e); } }
  CMD.busy=false; CMD.stopping=false; cmdPaint(true);
}
async function cmdSay(text, modo, atts){ const soIA=modo===true, chip=modo==='chip'; atts=(atts||[]).filter(Boolean);
  text=String(text||'').trim(); if(!text) return; if(typeof cmdAgDecide==='function' && cmdAgDecide(text)) return; if(CMD.busy){ if(typeof cmdVivoPara==='function' && cmdVivoPara(text)){ const st=$id('cmdStop'); if(st) st.click(); return; } toast('espere a resposta — ou pare','warn'); return; }
  cmdMsgs().push(atts.length?{ r:'you', text, atts }:{ r:'you', text }); cmdPaint(true);
  // anexos: a cópia vai pra pasta do agente e o bloco segue junto do pedido (só nesta mensagem)
  CMD.turnoBloco=''; if(atts.length && typeof cmdAnexosTurno==='function'){ CMD.busy=true; cmdPaint(true); try{ CMD.turnoBloco=await cmdAnexosTurno(atts); }finally{ CMD.busy=false; } }
  if(soIA) return cmdCodigo(text);
  // COMANDO DIRETO ("/encerrar @FND-1 @FND-2"): sem IA, na hora; só o que não tem volta fácil pede o "sim"
  if(/^\s*\//.test(text)){ const refs=cmdRefs(), P=cmdSlash(text, refs), ms=cmdMsgs();
    if(!P){ ms.push({ r:'bot', k:'txt', text:'Não conheço esse comando. Digite / pra ver a lista.' }); return cmdPaint(true); }
    P.pedido=text; P.refs=refs.map(r=>({ ref:r.ref, code:r.code, title:r.title })); P.passos.forEach(p=>{ p.alvos=[]; p.faltam=[]; if(p.acao==='criar_demanda') p.origem=(p.tarefas||[]).map(q=>cmdRefTask(q, refs)).filter(Boolean); if(CMD_SEM_TAREFA.has(p.acao)) return;
      p.tarefas.forEach(q=>{ if(/^(todas|tudo)$/i.test(q)) return; const r=cmdRefTask(q, refs); if(r && !p.alvos.some(a=>a.id===r.id)) p.alvos.push(r); else if(!r) p.faltam.push(q); });
      if(!p.alvos.length && !p.tarefas.length && CMD.sel){ const r=refs.find(x=>x.id===CMD.sel); if(r) p.alvos.push(r); } }); // sem citar tarefa: a que está aberta ao lado
    const p0=P.passos[0], falta=p0.faltam&&p0.faltam.length, semAlvo=!CMD_SEM_TAREFA.has(p0.acao) && !p0.alvos.length && p0.acao!=='provas' && !(p0.acao==='parar'&&p0.tarefas.includes('todas'));
    cmdLog({ via:'direto', pedido:text, ms:0, plano:cmdPlanoCurto(P), confirma:CMD_PERIGO.has(p0.acao) });
    if(falta){ ms.push({ r:'bot', k:'txt', text:'Não achei: '+p0.faltam.join(', ')+'. Use @ pra escolher a tarefa da lista.' }); if(semAlvo) return cmdPaint(true); }
    if(semAlvo){ ms.push({ r:'bot', k:'txt', text:'Em qual tarefa? Use @ pra escolher.' }); return cmdPaint(true); }
    if(CMD_PERIGO.has(p0.acao)){ ms.push({ r:'bot', k:'plano', plan:P }); return cmdPaint(true); }
    return cmdRunPlan(P); }
  // atalho sem IA: só comando curto, direto e de UMA coisa (os botões de sugestão, "encerra a LW-47"…)
  // texto DIGITADO nunca é adivinhado por palavra (12/11: "o que falta pra começar as provas?" virou "provas" e foi pra outra tarefa).
  // Só o botão de sugestão — uma frase fixa, de sentido conhecido — responde na hora.
  if(chip){ const it=cmdResolve(text); if(it.k && it.k!=='ia' && await cmdDo(it)) return; }
  // AO VIVO (15/12, 89-comando-vivo): pedido curto de ler/navegar sai numa chamada enxuta (ou na hora); o resto segue pro agente
  if(typeof cmdVivo==='function'){ let feito=false; try{ feito=await cmdVivo(text, atts.length>0); }catch(e){ console.warn('comando ao vivo', e); CMD.busy=false; } if(feito) return; }
  if(typeof cmdAgente==='function' && lsGet('cmdmotor')!=='plano'){ const ok=await cmdAgente(text); if(ok!==false) return; }
  return cmdPlanejar(text, atts.length?{ bloco:attPromptBlock(atts) }:undefined);
}
function cmdPaint(down){
  const pg=$id('comandoPage'); if(!pg) return; cmdMount();
  const log=$id('cmdLog'), side=$id('cmdSide'); if(!log||!side) return;
  let a='', b='';
  try{ a=cmdLogHtml(); b=cmdSideHtml(); }catch(e){ console.error('comando', e); b=emptyHtml({ icon:'alert', title:'Não consegui montar esta tela', help:String(e&&e.message||e) }); }
  if(CMD.logHtml!==a){ const fim=down || log.scrollHeight-log.scrollTop-log.clientHeight<60; CMD.logHtml=a; log.innerHTML=a; cmdSalvar(); if(fim) log.scrollTop=log.scrollHeight; cmdSpeakNew(log); }
  { const g=pg.querySelector('.cmdpg'); if(g) g.classList.toggle('solo', !b); side.hidden=!b; }
  if(CMD.sideHtml!==b){ const keep=['cmdInst','cmdConv','pdNova'].map(k=>{ const i=$id(k); return i?{ k, v:i.value, f:document.activeElement===i, a:i.selectionStart }:null; }).filter(Boolean), sc=side.scrollTop;
    CMD.sideHtml=b; side.innerHTML=b; side.scrollTop=sc;
    keep.forEach(x=>{ const n=$id(x.k); if(!n) return; n.value=x.v; if(x.f){ try{ n.focus({ preventScroll:true }); n.setSelectionRange(x.a, x.a); }catch(_){ } } });
    try{ if(typeof apRestore==='function') apRestore(side); }catch(_){ } }
  const st=$id('cmdStop'), sd=$id('cmdSend'); if(st) st.style.display=(CMD.busy||(CMD.asking&&CMD.pv))?'':'none'; if(sd) sd.disabled=CMD.busy; if(typeof cmdHudPaint==='function') cmdHudPaint();
  { const ag=$id('cmdAgoraN'); if(ag){ let h=''; try{ h=cmdAgoraHtml(flowCounts((typeof state!=='undefined'&&state.tasks)||[])); }catch(_){ } if(ag.__h!==h){ ag.__h=h; ag.innerHTML=h; } } }
  { const pb=$id('cmdPainelBtn'); if(pb){ const n=(typeof pdLista==='function'?pdLista().filter(p=>!p.feita).length:0), fechado=lsGet('cmdpainel')==='fechado', tx=(fechado?'Mostrar tarefas e pendências':'Esconder tarefas e pendências')+(n&&fechado?' ('+n+')':''); if(pb.textContent!==tx) pb.textContent=tx; pb.setAttribute('aria-pressed', String(!fechado)); } }
  // a pergunta aberta da tarefa selecionada: a MESMA folha do terminal, encaixada no painel
  if(typeof tlAskPaint==='function') log.querySelectorAll('[data-tlinline]').forEach(slot=>{ const t=cmdTask(slot.dataset.tlinline); if(t) try{ tlAskPaint(t); }catch(e){ console.warn('comando ask', e); } });
}
function cmdOpen(){ cmdMount(); CMD.unread=0; cmdBadge(); CMD.logHtml=''; CMD.sideHtml=''; cmdPaint(true); if(typeof ovShow==='function') ovShow('comandoOverlay'); if(CMD.sel) cmdHistLoad(CMD.sel); setTimeout(()=>{ const q=$id('cmdQ'); if(q) q.focus(); }, 60); }
function cmdAtiva(){ const t=(typeof tabById==='function')?tabById(activeTab):null; return !!(t && (t.kind==='comando' || (t.kind==='flow' && typeof cmdcOn==='function' && cmdcOn()))); } // 11/12: a Central na conversa É o Comando à vista (voz, avisos, repintura)

// ---------- registro: aba, lateral, atalho ⌘J, repintura a cada refresh ----------
if(typeof VIEW_META!=='undefined'){ VIEW_META.comando={ title:'Comando', icon:(typeof SEM_IC!=='undefined'&&SEM_IC.spark)||'' }; VIEW_OVERLAY.comando='comandoOverlay'; }
if(typeof viewOpen==='function' && !viewOpen.__cmd){ const vo=viewOpen; viewOpen=function(kind){ if(kind==='comando') return cmdOpen(); return vo.apply(this, arguments); }; viewOpen.__cmd=true; }
if(typeof SEM_NAV!=='undefined') SEM_NAV.comando='comandoBtn';
bindClick('comandoBtn', ()=>openTab('comando'));
if(typeof render==='function' && !render.__cmd){ const r0=render; render=function(){ const out=r0.apply(this, arguments); try{ cmdWatch(); cmdWatchOutros(); if(cmdAtiva()){ if(CMD.unread){ CMD.unread=0; cmdBadge(); } if(CMD.sel) cmdHistLoad(CMD.sel); cmdPaint(); if(typeof cmdVivoPill==='function') cmdVivoPill(); } else if(CMDV.on){ if(typeof cmdVivoFora==='function') cmdVivoFora(); else cmdVoiceToggle(); } }catch(e){ console.warn('comando render', e); } return out; }; render.__cmd=true; }
document.addEventListener('keydown', e=>{ if((e.metaKey||e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase()==='j'){ e.preventDefault(); openTab('comando'); } });
window.cmdOpen=cmdOpen;
