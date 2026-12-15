// ---------- COMANDO · AO VIVO (15/12) ----------
// Dono: "dê uma olhada no Skydive do ChatGPT — como poderíamos fazer algo similar?" → "pode fazer no Starfork".
// O Skydive enxerga a tela e clica; aqui o Comando aciona as AÇÕES do próprio app (não erra o alvo). O que dá a
// sensação de "ao vivo" são quatro coisas, todas neste arquivo:
//  1) VIA RÁPIDA — medido no diário (comando.jsonl): o agente com ferramentas leva 37 s na mediana. Pedido curto e
//     simples (abrir, ir pra uma tela, ver o que espera) vai numa chamada enxuta (~6 s medidos) que devolve UMA ação
//     da lista permitida; na dúvida, entrega ao agente. Navegação com código ou nome exato sai NA HORA, sem IA.
//     Nada aqui adivinha por palavra o que muda coisa (12/11): a via rápida só lê e navega.
//  2) MOSTRAR NA TELA — antes de abrir/navegar, um foco marca onde o Comando está mexendo e diz o que faz.
//  3) VOZ NO APP TODO — a voz não desliga mais ao sair do Comando: uma pílula flutuante mostra quem está com a palavra.
//  4) INTERROMPER — "para"/"cancela" falado enquanto ele trabalha; Esc duas vezes encerra.

// @vivo-puro-inicio
/** O que a via rápida PODE devolver: só leitura e navegação (parar pede o "sim" dentro do cmdDo). */
const CMD_VIVO_K=['abrir','aba','tela','status','espera','erro','epicos','epico','fila','prontas','radar','tarefa','porque','feito','provas','link','arquivos','parar'];
const CMD_VIVO_COM_TAREFA=new Set(['abrir','aba','tarefa','porque','feito','link','arquivos']);
const CMD_VIVO_TELAS={ central:'flow', flow:'flow', meu:'meu', 'meu trabalho':'meu', semana:'semana', entregas:'entregas', issues:'issues', aprovar:'aprovar', projetos:'projetos', nova:'nova', 'nova demanda':'nova' };
const CMD_VIVO_ABAS=['conversa','codigo','revisao','previa','entrega'];
const CMD_VIVO_SYS='Você é a via rápida do Starfork (app que coordena tarefas tocadas por agentes de IA). Decida se o PEDIDO é UMA destas ações simples e responda com UMA linha JSON, nada mais.\n'
  +'AÇÕES (k) e o que vai em "alvo":\n'
  +'- abrir: abrir uma tarefa na tela · alvo = ref da tarefa\n'
  +'- aba: abrir uma parte da tarefa · alvo = ref · "aba" = conversa | codigo | revisao | previa | entrega\n'
  +'- tela: ir pra uma tela do app · alvo = central | meu | semana | entregas | issues | aprovar | projetos | nova\n'
  +'- status: como estão as tarefas · espera: o que espera a pessoa · erro: o que parou com erro · fila: fila de issues · epicos: os épicos · prontas: o que dá pra aprovar · radar: quem mexe no mesmo arquivo (todas sem alvo)\n'
  +'- tarefa: como está UMA tarefa · porque: por que ela parou · feito: o que foi feito nela · provas: as provas dela · link: o PR/link dela · arquivos: o que ela mudou · alvo = ref\n'
  +'- epico: ver um épico · alvo = nome do épico\n'
  +'- parar: parar o agente · alvo = ref, ou "todas"\n'
  +'REGRAS: use só refs que estão em TAREFAS. Pedido que cria, muda, escreve, instrui um agente, aprova, encerra, tem mais de um passo, é pergunta aberta ou deixa QUALQUER dúvida sobre qual tarefa: {"k":"agente"}.\n'
  +'FORMATO: {"k":"<ação>","alvo":"<alvo>"} ou {"k":"aba","alvo":"<ref>","aba":"<aba>"} ou {"k":"agente"}';
const cmdVivoN=s=>String(s||'').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g,'').replace(/\s+/g,' ').trim();
/** Vale tentar a via rápida? Curto, de uma linha, sem anexo e sem ser comando de barra. Resposta a uma pergunta do
 *  Comando ("sim", "a segunda", "pode ser") é conversa: vai direto pro agente, que sabe o que perguntou. Puro. */
