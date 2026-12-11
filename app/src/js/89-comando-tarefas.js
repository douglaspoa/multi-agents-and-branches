// Starfork — 89-comando-tarefas: as TAREFAS ao lado da conversa do Comando (11/12, escolha do dono: "o chat do
// comando e do lado algumas tasks, resumos"). Três grupos, na ordem do que pede atenção: Sua vez → Trabalhando →
// Entregue hoje. Quem está rodando mostra a última ação do agente numa linha de terminal. Clicar abre a tarefa.
// As pendências pessoais continuam logo abaixo (89-comando-pendencias).
// @cmdtk-puro-inicio (puro — testado em app/tests/comando-tarefas.test.mjs)
const CMDTK_MAX=6;
/** itens: [{ id, title, code, grupo:'voce'|'rodando'|'parada'|'hoje', nota, live }] → os três grupos, cada um com até CMDTK_MAX. */
function cmdTkGrupos(itens){
  const g=k=>(itens||[]).filter(x=>x.grupo===k);
  return [ { k:'voce', nome:'Sua vez', l:g('voce') }, { k:'rodando', nome:'Trabalhando agora', l:g('rodando') }, { k:'parada', nome:'Abertas, sem atividade', l:g('parada') }, { k:'hoje', nome:'Entregue hoje', l:g('hoje') } ].filter(x=>x.l.length);
}
function cmdTkE(s){ return String(s==null?'':s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }
function cmdTkCardHtml(x, sel){
  const E=cmdTkE;
  return `<button type="button" class="cmdtk g-${E(x.grupo)}${sel===x.id?' sel':''}" data-cmdopen="${E(x.id)}" title="abrir a tarefa"><span class="cmdtk-l"><i class="cmdtk-d"></i><b>${E(x.title)}</b>${x.code?`<span class="cmdtk-c">${E(x.code)}</span>`:''}</span>`+
    (x.grupo==='rodando'?`<span class="cmdtk-live">${E(x.live||'trabalhando…')}</span>`:x.nota?`<span class="cmdtk-n">${E(x.nota)}</span>`:'')+`</button>`;
}
function cmdTkHtml(itens, sel){
  const gs=cmdTkGrupos(itens);
  if(!gs.length) return `<div class="cmdtks"><div class="pdh"><span class="cmdeye">Agora</span><h2>Tarefas</h2></div><p class="cmdhint">Nenhuma tarefa aberta neste projeto. Peça uma na conversa ao lado.</p></div>`;
  return `<div class="cmdtks"><div class="pdh"><span class="cmdeye">Agora</span><h2>Tarefas</h2></div>`+gs.map(g=>`<section class="cmdtk-g"><h3 class="cmdeye">${cmdTkE(g.nome)} · ${g.l.length}</h3>${g.l.slice(0,CMDTK_MAX).map(x=>cmdTkCardHtml(x, sel)).join('')}${g.l.length>CMDTK_MAX?`<p class="cmdhint">e mais ${g.l.length-CMDTK_MAX}</p>`:''}</section>`).join('')+`</div>`;
}
const CMDTK_VIVA_MS=10*60*1000;
/** "Trabalhando AGORA" = teve notícia do agente nos últimos 10 min. Sem hora conhecida, vale o estado (não esconde quem acabou de começar). */
function cmdTkMs(v){ const n=typeof v==='number'?v:Date.parse(v||''); return n>0?(n<1e12?n*1000:n):0; }
function cmdTkViva(agora, ultimo){ const u=cmdTkMs(ultimo); return !u || agora-u<=CMDTK_VIVA_MS; }
function cmdTkHa(agora, ultimo){ const m=Math.floor((agora-cmdTkMs(ultimo))/60000); return m<60?m+' min':m<1440?Math.floor(m/60)+' h':Math.floor(m/1440)+' d'; }
const CMDTK_NOTA={ ask:'perguntou algo', bad:'parou com erro', rev:'pronta pra revisar' };
// @cmdtk-puro-fim
function cmdTkItens(){
  const out=[], visto=new Set(), nome=t=>{ const d=document.createElement('div'); d.innerHTML=(typeof mdTitle==='function'?mdTitle(t.title||''):String(t.title||'')); return d.textContent||''; };
  const poe=(t, grupo, nota)=>{ if(!t || visto.has(t.id)) return; visto.add(t.id); let live=''; if(grupo==='rodando'){ try{ const ev=typeof lastEventOf==='function'?lastEventOf(t.id):null; live=ev&&ev.text?String(ev.text).replace(/\s+/g,' ').slice(0,120):''; }catch(_){ } }
    out.push({ id:t.id, title:nome(t), code:cmdCode(t), grupo, nota:nota||'', live }); };
  // SÓ o projeto aberto (os números do topo também): as tarefas dos outros projetos vêm de um retrato guardado e
  // apareciam "trabalhando" sem ninguém rodando (11/12, visto no app instalado)
  const minhas=((typeof state!=='undefined'&&state.tasks)||[]), daqui=new Set(minhas.map(t=>t.id)), agora=Date.now();
  let needs=[]; try{ needs=cmdNeedsNow(); }catch(_){ }
  needs.filter(n=>daqui.has(n.id)).forEach(n=>poe(cmdTask(n.id), 'voce', CMDTK_NOTA[n.tipo]||'espera você'));
  let L=[]; try{ L=flowLiveTasks(minhas); }catch(_){ L=minhas; }
  L.filter(t=>typeof cmdIsRun==='function' && cmdIsRun(t)).forEach(t=>{ let u=0; try{ const ev=typeof lastEventOf==='function'?lastEventOf(t.id):null; u=ev?(ev.ts||ev.at||ev.time||ev.createdAt||0):0; }catch(_){ } u=u||t.updatedAt||t.updated_at||0;
    if(cmdTkViva(agora, u)) poe(t, 'rodando'); else poe(t, 'parada', 'sem novidade do agente há '+cmdTkHa(agora, u)); });
  const ini=new Date(); ini.setHours(0,0,0,0);
  ((typeof state!=='undefined'&&state.tasks)||[]).filter(t=>typeof taskIsDone==='function' && taskIsDone(t) && t.status!=='cancelled' && (typeof taskDoneTs==='function'?taskDoneTs(t):0)>=ini.getTime()).forEach(t=>poe(t, 'hoje'));
  return out;
}
function cmdTarefasHtml(){ return cmdTkHtml(cmdTkItens(), (typeof CMD!=='undefined'&&CMD.sel)||''); }
