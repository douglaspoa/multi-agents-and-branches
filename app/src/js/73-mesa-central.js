// Starfork — 73-mesa-central: a MZ da Central (11/12, ideia do dono).
// No lugar das colunas, uma mesa livre: OBJETIVOS, as TAREFAS de verdade e ESPECIALISTAS (design, segurança, testes…)
// que a pessoa arrasta e liga. Um objetivo vira uma linha de montagem — "o objetivo é X; aí entra o design, depois a
// segurança" — e dá pra acompanhar quem está rodando sem sair dali. Receitas montam a linha inteira de uma vez.
// ESTÁGIO: protótipo navegável. Objetivos, passos, ligações e posições ficam NESTE computador (localStorage, por
// projeto); um passo ainda não roda sozinho — "Criar tarefa" abre a Nova demanda com o título pronto, e quando a
// tarefa nasce ela toma o lugar do passo na mesa. As tarefas e o estado delas são os reais (os mesmos do quadro).
// @mz-puro-inicio (puro: sem DOM — testado em app/tests/mesa-central.test.mjs)
const MZ_PECAS=[
  { id:'design', nome:'Design', dica:'desenha telas, estados e fluxo antes do código', ic:'<path d="M3 13l1-3.4L10.6 3a1.4 1.4 0 012 2L6 11.6 3 13z"/>' },
  { id:'construir', nome:'Construção', dica:'escreve o código da entrega', ic:'<path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"/>' },
  { id:'seguranca', nome:'Segurança', dica:'procura brecha, segredo exposto e uso indevido', ic:'<path d="M8 2l5 2v4c0 3-2.2 5-5 6-2.8-1-5-3-5-6V4l5-2z"/>' },
  { id:'testes', nome:'Testes', dica:'escreve e roda os testes que provam a entrega', ic:'<path d="M3.5 8.5l3 3 6-7"/>' },
  { id:'revisao', nome:'Revisão', dica:'lê o que mudou e aponta o que corrigir', ic:'<circle cx="7" cy="7" r="4.2"/><path d="M10.2 10.2L14 14"/>' },
  { id:'docs', nome:'Documentação', dica:'explica o que foi feito e como usar', ic:'<path d="M4 2.5h6l2.5 2.5v8.5H4z"/><path d="M6 7h4.5M6 10h4.5"/>' },
];
const MZ_RECEITAS=[
  { id:'completa', nome:'Entrega completa', passos:['design','construir','seguranca','testes','revisao'] },
  { id:'rapida', nome:'Correção rápida', passos:['construir','testes'] },
  { id:'blindagem', nome:'Blindagem', passos:['seguranca','testes','revisao'] },
];
const MZ_TAM={ goal:[216,88], task:[212,80], step:[184,56] };
const MZ_VAO=[52,20]; // espaço entre colunas e entre linhas
function mzPeca(id){ return MZ_PECAS.find(p=>p.id===id)||null; }
function mzVazia(){ return { goals:[], steps:[], edges:[], pos:{}, n:0 }; }
/** O que está guardado → a mesa (tolerante: lixo vira mesa vazia; campos fora do combinado caem). */
function mzLer(txt){
  let v=null; try{ v=JSON.parse(txt||''); }catch(_){ }
  const m=mzVazia(); if(!v || typeof v!=='object') return m;
  const s=(x,n)=>String(x==null?'':x).slice(0,n);
  m.goals=(Array.isArray(v.goals)?v.goals:[]).filter(g=>g&&/^g:\d+$/.test(g.id)&&String(g.title||'').trim()).slice(0,60).map(g=>({ id:g.id, title:s(g.title,120).trim() }));
  m.steps=(Array.isArray(v.steps)?v.steps:[]).filter(x=>x&&/^s:\d+$/.test(x.id)&&mzPeca(x.peca)).slice(0,300).map(x=>({ id:x.id, peca:x.peca, espera:s(x.espera,200) }));
  m.edges=(Array.isArray(v.edges)?v.edges:[]).filter(e=>e&&typeof e.a==='string'&&typeof e.b==='string'&&e.a!==e.b).slice(0,800).map(e=>({ a:e.a, b:e.b }));
  if(v.pos && typeof v.pos==='object') Object.keys(v.pos).slice(0,800).forEach(k=>{ const p=v.pos[k]; if(p && isFinite(p.x) && isFinite(p.y)) m.pos[k]={ x:Math.max(0,Math.round(p.x)), y:Math.max(0,Math.round(p.y)) }; });
  m.n=Math.max(0, parseInt(v.n,10)||0, ...m.goals.concat(m.steps).map(x=>parseInt(x.id.slice(2),10)||0));
  return m;
}
/** Passo cuja tarefa já nasceu (mesmo título pedido) → a tarefa toma o lugar dele: as ligações passam pra ela. Muda `m`. */
function mzCasa(m, tasks){
  let mudou=false; const norm=x=>String(x||'').trim().toLowerCase();
  m.steps.slice().forEach(st=>{ if(!st.espera) return; const t=(tasks||[]).find(x=>norm(x.plain||x.title)===norm(st.espera)); if(!t) return;
    const tid='t:'+t.id; m.edges=m.edges.map(e=>({ a:e.a===st.id?tid:e.a, b:e.b===st.id?tid:e.b })).filter(e=>e.a!==e.b);
    if(m.pos[st.id] && !m.pos[tid]) m.pos[tid]=m.pos[st.id]; delete m.pos[st.id];
    m.steps=m.steps.filter(x=>x.id!==st.id); mudou=true; });
  if(mudou){ const visto=new Set(); m.edges=m.edges.filter(e=>{ const k=e.a+'|'+e.b; if(visto.has(k)) return false; visto.add(k); return true; }); }
  return mudou;
}
/** A mesa pronta pra desenhar. tasks: [{ id, title, code, col, live, epicId, epicName }] (os cartões do quadro). */
function mzModel(m, tasks){
  const nodes=[], ids=new Set(), edges=[], tem=new Set();
  const add=n=>{ if(!ids.has(n.id)){ ids.add(n.id); nodes.push(n); } };
  const liga=(a,b,fixo)=>{ const k=a+'|'+b; if(a===b || tem.has(k) || tem.has(b+'|'+a) || !ids.has(a) || !ids.has(b)) return; tem.add(k); edges.push({ a, b, fixo:!!fixo }); };
  m.goals.forEach(g=>add({ id:g.id, kind:'goal', title:g.title }));
  (tasks||[]).forEach(t=>{ if(t.epicId) add({ id:'g:e:'+t.epicId, kind:'goal', title:t.epicName||'Épico', epic:true }); });
  (tasks||[]).forEach(t=>add({ id:'t:'+t.id, kind:'task', title:t.title||'(sem título)', code:t.code||'', col:t.col||'', live:t.live||'', tid:t.id }));
  m.steps.forEach(s=>{ const p=mzPeca(s.peca); add({ id:s.id, kind:'step', title:p.nome, peca:s.peca, espera:s.espera||'' }); });
  (tasks||[]).forEach(t=>{ if(t.epicId) liga('g:e:'+t.epicId, 't:'+t.id, true); }); // o épico da tarefa é ligação de verdade: não se corta aqui
  m.edges.forEach(e=>liga(e.a, e.b, false));
  return { nodes, edges };
}
/** Pode ligar a → b? Devolve { a, b } já no sentido certo (o objetivo é sempre a origem) ou { why }. */
function mzPodeLigar(model, a, b){
  const na=model.nodes.find(n=>n.id===a), nb=model.nodes.find(n=>n.id===b);
  if(!na || !nb || a===b) return { why:'solte em cima de outra peça' };
  if(na.kind==='goal' && nb.kind==='goal') return { why:'um objetivo não entra dentro de outro' };
  if(nb.kind==='goal'){ const x=a; a=b; b=x; }
  if(model.edges.some(e=>(e.a===a&&e.b===b)||(e.a===b&&e.b===a))) return { why:'essas duas já estão ligadas' };
  // sem volta: se de b já se chega em a, ligar a → b fecharia um círculo
  const viz=id=>model.edges.filter(e=>e.a===id).map(e=>e.b), visto=new Set([b]), fila=[b];
  while(fila.length){ const x=fila.shift(); if(x===a) return { why:'isso fecharia um círculo — a linha tem começo e fim' }; viz(x).forEach(y=>{ if(!visto.has(y)){ visto.add(y); fila.push(y); } }); }
  return { a, b };
}
/** Posição de cada peça: a guardada, senão a calculada — cada objetivo abre uma linha pra direita; as soltas ficam embaixo. */
function mzLayout(model, pos){
  const out={}, posto=new Set(), filhos=id=>model.edges.filter(e=>e.a===id).map(e=>e.b);
  const tam=id=>{ const n=model.nodes.find(x=>x.id===id); return MZ_TAM[(n&&n.kind)||'task']; };
  let y=24; const X0=28;
  const desce=(id, x, y0)=>{ // devolve a altura usada
    if(posto.has(id)) return 0; posto.add(id);
    const [w,h]=tam(id); let usado=0;
    filhos(id).filter(c=>!posto.has(c)).forEach(c=>{ usado+=desce(c, x+w+MZ_VAO[0], y0+usado); });
    out[id]={ x, y:y0+Math.max(0,(usado-MZ_VAO[1]-h)/2) };
    return Math.max(usado, h+MZ_VAO[1]);
  };
  model.nodes.filter(n=>n.kind==='goal').forEach(g=>{ y+=desce(g.id, X0, y)+14; });
  // quem tem linha própria sem objetivo (passo → passo) também abre uma linha
  model.nodes.filter(n=>!posto.has(n.id) && !model.edges.some(e=>e.b===n.id) && filhos(n.id).length).forEach(n=>{ y+=desce(n.id, X0, y)+14; });
  const soltas=model.nodes.filter(n=>!posto.has(n.id)); const soltasY=soltas.length?y+30:0;
  if(soltas.length){ y+=58; const porLinha=4, passo=MZ_TAM.task[0]+28;
    soltas.forEach((n,i)=>{ out[n.id]={ x:X0+(i%porLinha)*passo, y:y+Math.floor(i/porLinha)*(MZ_TAM.task[1]+MZ_VAO[1]) }; }); }
  Object.keys(pos||{}).forEach(k=>{ if(out[k]) out[k]={ x:pos[k].x, y:pos[k].y }; });
  let w=900, h=520; model.nodes.forEach(n=>{ const p=out[n.id], t=MZ_TAM[n.kind]; w=Math.max(w, p.x+t[0]+120); h=Math.max(h, p.y+t[1]+120); });
  // o rótulo "Soltas" só vale enquanto ninguém arrastou as soltas (senão ele ficaria apontando pro vazio)
  return { pos:out, w, h, soltasY:soltas.some(n=>!(pos||{})[n.id])?soltasY:0, soltas:soltas.length };
}
/** O fio entre duas peças (da porta de saída de a até a de entrada de b). */
function mzCaminho(ax, ay, bx, by){ const dx=Math.max(36, Math.abs(bx-ax)/2); return `M${Math.round(ax)} ${Math.round(ay)} C${Math.round(ax+dx)} ${Math.round(ay)} ${Math.round(bx-dx)} ${Math.round(by)} ${Math.round(bx)} ${Math.round(by)}`; }
/** Tudo que pende de um objetivo (pela linha) → o resumo dele. */
function mzResumo(model, goalId){
  const visto=new Set([goalId]), fila=[goalId], r={ total:0, prontas:0, rodando:0, voce:0, passos:0 };
  while(fila.length){ const x=fila.shift(); model.edges.filter(e=>e.a===x).forEach(e=>{ if(visto.has(e.b)) return; visto.add(e.b); fila.push(e.b);
    const n=model.nodes.find(k=>k.id===e.b); if(!n) return;
    if(n.kind==='step'){ r.passos++; r.total++; }
    else if(n.kind==='task'){ r.total++; if(n.col==='concluidas'||n.col==='prontas') r.prontas++; if(n.col==='andamento') r.rodando++; if(n.col==='aguardando') r.voce++; } }); }
  return r;
}
function mzResumoTx(r){
  if(!r.total) return 'vazio — arraste um especialista ou uma tarefa pra cá';
  const p=[r.prontas+' de '+r.total+(r.total===1?' pronta':' prontas')];
  if(r.rodando) p.push(r.rodando+' rodando'); if(r.voce) p.push(r.voce+(r.voce===1?' espera você':' esperam você')); if(r.passos) p.push(r.passos+(r.passos===1?' passo por criar':' passos por criar'));
  return p.join(' · ');
}
// ---- mexer na mesa (cada uma muda `m` e diz o que fez) ----
function mzNovoObjetivo(m, titulo){ const t=String(titulo||'').trim().slice(0,120); if(!t) return ''; const id='g:'+(++m.n); m.goals.push({ id, title:t }); return id; }
/** Um especialista solto em cima de `alvo` (ou solto na mesa, sem alvo) → um passo, ligado depois do alvo. */
function mzNovoPasso(m, peca, alvo, alvoTitulo){
  const p=mzPeca(peca); if(!p) return '';
  const id='s:'+(++m.n); m.steps.push({ id, peca, espera:alvoTitulo?(p.nome+' — '+String(alvoTitulo).slice(0,150)):'' });
  if(alvo) m.edges.push({ a:alvo, b:id });
  return id;
}
/** Uma receita em cima de um objetivo: a linha inteira, um passo depois do outro. Devolve os ids criados. */
function mzAplicaReceita(m, receita, alvo, alvoTitulo){
  const r=MZ_RECEITAS.find(x=>x.id===receita); if(!r || !alvo) return [];
  let ant=alvo; return r.passos.map(pc=>{ const id=mzNovoPasso(m, pc, ant, alvoTitulo); ant=id; return id; });
}
/** Tira um objetivo ou passo da mesa (tarefa não sai: ela é de verdade) — as ligações dele vão junto. */
function mzTira(m, id){
  if(!/^(g|s):\d+$/.test(id)) return false;
  const n=m.goals.length+m.steps.length; m.goals=m.goals.filter(g=>g.id!==id); m.steps=m.steps.filter(s=>s.id!==id);
  if(m.goals.length+m.steps.length===n) return false;
  m.edges=m.edges.filter(e=>e.a!==id && e.b!==id); delete m.pos[id]; return true;
}
function mzCorta(m, a, b){ const n=m.edges.length; m.edges=m.edges.filter(e=>!((e.a===a&&e.b===b)||(e.a===b&&e.b===a))); return m.edges.length!==n; }
const MZ_ST={ fila:'na fila', andamento:'rodando', aguardando:'precisa de você', prontas:'pra revisar', concluidas:'entregue' };
function mzE(s){ return String(s==null?'':s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }
function mzIc(d){ return `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d}</svg>`; }
function mzNoHtml(n, p, model, sel){
  const E=mzE, st=`left:${p.x}px;top:${p.y}px`, porta=`<i class="mz-porta" data-porta="${E(n.id)}" title="arraste daqui até outra peça pra ligar" aria-hidden="true"></i>`;
  const tira=(n.kind!=='task' && !n.epic)?`<button type="button" class="mz-x" data-tira="${E(n.id)}" title="tirar da mesa" aria-label="tirar ${E(n.title)} da mesa">×</button>`:'';
  const cls=`mz-no ${n.kind}${sel===n.id?' sel':''}`;
  if(n.kind==='goal'){ const r=mzResumo(model, n.id), pct=r.total?Math.round(100*r.prontas/r.total):0;
    return `<div class="${cls}${r.rodando?' vivo':''}" data-mid="${E(n.id)}" tabindex="0" role="group" aria-label="objetivo ${E(n.title)}" style="${st}"><span class="mz-k">objetivo${n.epic?' · épico':''}</span><b class="mz-t">${E(n.title)}</b><span class="mz-s">${E(mzResumoTx(r))}</span><span class="mz-bar" aria-hidden="true"><i style="width:${pct}%"></i></span>${tira}${porta}</div>`; }
  if(n.kind==='step'){ const pc=mzPeca(n.peca);
    return `<div class="${cls}" data-mid="${E(n.id)}" tabindex="0" role="group" aria-label="passo ${E(n.title)}, ainda por criar" title="${E(pc.dica)}" style="${st}"><span class="mz-pi">${mzIc(pc.ic)}</span><span class="mz-pt"><b>${E(n.title)}</b><button type="button" class="mz-cria" data-cria="${E(n.id)}" title="abre a Nova demanda com o título pronto">criar tarefa</button></span>${tira}${porta}</div>`; }
  const vivo=n.col==='andamento';
  return `<div class="${cls} c-${E(n.col)}${vivo?' vivo':''}" data-mid="${E(n.id)}" tabindex="0" role="button" aria-label="tarefa ${E(n.title)} — ${E(MZ_ST[n.col]||'')}" style="${st}"><span class="mz-k"><i class="mz-d"></i>${E(MZ_ST[n.col]||'tarefa')}${n.code?` · <span class="mz-c">${E(n.code)}</span>`:''}</span><b class="mz-t">${n.title}</b>${vivo?`<span class="mz-live">${E(n.live||'trabalhando…')}</span>`:''}${porta}</div>`;
}
function mzFioCls(model, e){ const b=model.nodes.find(n=>n.id===e.b)||{}; return 'mz-fio'+(b.kind==='step'?' plano':b.col==='andamento'?' vivo':(b.col==='concluidas'||b.col==='prontas')?' feito':''); }
function mzHtml(model, lay, o){
  o=o||{}; const E=mzE, P=lay.pos;
  const porta=(id, saida)=>{ const n=model.nodes.find(x=>x.id===id), p=P[id], t=MZ_TAM[n.kind]; return [p.x+(saida?t[0]:0), p.y+t[1]/2]; };
  const fios=model.edges.map(e=>{ const a=porta(e.a,true), b=porta(e.b,false); return `<path class="${mzFioCls(model,e)}" data-e="${E(e.a)}|${E(e.b)}" d="${mzCaminho(a[0],a[1],b[0],b[1])}"/>`; }).join('');
  const cortes=model.edges.filter(e=>!e.fixo).map(e=>{ const a=porta(e.a,true), b=porta(e.b,false); return `<button type="button" class="mz-corta" data-corta="${E(e.a)}|${E(e.b)}" style="left:${Math.round((a[0]+b[0])/2)}px;top:${Math.round((a[1]+b[1])/2)}px" title="desligar" aria-label="desligar estas duas peças">×</button>`; }).join('');
  const tarefas=model.nodes.filter(n=>n.kind==='task'), rod=tarefas.filter(n=>n.col==='andamento').length, voce=tarefas.filter(n=>n.col==='aguardando').length, obj=model.nodes.filter(n=>n.kind==='goal').length;
  const res=[obj+(obj===1?' objetivo':' objetivos'), tarefas.length+(tarefas.length===1?' tarefa':' tarefas')].concat(rod?[rod+' rodando agora']:[]).concat(voce?[voce+(voce===1?' espera você':' esperam você')]:[]).join(' · ');
  const pecas=MZ_PECAS.map(p=>`<button type="button" class="mz-peca" data-peca="${p.id}" title="${E(p.dica)} — arraste pra um objetivo ou tarefa">${mzIc(p.ic)}<span>${E(p.nome)}</span></button>`).join('');
  const recs=MZ_RECEITAS.map(r=>`<button type="button" class="mz-rec" data-receita="${r.id}" title="arraste pra um objetivo: monta a linha inteira"><b>${E(r.nome)}</b><small>${r.passos.map(x=>E(mzPeca(x).nome)).join(' → ')}</small></button>`).join('');
  const vazio=!obj?`<div class="mz-dica"><b>Comece por um objetivo.</b><span>Escreva o que você quer alcançar ali ao lado. Depois arraste tarefas e especialistas pra ele — ou solte uma receita e a linha inteira se monta.</span></div>`:'';
  return `<div class="mz${o.entra?' entra':''}" id="mz">
  <aside class="mz-pecas" aria-label="peças da mesa">
    <form class="mz-novo" id="mzNovo"><input class="mz-in" id="mzGoalIn" placeholder="Novo objetivo…" aria-label="novo objetivo" maxlength="120" autocomplete="off"><button type="submit" class="mz-mais" title="pôr o objetivo na mesa" aria-label="pôr o objetivo na mesa">+</button></form>
    <p class="mz-l">Especialistas</p><div class="mz-lista">${pecas}</div>
    <p class="mz-l">Receitas</p><div class="mz-lista">${recs}</div>
    <p class="mz-nota">Arraste pra uma peça da mesa. Ou clique numa peça da mesa e depois aqui.</p>
  </aside>
  <div class="mz-corpo">
    <div class="mz-top"><span class="mz-res" role="status">${E(res)}</span><span class="sp"></span><span class="mz-proto" title="objetivos, passos, ligações e posições ficam salvos só neste computador; os passos ainda não rodam sozinhos">protótipo · salvo neste computador</span><button type="button" class="btn sm" data-mz-act="arrumar" title="volta cada peça pro lugar calculado">Arrumar</button></div>
    <div class="mz-area" id="mzArea" tabindex="-1"><div class="mz-plano" id="mzPlano" style="width:${lay.w}px;height:${lay.h}px">
      <svg class="mz-fios" width="${lay.w}" height="${lay.h}" aria-hidden="true">${fios}<path class="mz-fio puxando" id="mzPuxa" d="" hidden/></svg>
      ${lay.soltasY?`<span class="mz-soltas" style="top:${lay.soltasY}px">Soltas — arraste pra um objetivo</span>`:''}
      ${model.nodes.map(n=>mzNoHtml(n, P[n.id], model, o.sel)).join('')}${cortes}${vazio}
    </div></div>
  </div></div>`;
}
// @mz-puro-fim

// ---- estado + fiação ----
const MZ={ m:null, repo:null, vms:[], h:null, sel:'', model:null, lay:null };
function mzKey(){ return 'mesa:'+((typeof state!=='undefined'&&state&&state.repo)||'-'); }
function mzStore(){ const k=mzKey(); if(!MZ.m || MZ.repo!==k){ MZ.m=mzLer(lsGet(k)); MZ.repo=k; MZ.sel=''; } return MZ.m; }
function mzSalva(){ if(MZ.m) lsSet(mzKey(), JSON.stringify(MZ.m)); }
function mzTasksDe(vms){ return (vms||[]).map(v=>{ const t=v.ref||{}, ep=t.epic||{}; const eid=ep.epicId||t.epic_id||'';
  return { id:v.id, title:v.title||'', plain:t.title||'', code:t.issueCode||t.code||'', col:v.col, live:v.live||'', epicId:eid, epicName:eid?((typeof epNameOf==='function'&&epNameOf(eid))||ep.title||ep.name||'Épico'):'' }; }); }
/** A Central chama: devolve o html da mesa pros cartões que o quadro mostraria. */
function mzCentralHtml(vms){
  const m=mzStore(), tasks=mzTasksDe(vms); MZ.vms=vms||[];
  if(mzCasa(m, tasks)) mzSalva();
  MZ.model=mzModel(m, tasks); MZ.lay=mzLayout(MZ.model, m.pos);
  // a animação de entrada só quando a mesa ACABA de abrir (a Central repinta a cada notícia: sem isso, piscava)
  const agora=Date.now(), entra=!MZ.visto || agora-MZ.visto>4000 || !$id('mz'); MZ.visto=agora;
  return mzHtml(MZ.model, MZ.lay, { sel:MZ.sel, entra });
}
function mzRepinta(){ const el=$id('mz'); if(!el) return; const a=$id('mzArea'), sx=a?a.scrollLeft:0, sy=a?a.scrollTop:0, foco=document.activeElement&&document.activeElement.id==='mzGoalIn', txt=foco?document.activeElement.value:'';
  const tmp=document.createElement('div'); tmp.innerHTML=mzCentralHtml(MZ.vms); el.replaceWith(tmp.firstElementChild); mzWire(document, MZ.vms, MZ.h);
  const b=$id('mzArea'); if(b){ b.scrollLeft=sx; b.scrollTop=sy; } if(foco){ const i=$id('mzGoalIn'); if(i){ i.value=txt; i.focus(); } } }
function mzNoDom(id){ const p=$id('mzPlano'); return p?[...p.querySelectorAll('.mz-no')].find(n=>n.dataset.mid===id)||null:null; }
/** Redesenha os fios a partir de onde as peças ESTÃO na tela (durante o arrasto). */
function mzFios(){ const p=$id('mzPlano'); if(!p || !MZ.model) return;
  const pt=(id, saida)=>{ const n=mzNoDom(id); if(!n) return null; return [n.offsetLeft+(saida?n.offsetWidth:0), n.offsetTop+n.offsetHeight/2]; };
  p.querySelectorAll('.mz-fio[data-e]').forEach(f=>{ const [a,b]=f.dataset.e.split('|'), A=pt(a,true), B=pt(b,false); if(A&&B) f.setAttribute('d', mzCaminho(A[0],A[1],B[0],B[1])); });
  p.querySelectorAll('.mz-corta').forEach(c=>{ const [a,b]=c.dataset.corta.split('|'), A=pt(a,true), B=pt(b,false); if(A&&B){ c.style.left=Math.round((A[0]+B[0])/2)+'px'; c.style.top=Math.round((A[1]+B[1])/2)+'px'; } }); }
function mzPonto(e){ const p=$id('mzPlano'), r=p.getBoundingClientRect(); return [e.clientX-r.left, e.clientY-r.top]; }
function mzSob(e, menos){ const els=document.elementsFromPoint(e.clientX, e.clientY); for(const x of els){ const n=x.closest&&x.closest('.mz-no'); if(n && n.dataset.mid!==menos) return n; } return null; }
function mzAlvo(n){ document.querySelectorAll('.mz-no.alvo').forEach(x=>{ if(x!==n) x.classList.remove('alvo'); }); if(n) n.classList.add('alvo'); }
function mzTitulo(id){ const n=MZ.model&&MZ.model.nodes.find(x=>x.id===id); if(!n) return ''; const d=document.createElement('div'); d.innerHTML=n.title; return n.kind==='task'?(d.textContent||''):n.title; }
function mzPoe(tipo, qual, alvoId, ponto){ // peça/receita solta: em cima de `alvoId`, ou num ponto vazio da mesa
  const m=mzStore();
  if(tipo==='receita'){ if(!alvoId){ toast('Solte a receita em cima de um objetivo — ela monta a linha dele','info'); return; }
    const ids=mzAplicaReceita(m, qual, alvoId, mzTitulo(alvoId)); if(ids.length){ MZ.sel=ids[ids.length-1]; } }
  else { const id=mzNovoPasso(m, qual, alvoId||'', alvoId?mzTitulo(alvoId):''); if(!id) return; if(!alvoId && ponto) m.pos[id]={ x:Math.max(0,Math.round(ponto[0]-MZ_TAM.step[0]/2)), y:Math.max(0,Math.round(ponto[1]-MZ_TAM.step[1]/2)) }; MZ.sel=id; }
  mzSalva(); mzRepinta();
}
function mzLigaAgora(a, b){ const r=mzPodeLigar(MZ.model, a, b); if(r.why){ toast(r.why,'info'); return; } mzStore().edges.push({ a:r.a, b:r.b }); mzSalva(); mzRepinta(); }
function mzCriaTarefa(id){ const m=mzStore(), st=m.steps.find(s=>s.id===id); if(!st) return; const p=mzPeca(st.peca);
  // o objetivo no começo da linha dá o título; a tarefa que nascer com ele toma o lugar do passo
  let x=id, guarda=0, obj=''; while(guarda++<40){ const e=MZ.model.edges.find(k=>k.b===x); if(!e) break; x=e.a; const n=MZ.model.nodes.find(k=>k.id===x); if(n&&n.kind==='goal'){ obj=n.title; break; } }
  const titulo=p.nome+(obj?' — '+obj:''); st.espera=titulo; mzSalva();
  if(typeof openTab==='function') openTab('nova');
  setTimeout(()=>{ const i=$id('ntTitle'); if(i && !i.value.trim()){ i.value=titulo; i.dispatchEvent(new Event('input',{ bubbles:true })); } }, 120);
}
function mzWire(root, vms, h){
  const mesa=$id('mz'); if(!mesa) return; MZ.vms=vms||MZ.vms; MZ.h=h||MZ.h;
  const area=$id('mzArea'), plano=$id('mzPlano'), puxa=$id('mzPuxa');
  // a Central repinta sozinha quando chega notícia de um agente: o passeio pela mesa e o que estava sendo digitado ficam
  if(area){ if(MZ.sx||MZ.sy){ area.scrollLeft=MZ.sx||0; area.scrollTop=MZ.sy||0; } area.onscroll=()=>{ MZ.sx=area.scrollLeft; MZ.sy=area.scrollTop; }; }
  { const i=$id('mzGoalIn'); if(i){ if(MZ.rasc && !i.value) i.value=MZ.rasc; i.oninput=()=>{ MZ.rasc=i.value; }; i.onfocus=()=>{ MZ.foco=true; }; i.onblur=()=>{ MZ.foco=false; }; if(MZ.foco && document.activeElement!==i){ i.focus(); try{ i.setSelectionRange(i.value.length, i.value.length); }catch(_){ } } } }
  const f=$id('mzNovo'); if(f) f.onsubmit=e=>{ e.preventDefault(); const i=$id('mzGoalIn'), id=mzNovoObjetivo(mzStore(), i.value); if(!id){ i.focus(); return; } i.value=''; MZ.rasc=''; MZ.sel=id; mzSalva(); mzRepinta(); const n=mzNoDom(id); if(n) n.scrollIntoView({ block:'nearest', inline:'nearest' }); };
  mesa.querySelectorAll('[data-mz-act="arrumar"]').forEach(b=>b.onclick=()=>{ mzStore().pos={}; mzSalva(); mzRepinta(); });
  mesa.querySelectorAll('[data-tira]').forEach(b=>{ b.onpointerdown=e=>e.stopPropagation(); b.onclick=e=>{ e.stopPropagation(); if(mzTira(mzStore(), b.dataset.tira)){ if(MZ.sel===b.dataset.tira) MZ.sel=''; mzSalva(); mzRepinta(); } }; });
  mesa.querySelectorAll('[data-corta]').forEach(b=>b.onclick=()=>{ const [a,c]=b.dataset.corta.split('|'); if(mzCorta(mzStore(), a, c)){ mzSalva(); mzRepinta(); } });
  mesa.querySelectorAll('[data-cria]').forEach(b=>{ b.onpointerdown=e=>e.stopPropagation(); b.onclick=e=>{ e.stopPropagation(); mzCriaTarefa(b.dataset.cria); }; });
  const abre=id=>{ const vm=(MZ.vms||[]).find(v=>'t:'+v.id===id); if(vm && MZ.h && MZ.h.open) MZ.h.open(vm); };
  const seleciona=id=>{ MZ.sel=id; mesa.querySelectorAll('.mz-no').forEach(n=>n.classList.toggle('sel', n.dataset.mid===id)); };
  // peças da mesa: arrastar move; clique seleciona (tarefa: segundo clique, ou Enter, abre); a porta puxa um fio
  mesa.querySelectorAll('.mz-no').forEach(no=>{
    no.onkeydown=e=>{ if(e.target!==no) return; if(e.key==='Enter'){ e.preventDefault(); if(no.classList.contains('task')) abre(no.dataset.mid); else seleciona(no.dataset.mid); }
      const d={ ArrowLeft:[-16,0], ArrowRight:[16,0], ArrowUp:[0,-16], ArrowDown:[0,16] }[e.key]; if(d && e.altKey){ e.preventDefault(); const id=no.dataset.mid; no.style.left=Math.max(0,no.offsetLeft+d[0])+'px'; no.style.top=Math.max(0,no.offsetTop+d[1])+'px'; mzStore().pos[id]={ x:no.offsetLeft, y:no.offsetTop }; mzSalva(); mzFios(); } };
    no.onfocus=()=>{ if(!MZ.arrasta) seleciona(no.dataset.mid); };
    no.onpointerdown=e=>{ if(e.button!==0) return; const id=no.dataset.mid;
      if(e.target.closest('.mz-porta')){ e.preventDefault(); const A=[no.offsetLeft+no.offsetWidth, no.offsetTop+no.offsetHeight/2]; puxa.hidden=false;
        const mv=ev=>{ const p=mzPonto(ev); puxa.setAttribute('d', mzCaminho(A[0],A[1],p[0],p[1])); mzAlvo(mzSob(ev, id)); };
        const up=ev=>{ window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); puxa.hidden=true; puxa.setAttribute('d',''); const al=mzSob(ev, id); mzAlvo(null); if(al) mzLigaAgora(id, al.dataset.mid); };
        window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up); return; }
      const jaSel=MZ.sel===id, x0=e.clientX, y0=e.clientY, l0=no.offsetLeft, t0=no.offsetTop; let moveu=false; MZ.arrasta=id;
      const mv=ev=>{ const dx=ev.clientX-x0, dy=ev.clientY-y0; if(!moveu && Math.abs(dx)+Math.abs(dy)<5) return; moveu=true; const n=mzNoDom(id); if(!n) return; n.classList.add('indo'); n.style.left=Math.max(0,l0+dx)+'px'; n.style.top=Math.max(0,t0+dy)+'px'; mzFios(); };
      const up=()=>{ window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); MZ.arrasta=''; const n=mzNoDom(id);
        if(moveu && n){ n.classList.remove('indo'); mzStore().pos[id]={ x:n.offsetLeft, y:n.offsetTop }; mzSalva(); const p=$id('mzPlano'); if(p && (n.offsetLeft+n.offsetWidth+80>p.offsetWidth || n.offsetTop+n.offsetHeight+80>p.offsetHeight)) mzRepinta(); return; }
        if(n && n.classList.contains('task') && jaSel) abre(id); else seleciona(id); };
      window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up); };
  });
  // bandeja: arrastar um especialista/receita até uma peça (ou clicar com uma peça selecionada)
  mesa.querySelectorAll('.mz-peca,.mz-rec').forEach(b=>{
    const tipo=b.dataset.receita?'receita':'peca', qual=b.dataset.receita||b.dataset.peca;
    b.onclick=()=>{ if(b.__arrastou){ b.__arrastou=false; return; } const alvo=MZ.sel && mzNoDom(MZ.sel)?MZ.sel:'';
      if(!alvo){ toast(tipo==='receita'?'Clique num objetivo da mesa e depois na receita — ou arraste a receita até ele':'Arraste até uma peça da mesa — ou clique numa peça e depois aqui','info'); return; }
      if(tipo==='receita' && !/^g:/.test(alvo)){ toast('A receita entra num objetivo: clique num objetivo antes','info'); return; }
      mzPoe(tipo, qual, alvo, null); };
    b.onpointerdown=e=>{ if(e.button!==0) return; const x0=e.clientX, y0=e.clientY; let fant=null;
      const mv=ev=>{ if(!fant){ if(Math.abs(ev.clientX-x0)+Math.abs(ev.clientY-y0)<6) return; fant=b.cloneNode(true); fant.classList.add('mz-fant'); fant.style.width=b.offsetWidth+'px'; document.body.appendChild(fant); b.__arrastou=true; }
        fant.style.left=(ev.clientX-b.offsetWidth/2)+'px'; fant.style.top=(ev.clientY-18)+'px'; const al=mzSob(ev, ''); mzAlvo(tipo==='receita' && al && !al.classList.contains('goal')?null:al); };
      const up=ev=>{ window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); if(!fant) return; fant.remove(); mzAlvo(null);
        const al=mzSob(ev, ''), dentro=ev.target&&document.elementsFromPoint(ev.clientX, ev.clientY).some(x=>x.id==='mzPlano');
        if(al){ if(tipo==='receita' && !al.classList.contains('goal')){ toast('A receita entra num objetivo','info'); return; } mzPoe(tipo, qual, al.dataset.mid, null); }
        else if(dentro) mzPoe(tipo, qual, '', mzPonto(ev)); };
      window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up); };
  });
  // fundo: arrastar passeia pela mesa; clique no vazio tira a seleção
  if(area) area.onpointerdown=e=>{ if(e.button!==0 || e.target.closest('.mz-no,.mz-corta,button')) return; const x0=e.clientX, y0=e.clientY, sx=area.scrollLeft, sy=area.scrollTop; let moveu=false; area.classList.add('pegando');
    const mv=ev=>{ moveu=true; area.scrollLeft=sx-(ev.clientX-x0); area.scrollTop=sy-(ev.clientY-y0); };
    const up=()=>{ window.removeEventListener('pointermove', mv); window.removeEventListener('pointerup', up); area.classList.remove('pegando'); if(!moveu) seleciona(''); };
    window.addEventListener('pointermove', mv); window.addEventListener('pointerup', up); };
}