function cmdVivoCabe(text, temAnexo, respondendo){ const s=String(text||'').trim(); if(!s || temAnexo || respondendo || /^\//.test(s) || /\n/.test(s) || s.length>140) return false; const n=s.split(/\s+/).length; return n>=3 && n<=14; }
/** A última fala do Comando terminou em pergunta? ms = mensagens ANTES do pedido de agora. Puro. */
function cmdVivoRespondendo(ms){ for(let i=(ms||[]).length-1;i>=0;i--){ const m=ms[i]; if(!m || m.r==='sys') continue; if(m.r==='you') return false; return /\?\s*$/.test(String(m.text||'').replace(/[*_`]/g,'').trim()); } return false; }
/** Sai NA HORA, sem IA: só navegação, em frase direta e curta, com o CÓDIGO da tarefa dito (título parecido não vale) ou o nome exato da tela. Puro. */
function cmdVivoInstante(text, it, direto){ if(!it || !direto) return null; const s=cmdVivoN(text); if(s.split(' ').length>5) return null;
  if(it.k==='tela' && it.tela) return { k:'tela', tela:it.tela };
  if(it.k==='abrir' && it.id && /\b[a-z]{2,10}-\d+\b/.test(s)) return { k:'abrir', id:it.id };
  return null; }
/** O pedido enxuto da via rápida. refs = [{ref, title, st}] · epics = [{name}]. Puro. */
function cmdVivoPrompt(o){ o=o||{}; const L=(o.refs||[]).slice(0,60).map(r=>'- '+r.ref+' · '+String(r.title||'').replace(/\s+/g,' ').slice(0,70)+(r.st?' · '+r.st:''));
  return 'TAREFAS (ref · título · estado):\n'+(L.length?L.join('\n'):'(nenhuma aberta)')
    +((o.epics||[]).length?'\n\nÉPICOS: '+o.epics.slice(0,20).map(e=>String(e.name||'').slice(0,50)).join(' | '):'')
    +(o.foco?'\n\nTAREFA ABERTA AO LADO: '+o.foco:'')
    +((o.conversa||[]).length?'\n\nÚLTIMAS FALAS:\n'+o.conversa.slice(-4).map(x=>String(x).slice(0,200)).join('\n'):'')
    +'\n\nPEDIDO: '+String(o.pedido||'').trim(); }
/** A resposta da via rápida → ação pro cmdDo, ou null (= vai pro agente). Tudo que não bate EXATO com o que existe vira null. Puro. */
function cmdVivoParse(raw, refs, epics){ const m=/\{[\s\S]*?\}/.exec(String(raw||'')); if(!m) return null; let o; try{ o=JSON.parse(m[0]); }catch(_){ return null; }
  const k=cmdVivoN(o&&o.k); if(!CMD_VIVO_K.includes(k)) return null;
  const alvo=String((o&&o.alvo)||'').replace(/^@/,'').trim(), an=cmdVivoN(alvo);
  const tarefa=()=>{ if(!an) return null; const L=(refs||[]).filter(r=>cmdVivoN(r.ref)===an || (r.code && cmdVivoN(r.code)===an)); return L.length===1?L[0]:null; };
  if(k==='tela'){ const t=CMD_VIVO_TELAS[an]; return t?{ k, tela:t }:null; }
  if(k==='epico'){ const L=(epics||[]).filter(e=>cmdVivoN(e.name)===an); const P=L.length?L:(an.length>=4?(epics||[]).filter(e=>cmdVivoN(e.name).includes(an)):[]); return P.length===1?{ k, id:P[0].id }:null; }
  if(k==='parar'){ if(/^(todas|todos|tudo)$/.test(an)) return { k }; const t=tarefa(); return t?{ k, id:t.id }:null; }
  if(k==='provas'){ if(!an) return { k }; const t=tarefa(); return t?{ k, id:t.id }:null; }
  if(CMD_VIVO_COM_TAREFA.has(k)){ const t=tarefa(); if(!t) return null;
    if(k==='aba'){ const a=cmdVivoN(o.aba); return CMD_VIVO_ABAS.includes(a)?{ k, id:t.id, aba:a }:{ k:'abrir', id:t.id }; }
    return { k, id:t.id }; }
  return alvo?null:{ k }; } // status, espera, erro, fila, epicos, prontas, radar: sem alvo; com alvo a IA quis dizer outra coisa
/** "para", "pare", "cancela", "chega": a fala que interrompe enquanto ele trabalha. Puro. */
function cmdVivoPara(text){ const s=cmdVivoN(text).replace(/[^a-z ]+/g,' ').replace(/\s+/g,' ').trim(); return /^(para|pare|parar|pode parar|chega|cancela|cancelar|cancele|stop|deixa|deixa pra la|esquece)( tudo| agora| isso| ai)?$/.test(s); }
/** Esc duas vezes seguidas (em até 600 ms). Puro. */
function cmdVivoEsc(antes, agora){ return !!antes && agora-antes>0 && agora-antes<=600; }
/** A frase curta que acompanha o foco na tela. Puro. */
function cmdVivoRotulo(it, nome){ const n=nome?' '+nome:''; return it.k==='abrir'?'Abrindo'+n:it.k==='aba'?'Abrindo '+({ conversa:'a conversa', codigo:'o código', revisao:'a revisão', previa:'a prévia', entrega:'a entrega' })[it.aba]+(nome?' da '+nome:''):it.k==='tela'?'Indo pra'+n:''; }
// @vivo-puro-fim

const CMDVV={ escAt:0, foco:null };
const CMD_VIVO_TELA_TX={ flow:'Central', meu:'Meu trabalho', semana:'Semana', entregas:'Entregas', issues:'Issues', aprovar:'Aprovar', projetos:'Projetos', nova:'Nova demanda' };
const CMD_VIVO_NAV={ aprovar:'aprovarBtn', nova:'newTaskBtn' }; // a Central é uma aba fixa, sem botão na lateral: o foco aparece solto

/** FOCO NA TELA: marca o elemento onde o Comando vai mexer e diz o que está fazendo. Resolve true (seguir) ou false (a pessoa apertou Esc). */
function cmdMostra(el, rotulo, dura){
  cmdMostraFim();
  const parado=window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches;
  let r=null; try{ if(el && el.isConnected && el.getClientRects().length){ el.scrollIntoView({ block:'nearest', inline:'nearest' }); r=el.getBoundingClientRect(); } }catch(_){ r=null; }
  return new Promise(res=>{
    const box=document.createElement('div'); box.className='cmdvivo-foco'+(r?'':' solto')+(parado?' parado':''); box.setAttribute('role','status');
    if(r){ box.style.left=Math.max(4, r.left-4)+'px'; box.style.top=Math.max(4, r.top-4)+'px'; box.style.width=Math.min(window.innerWidth-8, r.width+8)+'px'; box.style.height=Math.min(window.innerHeight-8, r.height+8)+'px'; }
    const tx=document.createElement('span'); tx.className='cmdvivo-rot'; tx.textContent=rotulo||''; if(r && r.top<44) tx.classList.add('baixo'); box.appendChild(tx);
    document.body.appendChild(box);
    let fim=false; const acaba=(ok)=>{ if(fim) return; fim=true; clearTimeout(t); document.removeEventListener('keydown', onKey, true); document.removeEventListener('mousedown', onMouse, true); if(CMDVV.foco===F) CMDVV.foco=null; box.classList.add('sai'); setTimeout(()=>box.remove(), parado?0:160); res(ok); };
    const onKey=(e)=>{ if(e.key==='Escape'){ e.stopPropagation(); acaba(false); } }, onMouse=()=>acaba(true); // clicou: a pessoa assumiu, o foco sai da frente
    const F={ acaba }; CMDVV.foco=F;
    document.addEventListener('keydown', onKey, true); document.addEventListener('mousedown', onMouse, true);
    const t=setTimeout(()=>acaba(true), dura||(r?(parado?350:650):(parado?250:450)));
  });
}
function cmdMostraFim(){ const f=CMDVV.foco; if(f) f.acaba(true); }
function cmdVivoVisivel(sel){ try{ return [...document.querySelectorAll(sel)].find(n=>n.getClientRects().length && n.offsetParent!==null)||null; }catch(_){ return null; } }
function cmdVivoElTarefa(id){ const q=String(id).replace(/["\\]/g,'\\$&'); return cmdVivoVisivel(`[data-cmdopen="${q}"],[data-dcopen="${q}"],[data-tsel="${q}"],[data-meusel="${q}"],[data-id="${q}"]`); }
function cmdVivoElTela(k){ const id=CMD_VIVO_NAV[k]||((typeof SEM_NAV!=='undefined'&&SEM_NAV[k])||''); const n=id?$id(id):null; return (n && n.getClientRects().length)?n:null; }

/** Executa a ação da via rápida, mostrando na tela onde mexe. true = tratou; false = o agente resolve. */
async function cmdVivoFaz(it){
  const ms=cmdMsgs(), t=it.id?cmdTaskAny(it.id):null, nome=t?(cmdCode(t)||('“'+cmdUma(mdTitle(t.title||'')).slice(0,40)+'”')):'';
  if(it.k==='abrir' || it.k==='aba'){ if(!t) return false;
    if(!await cmdMostra(cmdVivoElTarefa(it.id), cmdVivoRotulo(it, nome))){ ms.push({ r:'sys', text:'cancelado — nada foi aberto' }); cmdPaint(true); return true; }
    ms.push({ r:'bot', k:'txt', text:cmdVivoRotulo(it, nome)+'.' }); cmdPaint(true); if(typeof cmdVivoFora==='function') cmdVivoFora();
    openTaskById(it.id);
    if(it.k==='aba') cmdVivoAba(it.id, it.aba, 0);
    return true; }
  if(it.k==='tela'){ const tx=CMD_VIVO_TELA_TX[it.tela]||it.tela;
    if(!await cmdMostra(cmdVivoElTela(it.tela), cmdVivoRotulo(it, tx))){ ms.push({ r:'sys', text:'cancelado — fiquei onde estava' }); cmdPaint(true); return true; }
    ms.push({ r:'bot', k:'txt', text:'Abri '+tx+'.' }); cmdPaint(true); if(typeof cmdVivoFora==='function') cmdVivoFora();
    cmdTela(it.tela); return true; }
  // respostas em cartão moram na conversa: se a pessoa está em outra tela, a conversa vem pra frente
  if(!cmdAtiva() && typeof openTab==='function') openTab('comando');
  return await cmdDo(it);
}
/** A parte da tarefa (Conversa · Código · Revisão · Prévia · Entrega): troca quando a aba da tarefa já subiu. */
function cmdVivoAba(id, aba, n){ setTimeout(()=>{ try{
  if(typeof fwTask==='undefined' || fwTask!==id){ if(n<12) cmdVivoAba(id, aba, n+1); return; }
  const t=cmdTask(id), L=(typeof fwModesList==='function' && t)?fwModesList(t):[];
  const hit=L.find(([k])=>cmdVivoN(k)===aba) || L.find(([,l])=>cmdVivoN(String(l).replace(/<[^>]+>/g,'')).startsWith(aba.slice(0,5)));
  if(hit && fwMode!==hit[0]){ fwMode=hit[0]; if(typeof fwRememberTab==='function') fwRememberTab(); renderWorkspace(); }
}catch(e){ console.warn('comando ao vivo: aba', e); } }, 120); }

/** A VIA RÁPIDA. true = respondeu/agiu; false = segue pro agente (o caminho de sempre). */
async function cmdVivo(text, temAnexo){
  if(lsGet('cmdvivo')==='off') return false;
  let it0=null, direto=false; try{ it0=cmdResolve(text); direto=cmdDireto(text); }catch(_){ }
  const inst=cmdVivoInstante(text, it0, direto);
  if(inst){ cmdLog({ via:'instante', pedido:text, ms:0, k:inst.k }); return cmdVivoFaz(inst); }
  const ms=cmdMsgs();
  if(!cmdVivoCabe(text, temAnexo, cmdVivoRespondendo(ms.slice(0,-1)))) return false; // o último item é o pedido de agora
  const m={ r:'bot', k:'agente', ag:true, state:'wait', text:'', agora:'entendendo…', acts:[], t0:Date.now() };
  const refs=cmdRefs().map(r=>{ const t=cmdTaskAny(r.id); let st=''; try{ st=t?stLabel(taskSt(t)):''; }catch(_){ } return { id:r.id, ref:r.ref, code:r.code, title:r.title, st }; });
  const epics=cmdEpics(); let foco=''; { const ft=CMD.sel?refs.find(r=>r.id===CMD.sel):null; if(ft) foco=ft.ref; }
  CMD.busy=true; CMD.stopping=false; CMDVV.msg=m; ms.push(m); cmdPaint(true);
  const t0=Date.now(); let raw='';
  try{ raw=await Promise.race([invokeQuiet('comando_rapido',{ system:CMD_VIVO_SYS, prompt:cmdVivoPrompt({ refs, epics, foco, conversa:cmdConversa(false), pedido:text }) }), new Promise(r=>setTimeout(()=>r(''), 9000))]); }catch(_){ raw=''; }
  { const i=ms.indexOf(m); if(i>=0) ms.splice(i,1); } CMDVV.msg=null; CMD.busy=false;
  if(CMD.stopping){ CMD.stopping=false; ms.push({ r:'sys', text:'parado' }); cmdPaint(true); return true; }
  const it=cmdVivoParse(raw, refs, epics);
  cmdLog({ via:'rapida', pedido:text, ms:Date.now()-t0, k:it?it.k:'agente' });
  if(!it){ cmdPaint(true); return false; }
  let ok=false; try{ ok=await cmdVivoFaz(it); }catch(e){ console.warn('comando ao vivo', e); ok=false; }
  return ok;
}

// ---------- voz no app todo: a pílula ----------
function cmdVivoPill(){
  let p=$id('cmdVivoPill'); const fora=CMDV.on && !cmdAtiva();
  if(!fora){ if(p) p.hidden=true; return; }
  if(!p){ p=document.createElement('div'); p.id='cmdVivoPill'; p.className='cmdvivo-pill'; p.setAttribute('role','status'); p.setAttribute('aria-live','polite');
    p.innerHTML='<span class="cmdvivo-dot" aria-hidden="true"></span><span class="cmdvivo-e" id="cmdVivoE"></span><span class="cmdvivo-l" id="cmdVivoL"></span><button type="button" class="btn sm ghost" id="cmdVivoIr" title="voltar pra conversa do Comando">abrir a conversa</button><button type="button" class="btn sm ghost" id="cmdVivoOff" title="desligar a conversa por voz (ou Esc duas vezes)">desligar a voz</button>';
    document.body.appendChild(p);
    p.querySelector('#cmdVivoIr').onclick=()=>{ if(typeof openTab==='function') openTab('comando'); };
    p.querySelector('#cmdVivoOff').onclick=()=>{ if(CMDV.on) cmdVoiceToggle(); cmdVivoPill(); }; }
  const e=cmdHudAgora(); p.hidden=false; p.dataset.estado=e;
  const E=p.querySelector('#cmdVivoE'), L=p.querySelector('#cmdVivoL'), tx=CMD_HUD_TX[e]||'', ag=(typeof CMDAG!=='undefined' && CMDAG.msg && CMDAG.msg.agora)||(CMDVV.msg&&CMDVV.msg.agora)||'';
  const ln=cmdHudLinha(e, { fala:CMDV.falaTx, agora:ag, ouvindo:CMDH.ouvindo })||CMDV.aviso||'';
  if(E.textContent!==tx) E.textContent=tx; if(L.textContent!==ln) L.textContent=ln;
}
/** Fora da conversa ninguém repinta o chat: o que chegou de novo é falado daqui, e o que pede o "sim" traz a conversa pra frente. */
function cmdVivoFora(){
  if(!CMDV.on || cmdAtiva()) return cmdVivoPill();
  if(typeof CMDAG!=='undefined' && CMDAG.espera && !CMDAG.espera.done && typeof openTab==='function'){ openTab('comando'); return; }
  const ms=cmdMsgs();
  if(!CMD.busy && ms.length>CMD.spoken){ const m=ms[ms.length-1]; CMD.spoken=ms.length;
    if(m && m.r==='bot' && m.text) cmdSpeak(String(m.text).replace(/[*_`#>]/g,'').replace(/\[([^\]]+)\]\([^)]+\)/g,'$1')); else if(!CMDV.speaking) cmdVoiceListen(true); }
  cmdVivoPill();
}
// o núcleo da voz repinta a cada mudança de estado (ouvindo, falando, trabalhando): a pílula acompanha
if(typeof cmdHudPaint==='function' && !cmdHudPaint.__vivo){ const h0=cmdHudPaint; cmdHudPaint=function(){ const out=h0.apply(this, arguments); try{ cmdVivoPill(); }catch(_){ } return out; }; cmdHudPaint.__vivo=true; }
// Esc duas vezes: para o que estiver respondendo e encerra a conversa por voz
document.addEventListener('keydown', e=>{ if(e.key!=='Escape' || e.repeat) return; if(!CMDV.on && !CMD.busy){ CMDVV.escAt=0; return; }
  const agora=Date.now(); if(!cmdVivoEsc(CMDVV.escAt, agora)){ CMDVV.escAt=agora; return; } CMDVV.escAt=0;
  const busy=CMD.busy; if(busy){ const st=$id('cmdStop'); if(st) st.click(); }
  if(CMDV.on){ cmdVoiceToggle(); cmdVivoPill(); if(typeof toast==='function') toast('Conversa por voz encerrada.','info'); }
  else if(busy && typeof toast==='function') toast('Parei a resposta.','info'); });
window.cmdVivo=cmdVivo;
