// Starfork — 89-comando-central: a CENTRAL abre na CONVERSA com o Comando (11/12, escolha do dono). A aba fixa
// "Central" mostra a conversa (com as tarefas ao lado — 89-comando-tarefas) e um seletor troca pra Lista, Quadro
// ou Mesa; na barra da Central, "Conversa" volta. Abrir o Comando leva pra essa mesma aba: uma tela só, não duas.
// A escolha é lembrada neste computador (central:ver). Também: saudação no topo e botões "@ Tarefa" / "/ Comandos".
// @cmdc-puro-inicio (puro — testado em app/tests/comando-central.test.mjs)
const CMDC_KEY='central:ver';
function cmdcLe(v){ return v==='tarefas'?'tarefas':'conversa'; }
function cmdcOla(h){ return h<5?'Boa madrugada':h<12?'Bom dia':h<18?'Boa tarde':'Boa noite'; }
const CMDC_VISOES=[['conversa','Conversa'],['list','Lista'],['board','Quadro'],['mesa','Mesa']];
function cmdcVerHtml(at){ return `<span class="cmdvis" role="group" aria-label="ver a Central como">`+CMDC_VISOES.map(v=>`<button type="button" class="cmdvis-b${v[0]===at?' on':''}" data-cmdvis="${v[0]}" aria-pressed="${v[0]===at}">${v[1]}</button>`).join('')+`</span>`; }
/** insere `tx` na posição do cursor; devolve { v, pos }. "@" e "/" pedem espaço antes quando colam numa palavra. */
function cmdcInsere(v, ini, fim, tx){ v=String(v||''); ini=Math.max(0, Math.min(v.length, ini|0)); fim=Math.max(ini, Math.min(v.length, fim|0));
  const antes=v.slice(0, ini), pre=antes && !/\s$/.test(antes)?' ':''; return { v:antes+pre+tx+v.slice(fim), pos:(antes+pre+tx).length }; }
// @cmdc-puro-fim
function cmdcOn(){ return cmdcLe(lsGet(CMDC_KEY))==='conversa'; }
function cmdcNaCentral(){ const t=(typeof tabById==='function' && tabById(activeTab))||null; return !!t && t.kind==='flow'; }
function cmdcBtnHtml(){ return `<button type="button" class="fvic cmdc-volta" data-kbview="conversa" title="Conversa — fale com o Comando, com as tarefas ao lado" aria-label="ver em conversa" aria-pressed="false">${(typeof SEM_IC!=='undefined'&&SEM_IC.spark)?`<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4">${SEM_IC.spark}</svg>`:'Conversa'}</button>`; }
function cmdcVai(v){
  if(v==='conversa'){ lsSet(CMDC_KEY,'conversa'); }
  else { lsSet(CMDC_KEY,'tarefas'); if(v==='list' && typeof flowView!=='undefined' && flowView!=='table'){ flowView='table'; lsSet('flowView','table'); } if(typeof kbCentralSet==='function') kbCentralSet(v==='mesa'?'mesa':v==='board'); }
  if(typeof showActiveView==='function') showActiveView();
}
function cmdcPinta(){
  const topo=document.querySelector('#comandoPage .cmdtopo'); if(!topo) return;
  const ola=$id('cmdOla'); if(ola){ const tx=cmdcOla(new Date().getHours())+'.'; if(ola.textContent!==tx) ola.textContent=tx; }
  let ver=$id('cmdVisBox'); if(!ver){ ver=document.createElement('div'); ver.id='cmdVisBox'; ver.className='cmdvisbox'; topo.insertBefore(ver, topo.firstChild); }
  const h=cmdcNaCentral()?cmdcVerHtml('conversa'):''; if(ver.dataset.h!==h){ const pb0=$id('cmdPainelBtn'); if(pb0 && pb0.parentElement===ver) topo.appendChild(pb0); ver.dataset.h=h; ver.innerHTML=h; ver.hidden=!h; }
  // o botão do painel mora na mesma linha do seletor, à direita (antes ficava solto abaixo dos números)
  const pb=$id('cmdPainelBtn'); if(pb && pb.parentElement!==ver && h){ ver.appendChild(pb); } else if(pb && !h && pb.parentElement===ver){ topo.appendChild(pb); }
}
if(typeof showActiveView==='function' && !showActiveView.__cmdc){
  const sav=showActiveView;
  showActiveView=function(){
    const r=sav.apply(this, arguments);
    const naConversa=cmdcNaCentral() && cmdcOn() && typeof cmdOpen==='function';
    document.body.classList.toggle('cmd-central', naConversa);
    if(naConversa){ cmdOpen(); const o=$id('comandoOverlay'); if(o){ if(typeof syncChromeH==='function') syncChromeH(); o.classList.add('astab'); o.style.display='block'; } }
    cmdcPinta(); return r;
  };
  showActiveView.__cmdc=true;
}
// abrir "Comando" (barra lateral, atalho, Vigia) = a aba Central na conversa — não uma segunda aba igual
if(typeof openTab==='function' && !openTab.__cmdc){
  const ot=openTab;
  openTab=function(kind){ if(kind==='comando' && typeof activateTab==='function'){ lsSet(CMDC_KEY,'conversa'); if(activeTab==='flow') showActiveView(); else activateTab('flow'); return; } return ot.apply(this, arguments); };
  openTab.__cmdc=true;
}
document.addEventListener('click', e=>{
  const v=e.target.closest&&e.target.closest('[data-cmdvis]'); if(v){ cmdcVai(v.dataset.cmdvis); return; }
  const b=e.target.closest&&e.target.closest('[data-cmdins]'); if(!b) return;
  const q=$id('cmdQ'); if(!q) return; const r=cmdcInsere(q.value, q.selectionStart, q.selectionEnd, b.dataset.cmdins);
  q.value=r.v; q.focus(); try{ q.setSelectionRange(r.pos, r.pos); }catch(_){ } q.dispatchEvent(new Event('input', { bubbles:true }));
});
// ao abrir o app a aba Central já está ativa e ninguém chama showActiveView: a conversa entra aqui
function cmdcAoAbrir(){ try{ if(cmdcNaCentral() && cmdcOn()) showActiveView(); }catch(_){ } }
if(document.readyState==='complete') setTimeout(cmdcAoAbrir, 0); else window.addEventListener('load', ()=>setTimeout(cmdcAoAbrir, 0));
