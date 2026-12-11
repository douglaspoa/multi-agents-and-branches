// ---------- COMANDO · ANEXOS (02/12) ----------
// O chat do Comando aceita print, PDF e arquivo — clipe, colar (⌘V) ou arrastar, o MESMO caminho dos outros chats
// (30-anexos). O que muda aqui: quem lê é o AGENTE do Comando, que só enxerga a pasta dele. Então cada anexo é copiado pra
// lá (comando_anexos) e a mensagem leva o caminho dessa cópia: texto vai inteiro na mensagem, imagem e PDF ele ABRE e vê.
// Quando o agente cria uma tarefa, os anexos vão junto como referência; pra instrução/resposta a um agente, ele pede (com_anexos).
// @anexos-puro-inicio
const CMD_ANEXOS_VALE_MS=15*60000; // os anexos seguem valendo na conversa por 15 min (a pessoa manda o print, o agente pergunta, ela responde)
function cmdAnexoTam(n){ n=+n||0; return n<1024?n+' B':n<1048576?Math.round(n/1024)+' KB':(n/1048576).toFixed(1)+' MB'; }
/** "1 anexo: print.png" · "3 anexos: a.png, b.pdf e mais 1". Puro. */
function cmdAnexosRotulo(atts){ const L=(atts||[]).filter(Boolean); if(!L.length) return ''; const n=L.map(a=>a.name||'arquivo');
  return (L.length===1?'1 anexo: ':L.length+' anexos: ')+n.slice(0,2).join(', ')+(n.length>2?' e mais '+(n.length-2):''); }
/** O bloco que vai pro AGENTE DO COMANDO junto do pedido. a.ag = caminho da cópia na pasta dele ('' = a cópia falhou). Puro. */
function cmdAnexosBloco(atts){ const L=(atts||[]).filter(Boolean); if(!L.length) return '';
  return '\n\n[ANEXOS DA PESSOA NESTA MENSAGEM]\n'+L.map((a,i)=>{ const h=`${i+1}. ${a.name} (${a.kind||'file'}, ${cmdAnexoTam(a.size)})`;
    if(a.kind==='text' && a.text!=null) return h+(/\.(xlsx?|xlsm|xlsb|ods)$/i.test(a.name||'')?' — PLANILHA lida pelo app (uma aba por bloco, colunas separadas por tabulação)':'')+(a.truncated?' — TRUNCADO nos primeiros 60 mil caracteres':'')+' — conteúdo:\n<<<\n'+a.text+'\n>>>';
    if(!a.ag) return h+' — não consegui deixar este arquivo ao seu alcance: diga isso à pessoa em vez de supor o conteúdo.';
    if(a.kind==='image') return h+' — imagem em '+a.ag+' : ABRA com a ferramenta Read pra VER antes de responder.';
    if(a.kind==='pdf') return h+' — PDF em '+a.ag+' : ABRA com a ferramenta Read pra ler.';
    return h+' — arquivo em '+a.ag+' (pode não ser texto; tente Read e, se não der pra ler, diga isso).'; }).join('\n')+'\n[/ANEXOS]'; }
/** O que fica guardado de um anexo na conversa salva (sem a miniatura nem o texto inteiro). Puro. */
function cmdAnexoLeve(a){ return a?{ name:a.name, kind:a.kind, size:a.size, rel:a.rel, path:a.path, ag:a.ag }:a; }
/** A conversa pronta pra salvar: anexos das mensagens e dos cartões ficam leves. Puro (não mexe no original). */
function cmdAnexosLeves(ms){ return (ms||[]).map(m=>{ if(!m) return m; let o=m;
    if(Array.isArray(m.atts)) o=Object.assign({}, o, { atts:m.atts.map(cmdAnexoLeve) });
    if(m.plan && Array.isArray(m.plan.passos) && m.plan.passos.some(p=>p && Array.isArray(p.anexos))) o=Object.assign({}, o, { plan:Object.assign({}, m.plan, { passos:m.plan.passos.map(p=>p && Array.isArray(p.anexos)?Object.assign({}, p, { anexos:p.anexos.map(cmdAnexoLeve) }):p) }) });
    return o; }); }
/** Os anexos que ainda valem na conversa. Puro. */
function cmdAnexosValem(guarda, agora){ return (guarda && Array.isArray(guarda.itens) && agora-(guarda.at||0)<CMD_ANEXOS_VALE_MS)?guarda.itens:[]; }
// @anexos-puro-fim
const CMD_ANEXO_ACAO_TAREFA=['instruir','responder','pedir_alteracao']; // ações em que o anexo segue pro agente da tarefa
function cmdAnexosPaint(){ if(!CMD.pend) CMD.pend=[]; attRenderPend('cmdPend', CMD.pend, cmdAnexosPaint); }
function cmdAnexosWire(){ if(!CMD.pend) CMD.pend=[]; attWireComposer({ input:'cmdQ', attach:'cmdAtt', pend:()=>CMD.pend, taskId:()=>null, rerender:cmdAnexosPaint }); cmdAnexosPaint(); }
/** A pessoa mandou a mensagem com anexos: copia pra pasta do agente e devolve o bloco que vai junto do pedido. */
async function cmdAnexosTurno(atts){ atts=(atts||[]).filter(Boolean); if(!atts.length) return '';
  let rels=[]; try{ rels=await invoke('comando_anexos',{ paths:atts.map(a=>String(a.path||'')) })||[]; }catch(e){ try{ invoke('web_log',{ line:'[anexos] cópia pro agente falhou: '+String((e&&e.message)||e).slice(0,160) }); }catch(_){ } }
  atts.forEach((a,i)=>{ a.ag=rels[i]||''; }); CMD.anexos={ itens:atts, at:Date.now() };
  return cmdAnexosBloco(atts); }
function cmdAnexosVigentes(){ return cmdAnexosValem(CMD.anexos, Date.now()); }
/** Leva os anexos pra DENTRO da tarefa (a cópia fica em .cardume/refs da worktree) e devolve o bloco pro agente dela. */
async function cmdAnexosPraTarefa(taskId, atts){ const L=[];
  for(const a of (atts||[])){ if(!a || !a.path) continue; try{ const b=await invoke('import_attachment',{ path:a.path, taskId }); if(b) L.push(b); }catch(_){ } }
  return L.length?attPromptBlock(L):''; }
