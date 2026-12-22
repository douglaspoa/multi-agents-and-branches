// Starfork — 89-zz-artefatos-claude: ARTEFATOS DO CLAUDE dentro do Starfork (21/12, pedido do dono: "na central não
// podemos ver artefatos ou abrir eles"). Os agentes publicam páginas no claude.ai e deixam o link na conversa. Aqui:
//  - a lista deles (aba "Artefatos" + um bloco ao lado da conversa da Central), lida das falas das tarefas do
//    projeto (Rust: artefatos_claude_listar) e da conversa do Comando;
//  - abrir: SEMPRE numa aba do próprio Starfork (aba Navegador). Qualquer link de artefato clicado no app — na
//    conversa, na tarefa, num cartão — abre aqui dentro em vez de ir pro navegador de fora;
//  - a aba que abre no claude.ai guarda a conta (Rust: navexterno::perfil_guardado): a pessoa entra uma vez.
// Não confundir com os "artefatos da tarefa" (arquivos entregues — 23-kanban-artefatos-editor).

// @art-puro-inicio (puro — testado em app/tests/artefatos-claude.test.mjs; o Rust tem a mesma regra em artefatos_claude.rs)
const ART_RE_SRC='https:\\/\\/(?:www\\.)?claude\\.ai\\/(public\\/artifacts|artifacts|artifact)\\/([A-Za-z0-9_-]{6,80})';
function artE(s){ return String(s==null?'':s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }
/** endereço de artefato → o endereço normalizado (sem www, sem resto); qualquer outra coisa → ''. */
function artNorm(u){ const m=new RegExp('^'+ART_RE_SRC).exec(String(u||'').trim()); return m?'https://claude.ai/'+m[1]+'/'+m[2]:''; }
function artEh(u){ return !!artNorm(u); }
/** todos os artefatos citados em `texto`, na ordem, sem repetir: [{ url, id, title }] (title = nome do link em markdown, se houver). */
function artExtrai(texto){
  const t=String(texto||''), re=new RegExp(ART_RE_SRC,'g'), out=[]; let m;
  while((m=re.exec(t))){
    const url='https://claude.ai/'+m[1]+'/'+m[2]; let title='';
    const antes=t.slice(Math.max(0, m.index-200), m.index);
    if(antes.endsWith('](')){ const i=antes.lastIndexOf('['); if(i>=0){ const lb=antes.slice(i+1, -2).trim(); if(lb && !/\n/.test(lb) && !/^http/i.test(lb)) title=lb.slice(0,120); } }
    const ja=out.find(a=>a.url===url); if(ja){ if(!ja.title) ja.title=title; } else out.push({ url, id:m[2], title });
  }
  return out;
}
function artMs(v){ const n=typeof v==='number'?v:Date.parse(v||''); return n>0?(n<1e12?n*1000:n):0; }
/** junta listas (a primeira manda no que repete), um por endereço, do mais novo pro mais antigo. */
function artJunta(){
  const por=new Map();
  for(const l of arguments) for(const a of (l||[])){ const url=artNorm(a&&a.url); if(!url) continue; const ja=por.get(url);
    if(!ja) por.set(url, { url, id:url.split('/').pop(), title:String(a.title||''), taskId:a.taskId||'', agent:a.agent||'', ts:artMs(a.ts), onde:a.onde||'', resumo:!!a.resumo });
    else { if(!ja.title && a.title) ja.title=String(a.title); if(!ja.taskId && a.taskId) ja.taskId=a.taskId; if(a.resumo) ja.resumo=true; ja.ts=Math.max(ja.ts, artMs(a.ts)); } }
  return Array.from(por.values()).sort((a,b)=>b.ts-a.ts);
}
/** nome que a pessoa lê: o do link → o que a página disse ao abrir → "Artefato" + começo do id. */
function artNome(a, titulos){ const t=(a&&a.title)||((titulos||{})[a&&a.url])||''; return t?String(t):'Artefato '+String((a&&a.id)||'').slice(0,6); }
/** título que a página do claude.ai manda → só o nome do artefato ('' quando é só "Claude" ou tela de entrar). */
function artTituloPagina(t){ const s=String(t||'').replace(/\s*[-–—|]\s*Claude(\.ai)?\s*$/i,'').trim(); return (!s || /^(claude(\.ai)?|log ?in|sign ?in|entrar)$/i.test(s))?'':s.slice(0,120); }
function artFiltra(l, q, nomeDe){ const n=String(q||'').normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().trim(); if(!n) return l||[];
  return (l||[]).filter(a=>String(nomeDe(a)+' '+(a.de||'')+' '+a.url).normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().includes(n)); }
function artHa(agora, ts){ if(!ts) return ''; const m=Math.max(0, Math.floor((agora-ts)/60000)); return m<1?'agora':m<60?'há '+m+' min':m<1440?'há '+Math.floor(m/60)+' h':'há '+Math.floor(m/1440)+' d'; }
/** uma linha da lista. a: { url, nome, de (de onde veio, já em texto), taskId, quando } */
function artLinhaHtml(a){
  const E=artE;
  return `<li class="artrow"><button type="button" class="artrow-m" data-artabrir="${E(a.url)}" title="abrir aqui no Starfork"><b>${E(a.nome)}</b><span class="artrow-s">${a.de?E(a.de):'Artefato do Claude'}${a.quando?' · '+E(a.quando):''}</span></button>`
    +`<span class="artrow-a">${a.taskId?`<button type="button" class="btn sm quiet" data-arttask="${E(a.taskId)}" title="abrir a tarefa que publicou">tarefa</button>`:''}<button type="button" class="btn sm quiet" data-artcopia="${E(a.url)}" title="copiar o link">copiar link</button><button type="button" class="btn sm quiet" data-artfora="${E(a.url)}" title="abrir no seu navegador">abrir fora ↗</button><button type="button" class="btn sm primary" data-artabrir="${E(a.url)}">Abrir</button></span></li>`;
}
/** a página da aba. o: { itens (já com nome/de/quando), total, q, carregando, erro } */
function artPaginaHtml(o){
  const E=artE, l=o.itens||[];
  const corpo=o.erro?`<p class="artnota bad">Não consegui ler os artefatos: ${E(o.erro)}</p>`
    :(o.carregando && !o.total)?`<p class="artnota">Procurando artefatos nas conversas…</p>`
    :!o.total?`<div class="artvazio"><b>Nenhum artefato por aqui ainda</b><span>Quando um agente publicar um artefato do Claude e deixar o link na conversa, ele aparece nesta lista. Você também pode colar um link acima e abrir agora.</span></div>`
    :!l.length?`<p class="artnota">Nenhum artefato com “${E(o.q)}”.</p>`
    :`<ul class="artlist">${l.map(artLinhaHtml).join('')}</ul>`;
  return `<div class="artpg"><header class="arth"><div><h1>Artefatos do Claude</h1><p>As páginas que os agentes publicaram no Claude e citaram nas conversas deste projeto. Abrem numa aba aqui dentro; na primeira vez o Claude pede pra você entrar na sua conta, e isso fica guardado só neste computador.</p></div></header>`
    +`<form class="artcola" id="artCola"><input class="in" id="artLink" placeholder="Cole um link de artefato (claude.ai/artifact/…)" spellcheck="false" autocomplete="off" aria-label="link de um artefato do Claude"><button type="submit" class="btn">Abrir link</button></form>`
    +`<section class="artsec"><div class="artsec-h"><h2>Publicados${o.total?` <small>${o.total}</small>`:''}</h2>${o.total>4?`<input class="in artq" id="artQ" type="search" placeholder="Buscar pelo nome ou pela tarefa" value="${E(o.q||'')}" aria-label="buscar artefato">`:''}<button type="button" class="btn sm quiet" data-artrecarrega="1">Atualizar</button></div>${corpo}</section></div>`;
}
const ART_LADO_MAX=4;
/** o bloco ao lado da conversa da Central: os mais novos + "ver todos". Sem artefato nenhum, não ocupa espaço. */
function artLadoHtml(itens){
  const E=artE, l=itens||[]; if(!l.length) return '';
  return `<div class="cmdtks artlado"><div class="pdh"><span class="cmdeye">Publicados</span><h2>Artefatos</h2></div><section class="cmdtk-g">`
    +l.slice(0, ART_LADO_MAX).map(a=>`<button type="button" class="cmdtk artlado-b" data-artabrir="${E(a.url)}" title="abrir aqui no Starfork"><span class="cmdtk-l"><b>${E(a.nome)}</b></span><span class="cmdtk-n">${a.de?E(a.de):'Artefato do Claude'}${a.quando?' · '+E(a.quando):''}</span></button>`).join('')
    +`<button type="button" class="btn sm quiet artlado-t" data-artver="1">${l.length>ART_LADO_MAX?'Ver os '+l.length+' artefatos':'Ver todos'}</button></section></div>`;
}
const ART_RESUMO='como-foi-feito.md';
function artTipoArq(nome){ const n=String(nome||'').toLowerCase(); return /\.(png|jpe?g|gif|webp|svg|avif|bmp)$/.test(n)?'imagem':/\.(mp4|mov|webm|m4v)$/.test(n)?'vídeo':/\.pdf$/.test(n)?'PDF':/\.html?$/.test(n)?'página':/\.json$/.test(n)?'dados':'documento'; }
/** a etapa "Artefatos" da tarefa. o: { claude:[{url,nome,quando}], arquivos:[nome], encerrada, rodando } */
function artTarefaHtml(o){
  const E=artE, todos=o.claude||[], pub=todos.find(a=>a.resumo)||null, cl=todos.filter(a=>a!==pub), arqs=(o.arquivos||[]).filter(n=>n && n!=='requirements.json'), tem=arqs.includes(ART_RESUMO), outros=arqs.filter(n=>n!==ART_RESUMO);
  const resumo=pub
    ?`<div class="artcard on"><span class="cmdeye">Resumo padrão · publicado no Claude</span><b>Como foi feita</b><span class="artrow-s">Que problema resolve, o que foi feito, como, onde mexeu e como ver funcionando.</span><span class="artcard-as"><button type="button" class="btn sm primary" data-artabrir="${E(pub.url)}">Abrir</button>${tem?`<button type="button" class="btn sm quiet" data-artarq="${E(ART_RESUMO)}">ver o texto</button>`:''}<button type="button" class="btn sm quiet" data-artcopia="${E(pub.url)}">copiar link</button></span></div>`
    :tem
    ?`<button type="button" class="artcard on" data-artarq="${E(ART_RESUMO)}"><span class="cmdeye">Resumo padrão</span><b>Como foi feita</b><span class="artrow-s">Que problema resolve, o que foi feito, como, onde mexeu e como ver funcionando.</span><span class="artcard-a">Abrir</span></button>`
    :`<div class="artcard"><span class="cmdeye">Resumo padrão</span><b>Como foi feita</b><span class="artrow-s">${o.rodando?'O agente escreve este resumo ao terminar o trabalho.':o.encerrada?'Esta tarefa terminou antes de o resumo padrão existir, por isso não tem um.':'Ainda não foi escrito. O agente escreve este resumo ao terminar o trabalho.'}</span></div>`;
  const sec=(tit, n, corpo)=>`<section class="artsec"><div class="artsec-h"><h2>${tit}${n?` <small>${n}</small>`:''}</h2></div>${corpo}</section>`;
  return `<div class="artpg arttask" data-arttela="1"><header class="arth"><div><h1>Artefatos desta tarefa</h1><p>O resumo de como ela foi feita, as páginas que o agente publicou no Claude e os arquivos que ela entregou. Tudo abre aqui dentro.</p></div></header>`
    +sec('Como foi feita', 0, resumo)
    +sec('Publicados no Claude', cl.length, cl.length?`<ul class="artlist">${cl.map(a=>artLinhaHtml({ url:a.url, nome:a.nome, de:'Artefato do Claude', quando:a.quando, taskId:'' })).join('')}</ul>`:`<p class="artnota">Esta tarefa ainda não publicou nenhuma página no Claude. Peça ao agente ("publique isso como artefato") e ela aparece aqui.</p>`)
    +sec('Arquivos entregues', outros.length, outros.length?`<ul class="artlist">${outros.map(n=>`<li class="artrow"><button type="button" class="artrow-m" data-artarq="${E(n)}" title="abrir aqui no Starfork"><b>${E(n)}</b><span class="artrow-s">${E(artTipoArq(n))}</span></button><span class="artrow-a"><button type="button" class="btn sm primary" data-artarq="${E(n)}">Abrir</button></span></li>`).join('')}</ul>`:`<p class="artnota">Nenhum outro arquivo entregue ainda (provas, documentos, vídeos).</p>`)
    +`</div>`;
}
// @art-puro-fim

const ART={ lista:[], carregado:false, carregando:false, erro:'', quando:0, repo:'', q:'', montado:false, html:'', avisouLogin:false };
const ART_IC='<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><rect x="2.4" y="2.6" width="11.2" height="10.8" rx="1.8"/><path d="M2.4 5.8h11.2M5.2 8.6h5.6M5.2 10.8h3.4" stroke-linecap="round"/></svg>';
function artTitulos(){ try{ const o=JSON.parse(localStorage.getItem('art:titulos')||'{}'); return (o && typeof o==='object')?o:{}; }catch(_){ return {}; } }
function artTituloGuarda(url, titulo){ const u=artNorm(url), t=artTituloPagina(titulo); if(!u || !t) return false; const o=artTitulos(); if(o[u]===t) return false; o[u]=t;
  try{ const ks=Object.keys(o); if(ks.length>400) ks.slice(0, ks.length-400).forEach(k=>delete o[k]); localStorage.setItem('art:titulos', JSON.stringify(o)); }catch(_){ } return true; }
function artRepo(){ return (typeof state!=='undefined' && state.repo)||''; }
function artTaskDe(id){ return ((typeof state!=='undefined' && state.tasks)||[]).find(t=>t.id===id)||null; }
/** os artefatos citados na conversa do Comando deste projeto (perguntas, respostas e cartões com texto) */
function artDoComando(){
  const out=[]; try{ const ms=(typeof CMD!=='undefined' && CMD.msgs && CMD.msgs[artRepo()])||[];
    for(const m of ms){ const tx=[m&&m.text, m&&m.q, m&&m.tx].filter(x=>typeof x==='string').join('\n'); if(tx.indexOf('claude.ai/')<0) continue; for(const a of artExtrai(tx)) out.push(Object.assign(a, { ts:m.at||m.ts||0, onde:'comando' })); } }catch(_){ }
  return out;
}
/** a lista pronta pra tela: nome, de onde veio e há quanto tempo */
function artItens(){
  const tit=artTitulos(), agora=Date.now();
  return artJunta(ART.lista, artDoComando()).map(a=>{ const t=a.taskId?artTaskDe(a.taskId):null; let de='';
    if(t){ const c=(typeof cmdCode==='function'?cmdCode(t):'')||''; const d=document.createElement('div'); d.innerHTML=(typeof mdTitle==='function'?mdTitle(t.title||''):artE(t.title||'')); de=(c?c+' · ':'')+(d.textContent||'').slice(0,60); }
    else if(a.onde==='comando') de='Conversa do Comando';
    return Object.assign({}, a, { nome:artNome(a, tit), de, quando:artHa(agora, a.ts) }); });
}
async function artCarrega(forca){
  const repo=artRepo(); if(ART.repo!==repo){ ART.repo=repo; ART.lista=[]; ART.carregado=false; ART.quando=0; }
  if(ART.carregando || !repo) return ART.lista;
  if(!forca && ART.carregado && Date.now()-ART.quando<60000) return ART.lista;
  ART.carregando=true;
  try{ const l=await (typeof invokeQuiet==='function'?invokeQuiet('artefatos_claude_listar'):invoke('artefatos_claude_listar')); if(artRepo()===repo){ const antes=JSON.stringify(ART.lista.map(a=>a.url)); ART.lista=Array.isArray(l)?l:[]; ART.erro=''; ART.carregado=true; ART.quando=Date.now();
      if(antes!==JSON.stringify(ART.lista.map(a=>a.url))) artMudou(); } }
  catch(e){ ART.erro=String((e&&e.message)||e).slice(0,200); ART.carregado=true; ART.quando=Date.now(); }
  finally{ ART.carregando=false; }
  artPinta(); return ART.lista;
}
/** a lista mudou: o bloco ao lado da conversa redesenha (ele é montado na hora, a partir do que já está em memória) */
function artMudou(){ try{ if(typeof CMD!=='undefined'){ CMD.sideHtml=''; if(CMD.mounted && typeof cmdPaint==='function') cmdPaint(); } }catch(_){ } }
/** chamado pela Central ao montar o lado direito: devolve o bloco e, sem travar nada, confere se há novidade */
function artLadoCentral(){ if(!ART.carregando && (!ART.carregado || ART.repo!==artRepo() || Date.now()-ART.quando>60000)) setTimeout(()=>artCarrega(false), 0); try{ return artLadoHtml(artItens()); }catch(_){ return ''; } }

/** ABRIR: numa aba do Starfork (aba Navegador). Dentro de um painel dividido, quem abre é a janela principal. */
function artAbrir(url){
  const u=artNorm(url); if(!u){ if(typeof toast==='function') toast('esse link não é de um artefato do Claude','warn'); return false; }
  try{ if(typeof SF_PANE!=='undefined' && SF_PANE && window.parent && window.parent!==window && typeof window.parent.artAbrir==='function') return window.parent.artAbrir(u); }catch(_){ }
  if(typeof cvOpenTop!=='function'){ if(typeof openExternal==='function') openExternal(u); return false; }
  let lado=false; try{ lado=typeof cvSplitable==='function' && typeof cvTabOf==='function' && typeof activeTab!=='undefined' && cvSplitable(cvTabOf(activeTab)); }catch(_){ }
  try{ cvOpenTop({ kind:'web', url:u }, lado?{ split:'right' }:{}); return true; }
  catch(e){ if(typeof showErr==='function') showErr(e, 'Não consegui abrir o artefato'); return false; }
}

// ---------- a aba "Artefatos" ----------
function artPinta(){
  const pg=$id('artefatosPage'); if(!pg || !ART.montado) return;
  const todos=artItens(), h=artPaginaHtml({ itens:artFiltra(todos, ART.q, a=>a.nome), total:todos.length, q:ART.q, carregando:ART.carregando, erro:ART.erro });
  if(h===ART.html) return; ART.html=h;
  const foco=document.activeElement && document.activeElement.id, pos=foco && document.activeElement.selectionStart, colado=($id('artLink')||{}).value||'';
  pg.innerHTML=h;
  if(colado){ const i=$id('artLink'); if(i) i.value=colado; }
  if(foco==='artQ' || foco==='artLink'){ const i=$id(foco); if(i){ i.focus(); try{ i.setSelectionRange(pos, pos); }catch(_){ } } }
}
function artMonta(){
  const pg=$id('artefatosPage'); if(!pg || ART.montado) return; ART.montado=true;
  pg.addEventListener('input', e=>{ if(e.target.id==='artQ'){ ART.q=e.target.value; artPinta(); } });
  pg.addEventListener('submit', e=>{ if(e.target.id!=='artCola') return; e.preventDefault(); const i=$id('artLink'), v=(i.value||'').trim(); if(!v) return; const u=artNorm(/^https?:/i.test(v)?v:'https://'+v.replace(/^\/+/,'')); if(!u){ toast('cole um link de artefato do Claude (claude.ai/artifact/…)','warn'); return; } i.value=''; artAbrir(u); });
  pg.addEventListener('click', e=>{ const b=e.target.closest && e.target.closest('[data-arttask],[data-artcopia],[data-artfora],[data-artrecarrega]'); if(!b) return;
    if(b.dataset.arttask){ if(typeof openWorkspace==='function') openWorkspace(b.dataset.arttask); return; }
    if(b.dataset.artcopia){ if(typeof copyLink==='function') copyLink(b.dataset.artcopia, b); return; }
    if(b.dataset.artfora){ if(typeof openExternal==='function') openExternal(b.dataset.artfora); return; }
    if(b.dataset.artrecarrega){ ART.html=''; artCarrega(true); artPinta(); } });
}
if(typeof VIEW_META!=='undefined'){ VIEW_META.artefatos={ title:'Artefatos', icon:ART_IC }; VIEW_OVERLAY.artefatos='artefatosOverlay'; }
if(typeof SEM_NAV!=='undefined') SEM_NAV.artefatos='artefatosBtn';
if(typeof viewOpen==='function' && !viewOpen.__artefatos){
  const vo=viewOpen;
  viewOpen=function(kind){
    if(kind==='artefatos'){ artMonta(); ART.html=''; if(typeof ovShow==='function') ovShow('artefatosOverlay'); artPinta(); artCarrega(Date.now()-ART.quando>5000); return; }
    return vo.apply(this, arguments);
  };
  viewOpen.__artefatos=true;
}
function openArtefatos(){ if(typeof openTab==='function') openTab('artefatos'); }
if(typeof bindClick==='function') bindClick('artefatosBtn', openArtefatos);

// ---------- qualquer link de artefato clicado no app abre AQUI DENTRO ----------
// Captura (antes dos cliques de cada tela): link em texto (a[href], data-exthref), botão "abrir ↗" do Comando
// (data-cmdlk) e os botões desta tela (data-artabrir). "abrir fora" (data-artfora) continua indo pro navegador.
document.addEventListener('click', e=>{
  const t=e.target; if(!t || !t.closest) return;
  const v=t.closest('[data-artver]'); if(v){ e.preventDefault(); e.stopPropagation(); openArtefatos(); return; }
  const el=t.closest('[data-artabrir],[data-cmdlk],a[data-exthref],a[href]'); if(!el || el.closest('[data-artfora]')) return;
  const u=el.getAttribute('data-artabrir')||el.getAttribute('data-cmdlk')||el.getAttribute('data-exthref')||el.getAttribute('href')||'';
  if(!artEh(u)) return;
  e.preventDefault(); e.stopPropagation(); artAbrir(u);
}, true);

// ---------- o que a aba do claude.ai conta: o nome do artefato e a tela de entrar ----------
try{ window.__TAURI__.event.listen('web-nav', ev=>{ const p=ev&&ev.payload; if(!p || typeof NAT==='undefined') return;
  const v=Object.values(NAT.views).find(x=>x.label===p.label); if(!v) return; const tab=(typeof cvTabOf==='function')?cvTabOf(v.tab):null; if(!tab || !artEh(tab.url)) return;
  if(p.title && artEh(p.url||v.cur) && artTituloGuarda(tab.url, p.title)){ const n=artTitulos()[artNorm(tab.url)]; if(n){ tab.title=n.slice(0,28); if(typeof renderTabs==='function') renderTabs(); } ART.html=''; artPinta(); artMudou(); }
  if(p.url && /^https:\/\/(www\.)?claude\.ai\/(login|logout|oauth|magic-link)/.test(p.url) && !ART.avisouLogin){ ART.avisouLogin=true; if(typeof toast==='function') toast('Entre na sua conta do Claude nesta aba. Fica guardado só neste computador; depois os artefatos abrem direto.','info'); }
}); }catch(_){ }
// o nome já conhecido vira o título da aba (antes de a página carregar)
function artTituloAba(url){ const u=artNorm(url); if(!u) return ''; return artTitulos()[u]||(artItens().find(a=>a.url===u)||{}).nome||'Artefato do Claude'; }

// ---------- a etapa "Artefatos" dentro da tarefa (20-workspace-tarefa chama fwRenderArtefatos) ----------
function artArqsDe(t){ try{ return (typeof entregaArts==='function'?entregaArts(t):[]).map(a=>a&&a.name).filter(Boolean); }catch(_){ return []; } }
function artDaTarefa(t){ return artItens().filter(a=>a.taskId===t.id); }
/** quantos itens a etapa tem (linha da lateral da tarefa) */
function artDaTarefaN(t){ try{ return ART.lista.filter(a=>a.taskId===t.id).length+artArqsDe(t).length; }catch(_){ return 0; } }
function artAbrirArquivo(taskId, nome){
  let lado=false; try{ lado=typeof cvSplitable==='function' && typeof cvTabOf==='function' && cvSplitable(cvTabOf(activeTab)); }catch(_){ }
  try{ if(typeof cvOpenTop==='function'){ cvOpenTop({ kind:'doc', taskId, ref:'art:'+nome }, lado?{ split:'right' }:{}); return; } }catch(_){ }
  if(typeof openArtifact==='function') openArtifact(taskId, nome);
}
function fwRenderArtefatos(t, main){
  // lê uma vez por estado da tarefa (arquivos) e no máximo a cada minuto (links): nada de leitura a cada redesenho
  if(typeof loadArtifacts==='function'){ const c=(typeof artifactsCache!=='undefined')?artifactsCache[t.id]:null; if(!c || c.status!==t.status) loadArtifacts(t.id, t.status).then(()=>{ if(typeof fwTask!=='undefined' && fwTask===t.id && fwMode==='artefatos') renderWorkspace(); }).catch(()=>{}); }
  if(!ART.carregando && (!ART.carregado || ART.repo!==artRepo() || Date.now()-ART.quando>60000)) artCarrega(false).then(()=>{ if(typeof fwTask!=='undefined' && fwTask===t.id && fwMode==='artefatos') renderWorkspace(); });
  const h=artTarefaHtml({ claude:artDaTarefa(t), arquivos:artArqsDe(t), encerrada:typeof taskIsDone==='function' && taskIsDone(t), rodando:['running','thinking'].includes(t.status)||!!t.busy });
  if(main.__artH===h && main.querySelector('[data-arttela]')) return;
  main.__artH=h; main.innerHTML=h;
  main.onclick=null;
  const tela=main.querySelector('[data-arttela]');
  tela.addEventListener('click', e=>{ const b=e.target.closest && e.target.closest('[data-artarq],[data-artcopia],[data-artfora]'); if(!b) return;
    if(b.dataset.artarq) return artAbrirArquivo(t.id, b.dataset.artarq);
    if(b.dataset.artcopia){ if(typeof copyLink==='function') copyLink(b.dataset.artcopia, b); return; }
    if(b.dataset.artfora){ if(typeof openExternal==='function') openExternal(b.dataset.artfora); } });
}
