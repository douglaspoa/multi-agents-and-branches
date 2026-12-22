// Roteiro do e2e do MEU TRABALHO POR PROJETO + CORRIDA DOS AGENTES (build de teste isolada; dados fictícios semeados
// pelo semear.mjs). Confere a tela pelo que a pessoa lê, faz um sub-agente terminar no meio e fotografa cada estado.
(async()=>{
const R=(l)=>invokeQuiet('e2e_report',{ line:String(l) }).catch(()=>{});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const until=async(fn,ms=30000,step=250)=>{ const t0=Date.now(); while(Date.now()-t0<ms){ try{ const v=await fn(); if(v) return v; }catch(_){ } await sleep(step); } return null; };
const ok=(name, v, extra)=>R((v?'OK   ':'FALHA ')+name+(extra?' · '+String(extra).replace(/\s+/g,' ').slice(0,260):''));
const foto=async(n)=>{ await sleep(500); await R('SHOT '+n); await sleep(1300); };
const pg=()=>document.getElementById('meuPage');
const card=(nome)=>[...pg().querySelectorAll('.mpc')].find(c=>(c.querySelector('h2')||{}).textContent===nome);
const linha=(c, titulo)=>[...c.querySelectorAll('.mpt')].find(x=>(x.querySelector('.mpt-t')||{}).textContent.includes(titulo));
const tx=el=>el?el.textContent.replace(/\s+/g,' ').trim():'';
window.addEventListener('error', e=>R('ERRO js '+e.message+' @'+String(e.filename||'').split('/').pop()+':'+e.lineno));
window.addEventListener('unhandledrejection', e=>R('ERRO promessa '+String((e.reason&&e.reason.message)||e.reason).slice(0,200)));
// a janela de teste abre sem foco e pode ficar atrás das outras: o app, certo, pausa as leituras com a janela escondida.
// Aqui o roteiro precisa delas, então a página se declara visível (só neste roteiro).
try{ Object.defineProperty(document, 'hidden', { get:()=>false, configurable:true }); Object.defineProperty(document, 'visibilityState', { get:()=>'visible', configurable:true }); }catch(_){ }
try{
  await until(()=>(state.tasks||[]).length>=8, 60000); await R('BOOT '+(state.tasks||[]).length+' tarefas');
  const repoApi=state.repo;
  semIr('meu'); await until(()=>pg() && pg().querySelectorAll('.mpc:not(.mpc-sk)').length>=3, 20000);
  const cards=[...pg().querySelectorAll('.mpc h2')].map(h=>h.textContent);
  await ok('por projeto: um card por projeto desta máquina, não só o aberto', ['loja-api','loja-web','painel-admin'].every(n=>cards.includes(n)) && !!card('loja-api').querySelector('.mpc-tag'), cards.join(', '));
  await ok('por projeto: quem pede você vem na frente dos outros', cards.indexOf('loja-api')<cards.indexOf('loja-web') && !!card('loja-api').querySelector('.mpsec.s-voce'), cards.join(' > '));
  const tile=k=>tx(pg().querySelector('.mptile.'+k+' .mptile-n')), hoje=MP.tasks.filter(t=>['merged','done'].includes(t.status) && new Date(t.finishedAt).toDateString()===new Date().toDateString()).length;
  await ok('placar: rodando, sub-agentes, precisam de você e entregas de hoje batem com os projetos', tile('t-run')==='2' && /2 sub-agentes trabalhando/.test(tx(pg().querySelector('.mptile.t-run'))) && tile('t-voce')==='2' && tile('t-hoje')===String(hoje) && +tile('t-seq')>=1,
    'rodando='+tile('t-run')+' voce='+tile('t-voce')+' hoje='+tile('t-hoje')+'/'+hoje+' seq='+tile('t-seq')+' · '+tx(pg().querySelector('.mptile.t-seq small')));
  const frete=linha(card('loja-api'), 'Frete grátis');
  await ok('progresso: previsão salva vira barra, porcentagem e quanto falta', !!frete && /^5\d%$/.test(tx(frete.querySelector('.mpt-pct'))) && /2[2-4] de ~40 min · falta ~1[6-8] min/.test(tx(frete.querySelector('.mpt-eta'))) && /previsão feita ao criar a tarefa — é estimativa/.test(tx(frete.querySelector('.mpt-eta small'))), tx(frete&&frete.querySelector('.mpt-go')));
  await ok('progresso: os marcos mostram onde a tarefa está (editou e já rodou comando: conferindo)', tx(frete.querySelector('.mpmarcos li.at'))==='Conferindo' && frete.querySelectorAll('.mpmarcos li.ok').length===2, tx(frete.querySelector('.mpmarcos')));
  const carr=linha(card('loja-web'), 'Carrinho lento');
  await ok('progresso: sem previsão da tarefa, mostra a FAIXA do costume do projeto e a porcentagem só como aproximação (com til), sem "falta X"', !!carr && /1[4-6] min de trabalho · aqui costuma levar/.test(tx(carr.querySelector('.mpt-eta'))) && /faixa das 3 últimas entregas deste projeto — não é promessa/.test(tx(carr.querySelector('.mpt-eta small'))) && /^~\d+%$/.test(tx(carr.querySelector('.mpt-pct'))) && !!carr.querySelector('.mpt-bar.faixa b'), tx(carr&&carr.querySelector('.mpt-go')).slice(0,160));
  const adm=card('painel-admin');
  await ok('por projeto: erro aparece como "precisa de você" com o motivo, e a fila não finge que está rodando', /erro: a migração falhou/.test(tx(adm.querySelector('.mpsec.s-voce'))) && /Relatório mensal/.test(tx(adm.querySelector('.mpsec.s-fila'))) && !adm.querySelector('.mpsec.s-rodando'), tx(adm));
  const race=()=>linha(card('loja-api'), 'Frete grátis').querySelector('.mprace');
  const lanes=()=>[...race().querySelectorAll('.mplane')];
  await ok('corrida: os cinco sub-agentes da sessão, três já chegaram (com a posição) e dois rodando', !!race() && /5 agentes/.test(tx(race().querySelector('.mprace-t'))) && /3 de 5 terminaram/.test(tx(race().querySelector('.mprace-s'))) && lanes().length===5 && lanes().filter(l=>l.classList.contains('feito')).length===3 && lanes().filter(l=>l.classList.contains('rodando')).length===2 && tx(lanes()[0].querySelector('.mplane-pos'))==='1º' && tx(lanes()[0].querySelector('.mplane-pct'))==='100%' && /^~\d+%$/.test(tx(lanes()[4].querySelector('.mplane-pct'))) && tx(race().querySelector('.mprace-pct'))==='60%',
    tx(race().querySelector('.mprace-h'))+' | '+lanes().map(l=>tx(l.querySelector('.mplane-pos'))+' '+tx(l.querySelector('b'))).join(' / '));
  await ok('corrida: cada raia diz o que o agente está fazendo agora, e a previsão vem dos que já terminaram', /rodando npm test -- frete/.test(tx(lanes()[3])) && /escrevendo docs\/frete\.md/.test(tx(lanes()[4])) && /falta ~|já passaram do tempo dos outros/.test(tx(race().querySelector('.mprace-s'))) && /mediana dos 3 que já terminaram nesta sessão/.test(tx(race().querySelector('.mprace-nota'))),
    tx(lanes()[3].querySelector('.mplane-do'))+' | '+tx(lanes()[4].querySelector('.mplane-do'))+' | '+tx(race().querySelector('.mprace-nota')));
  const el0=tx(lanes()[4].querySelector('[data-mpel]')); await sleep(2300);
  await ok('corrida: o tempo de cada agente anda sozinho, sem repintar a tela', !!el0 && tx(lanes()[4].querySelector('[data-mpel]'))!==el0, el0+' → '+tx(lanes()[4].querySelector('[data-mpel]')));
  await foto('depois-1-por-projeto');
  pg().scrollTop=pg().scrollHeight; await foto('depois-2-rolado'); pg().scrollTop=0;
  // um agente termina no disco (o harness escreve o fim da conversa dele): a corrida anda sem ninguém recarregar
  await R('TERMINA a4teste');
  const quatro=await until(()=>/4 de 5 terminaram/.test(tx(race().querySelector('.mprace-s'))), 20000);
  await ok('ao vivo: o agente termina e a corrida passa pra 4 de 5 sozinha, com o resumo do que ele entregou', !!quatro && /14 passaram/.test(tx(race())) && lanes().filter(l=>l.classList.contains('feito')).length===4, tx(race().querySelector('.mprace-h')));
  await foto('depois-3-quatro-de-cinco');
  await R('TERMINA a5doc');
  const fim=await until(()=>/os 5 agentes terminaram em/.test(tx(race().querySelector('.mprace-s'))), 20000);
  const brinde=await until(()=>/Esquadrão completo — 5 agentes/.test(tx(document.getElementById('appToast'))), 6000);
  await ok('ao vivo: a leva fecha, mostra o tempo total e avisa "Esquadrão completo" uma vez', !!fim && !!brinde && tile('t-run')==='2' && /sem sub-agentes agora/.test(tx(pg().querySelector('.mptile.t-run'))), tx(race().querySelector('.mprace-h'))+' | '+tx(document.getElementById('appToast')));
  await foto('depois-4-esquadrao-completo');
  // a lista antiga continua a um clique, e a escolha fica guardada
  pg().querySelector('[data-mpvista="lista"]').click(); await sleep(600);
  await ok('lista: a visão antiga continua disponível e a troca fica guardada', !!pg().querySelector('.meugrid') && !!pg().querySelector('.mpvista') && lsGet('meu:vista')==='lista' && !pg().querySelector('.mpgrid'));
  await foto('depois-5-lista');
  pg().querySelector('[data-mpvista="projetos"]').click(); await until(()=>pg().querySelector('.mpgrid'), 5000);
  // busca por projeto
  { const q=document.getElementById('meuQ'); q.focus(); q.value='loja-web'; q.dispatchEvent(new Event('input', { bubbles:true })); await sleep(500);
    const so=[...pg().querySelectorAll('.mpc h2')].map(h=>h.textContent);
    await ok('busca: pelo nome do projeto sobra só o card dele', so.length===1 && so[0]==='loja-web' && document.activeElement===document.getElementById('meuQ'), so.join(', '));
    const q2=document.getElementById('meuQ'); q2.value=''; q2.dispatchEvent(new Event('input', { bubbles:true })); await sleep(400); }
  // janela estreita (1000) e larga (1600), se o app deixar redimensionar
  { let mudou=false; try{ const W=window.__TAURI__.window, w=W.getCurrentWindow(); await w.setSize(new W.LogicalSize(1000, 700)); await sleep(900); mudou=window.innerWidth<1100; }catch(e){ await R('NOTA não redimensionou: '+String((e&&e.message)||e).slice(0,120)); }
    if(mudou){ const semCorte=[...pg().querySelectorAll('.mpc, .mptile')].every(c=>c.scrollWidth<=c.clientWidth+1) && pg().scrollWidth<=pg().clientWidth+1;
      await ok('estreito (1000 px): nada cortado nem rolagem de lado', semCorte, 'largura='+window.innerWidth+' pg='+pg().scrollWidth+'/'+pg().clientWidth); await foto('depois-6-1000px');
      try{ const W=window.__TAURI__.window, w=W.getCurrentWindow(); await w.setSize(new W.LogicalSize(1600, 950)); await sleep(900);
        await ok('largo (1600 px): os três cards cabem lado a lado', new Set([...pg().querySelectorAll('.mpc')].map(c=>Math.round(c.getBoundingClientRect().top))).size===1, 'largura='+window.innerWidth); await foto('depois-7-1600px');
        await w.setSize(new W.LogicalSize(1280, 820)); await sleep(700); }catch(_){ } } }
  // abrir a tarefa de OUTRO projeto pelo card: troca de projeto e abre a tarefa
  linha(card('loja-web'), 'Carrinho lento').querySelector('[data-mpabrir]').click();
  const trocou=await until(()=>/loja-web$/.test(state.repo||'') && /^task:carrinho/.test(String(activeTab)), 25000);
  await ok('abrir: clicar na tarefa de outro projeto troca de projeto e abre a tarefa', !!trocou, 'repo='+String(state.repo).split('/').pop()+' aba='+activeTab);
  // um agente só: a conversa mostra o progresso e o que falta (16/12)
  { const pr=await until(()=>{ const f=document.getElementById('tlProg'); return f && f.querySelector('.tlprog-l') ? f : null; }, 30000), r=pr&&pr.getBoundingClientRect();
    await ok('conversa: tarefa de um agente só mostra andamento e previsão', !!pr && /de trabalho ·/.test(tx(pr)) && r.height>15 && r.height<48, pr?tx(pr)+' · altura='+Math.round(r.height):'sem faixa'); await foto('depois-9-conversa');
    const i=document.querySelector('#tlProg .mpt-bar i'), cor=i?getComputedStyle(i).backgroundColor:'', larg=i?i.getBoundingClientRect().width/i.parentElement.getBoundingClientRect().width:0;
    await ok('conversa: a barra aparece preenchida', !!i && cor!=='rgba(0, 0, 0, 0)' && larg>.1, 'cor='+cor+' · '+Math.round(larg*100)+'%');
    const tema=document.documentElement.dataset.theme; document.documentElement.dataset.theme='light'; await foto('depois-10-conversa-claro'); if(tema) document.documentElement.dataset.theme=tema; else delete document.documentElement.dataset.theme; }
  // a faixa de agentes em cima do terminal da tarefa
  await switchToProjectTask(repoApi, 'frete');
  const faixa=await until(()=>{ const f=document.getElementById('tlAgentes'); return f && f.querySelector('.mprace') ? f : null; }, 30000);
  await ok('terminal: a tarefa aberta mostra a corrida dos agentes em cima do terminal', !!faixa && /5 agentes/.test(tx(faixa)) && faixa.dataset.task==='frete', faixa?tx(faixa.querySelector('.mprace-h')):'sem faixa · aba='+activeTab+' termView='+(typeof termViewOf==='function'&&T('frete')?!!termViewOf(T('frete')):'?'));
  { const l=await until(()=>document.querySelector('#tlProg[data-task="frete"] .tlprog-l'), 15000), d=MP.tasks.find(x=>x.id==='frete'), tt=T('frete'); await ok('conversa: % e previsão cabem na linha, junto da corrida dos agentes', !!l && /\d+%/.test(tx(l)) && l.scrollWidth<=l.clientWidth+1, l?tx(l):'sem faixa · oculta='+document.hidden+' dado='+!!d+' mesmo repo='+(!!d&&d.repo===state.repo)+' status='+(tt&&tt.status)+' busy='+(tt&&tt.busy)); }
  if(faixa){ const b=faixa.querySelector('[data-mpracetg]'); if(b.getAttribute('aria-expanded')!=='true'){ b.click(); await sleep(400); }
    await ok('terminal: abrir a faixa mostra as raias sem tomar a tela do terminal', document.querySelectorAll('#tlAgentes .mplane').length===5 && document.getElementById('tlAgentes').getBoundingClientRect().height<330, 'altura='+Math.round(document.getElementById('tlAgentes').getBoundingClientRect().height));
    { const f=document.querySelector('#tlAgentes .mplane-fill'); await ok('terminal: as raias dos agentes aparecem preenchidas', !!f && getComputedStyle(f).backgroundColor!=='rgba(0, 0, 0, 0)', f?getComputedStyle(f).backgroundColor:'sem raia'); }
    await sleep(1500); await foto('depois-8-terminal'); }
}catch(e){ await R('ERRO roteiro '+String((e&&e.stack)||e).replace(/\s+/g,' ').slice(0,300)); }
function T(id){ return (state.tasks||[]).find(t=>t.id===id); }
await R('NOTA janela oculta='+document.hidden);
await R('FIM');
})();
