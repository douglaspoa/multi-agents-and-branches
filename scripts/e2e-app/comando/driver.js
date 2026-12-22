// Roteiro do e2e do COMANDO (build de teste isolada): o chat de verdade, pelo caminho de verdade (cmdSay → comando_plan no
// Rust → IA falsa → plano → cartões). Pega o que os testes de unidade não pegam: corte do pedido, busca rodando no app,
// issue achada por pedaço de descrição. Dados fictícios.
(async()=>{
const R=(l)=>invokeQuiet('e2e_report',{ line:String(l) }).catch(()=>{});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const until=async(fn,ms=30000,step=250)=>{ const t0=Date.now(); while(Date.now()-t0<ms){ try{ const v=await fn(); if(v) return v; }catch(_){ } await sleep(step); } return null; };
const T=id=>(state.tasks||[]).find(t=>t.id===id);
const ok=(name, v, extra)=>R((v?'OK   ':'FALHA ')+name+(extra?' · '+extra:''));
window.addEventListener('error', e=>R('ERRO js '+e.message+' @'+String(e.filename||'').split('/').pop()+':'+e.lineno));
window.addEventListener('unhandledrejection', e=>R('ERRO promessa '+String((e.reason&&e.reason.message)||e.reason).slice(0,200)));
try{
  await until(()=>(state.tasks||[]).length>=40, 60000);
  await R('BOOT '+(state.tasks||[]).length+' tarefas');
  // painel de issues falso, já carregado (sem rede): 6 issues com descrição + 44 parecidas entre si
  const st=[{ id:'todo', label:'Backlog', kind:'todo' }, { id:'doing', label:'Em andamento', kind:'doing' }, { id:'done', label:'Concluído', kind:'done' }];
  const base=[['LW-300','Frete grátis acima de 200','Hoje o frete é sempre cobrado. Regra nova: pedidos acima de R$ 200 têm frete grátis.'],['LW-301','Exportar pedidos em CSV','O financeiro precisa baixar a planilha de pedidos do mês.'],
    ['LW-302','Login social','Permitir entrar com a conta do Google e da Apple, vinculando ao cadastro existente pelo e-mail.'],['LW-303','Tela de rastreio','O cliente acompanha a entrega com o código da transportadora.'],
    ['LW-304','Cupom de primeira compra','Desconto de 10% automático no primeiro pedido.'],['LW-305','Lentidão no carrinho','O carrinho demora mais de 4 segundos pra abrir quando há mais de 30 itens.']]
    .concat(Array.from({ length:44 }, (_, k)=>['LW-'+(400+k), ['Ajuste de layout no rodapé','Texto de ajuda do checkout','Ícones do menu lateral','Cor do botão de pagar'][k%4]+' '+(k+1), 'Pequeno ajuste visual pedido pelo time de produto.']));
  trkLoad=async()=>{}; trkFetchIssues=async()=>{};
  trk={ name:'Painel de teste', docs:'', connector:{ baseUrl:'http://127.0.0.1:9', ops:{ list:{} }, statuses:st, vars:[] }, vars:{}, projects:[], allProjects:true, rules:{} };
  trkIssues=base.map(([code,title,description])=>({ id:code, code, title, description, status:'todo', assignee:'', url:'' })); trkIssuesAt=Date.now();
  openTab('comando'); await until(()=>document.getElementById('cmdQ'), 15000); await sleep(800);
  await ok('painel falso ligado', cmdTrkOn() && trkIssues.length===50, trkIssues.length+' issues');
  // conversa longa: empurra o pedido pra além do teto antigo de 24 mil caracteres
  for(let k=0;k<16;k++) cmdMsgs().push(k%2?{ r:'bot', k:'txt', text:'Resposta antiga '+k+': '+'detalhe do andamento das tarefas, '.repeat(45) }:{ r:'you', text:'Pergunta antiga '+k+': '+'como está o andamento geral, '.repeat(45) });
  cmdPaint(true);
  const pede=async(tx)=>{ const n=cmdMsgs().length; await cmdSay(tx); await until(()=>!CMD.busy && cmdMsgs().length>n+1, 40000); await sleep(600); return cmdMsgs().slice(n+1); };
  const desc=L=>L.map(m=>m.r+':'+(m.k||'')+(m.code?'='+m.code:'')+(m.text?' «'+String(m.text).slice(0,70)+'»':'')+(m.itens?' ['+m.itens.map(i=>i.code).join(',')+']':'')).join(' | ');
  lsSet('cmdmotor','plano'); // 1ª parte: o planejador de uma chamada (o caminho de reserva)
  let L=await pede('ola');
  await ok('"ola" recebe conversa, não cartão de tarefa', L.some(m=>m.r==='bot' && /Oi!/.test(m.text||'')) && !L.some(m=>['tarefa','status','porque','provas'].includes(m.k)), desc(L));
  L=await pede('o que diz aquela issue de entrar com a conta do google?');
  await ok('issue achada por pedaço da DESCRIÇÃO (busca do app → planejador → cartão)', L.some(m=>m.k==='issdet' && m.code==='LW-302'), desc(L));
  await sleep(500); await R('SHOT comando-issue');
  L=await pede('detalha a issue do carrinho');
  await ok('alvo descritivo ("carrinho demorando") vira a issue certa', L.some(m=>m.k==='issdet' && m.code==='LW-305'), desc(L));
  L=await pede('mostra o ajuste do rodapé');
  await ok('várias parecidas → pergunta qual, com as candidatas', L.some(m=>m.k==='issqual' && (m.itens||[]).length>=2), desc(L));
  L=await pede('procura a issue da banana');
  await ok('nada parecido → diz o que procurou', L.some(m=>/Procurei/.test(m.text||'')), desc(L));
  await R('SHOT comando-final');
  // ---------------- AGENTE: o caminho padrão. IA falsa, mas ponte, ferramentas, cartões e confirmação são os de verdade
  lsSet('cmdmotor','');
  const fala=L=>{ const m=L.filter(x=>x.r==='bot' && x.k==='md').pop(); return m?String(m.text||''):''; };
  L=await pede('ola');
  await ok('agente: conversa simples responde', /Oi! Tudo certo/.test(fala(L)), desc(L));
  L=await pede('o que diz a issue do google?');
  await ok('agente: ferramenta "ver issue" acha por descrição, devolve o conteúdo e desenha o cartão', /LIDO: Issue LW-302/.test(fala(L)) && /Google e da Apple/.test(fala(L)) && L.some(m=>m.k==='issdet' && m.code==='LW-302'), desc(L)+' · '+fala(L).slice(0,120));
  L=await pede('busca o carrinho');
  await ok('agente: ferramenta "buscar" devolve a issue certa em primeiro', /ACHEI: \[issue\] LW-305/.test(fala(L)), fala(L).slice(0,140));
  L=await pede('como estão as tarefas?');
  await ok('agente: "ver geral" devolve as 42 tarefas em texto, sem encher o chat de cartão', /GERAL: /.test(fala(L)) && (fala(L).match(/rascunho|Rascunho/g)||[]).length>=20 && !L.some(m=>m.k==='status'), 'linhas='+fala(L).split('\n').length+' · '+desc(L).slice(0,120));
  L=await pede('faz em dois passos');
  await ok('agente: dois passos na mesma resposta (buscar → ver)', /A: \[issue\] LW-301/.test(fala(L)) && /B: Issue LW-301/.test(fala(L)), fala(L).slice(0,200));
  L=await pede('ação desconhecida');
  await ok('agente: ação que não existe volta como erro pro agente, sem executar nada', /RES: Ação desconhecida/.test(fala(L)), fala(L).slice(0,120));
  L=await pede('anota isso na memória');
  await ok('agente: anota na memória do projeto (grava de verdade) e lê de volta pelo assunto', /ANOTEI: .*Anotei na memória/.test(fala(L)) && /LI: .*PR passa por homol/.test(fala(L)) && /Todo PR vai pra homol/.test(fala(L)), fala(L).slice(0,260));
  { let n=[]; try{ n=((await invoke('memory_list',{ repo:cmdRepo(), withBody:true }))||{}).notes||[]; }catch(_){ } await ok('agente: a nota está na memória do projeto, como regra', n.some(x=>x.title==='PR passa por homol' && x.type==='regra'), n.map(x=>x.title+'/'+x.type).join(', ')); }
  L=await pede('quais skills?');
  await ok('agente: "ver skills" responde (lista ou biblioteca vazia)', /SKILLS: (.*Skills \(|.*Nenhuma skill)/.test(fala(L)), fala(L).slice(0,140));
  L=await pede('usa um nome errado');
  await ok('agente: nome de ação errado volta ensinando o certo', /NADA foi feito/.test(fala(L)) && /anotar_memoria/.test(fala(L)), fala(L).slice(0,160));
  L=await pede('olha a página de pedidos');
  await ok('agente: olhar página sem ambiente disponível devolve o motivo, sem travar', /OLHEI: Não consegui subir o ambiente/.test(fala(L)), fala(L).slice(0,200));
  { let e1=''; try{ await invoke('comando_pagina_foto',{ taskId:'t2', url:'https://example.com/' }); }catch(e){ e1=String((e&&e.message)||e); }
    await ok('foto de página: recusa endereço que não é local', /local/.test(e1), e1.slice(0,90));
    let f=null, e2=''; const t0=Date.now(); try{ f=await invoke('comando_pagina_foto',{ taskId:'t2', url:'http://127.0.0.1:4191/pedidos.html' }); }catch(e){ e2=String((e&&e.message)||e); }
    await ok('foto de página: fotografa e lê uma página local de verdade, sem janela', !!(f && /\.png$/.test(f.png) && /\.html$/.test(f.html)), f?('em '+Math.round((Date.now()-t0)/1000)+' s com '+f.navegador):e2.slice(0,160));
    if(f) await R('FOTO '+f.png+' '+f.html); }
  // confirmação: recusa DIGITANDO "não" (é o mesmo caminho da voz)
  { const n=cmdMsgs().length; const pr=cmdSay('encerra a t1'); const card=await until(()=>cmdMsgs().slice(n).find(m=>m.k==='plano' && m.agente && !m.done), 20000);
    await ok('agente: ação sem volta mostra o cartão e ESPERA', !!card && !taskEncerrada(T('t1')), card?'cartão na tela':'sem cartão');
    await R('SHOT agente-confirma'); await cmdSay('não'); await pr; await until(()=>!CMD.busy, 20000); await sleep(500);
    await ok('agente: "não" digitado recusa — nada é encerrado e o agente fica sabendo', /RECUSOU/.test(fala(cmdMsgs().slice(n))) && !taskEncerrada(T('t1')), fala(cmdMsgs().slice(n)).slice(0,120)); }
  // confirmação: aceita clicando
  { const n=cmdMsgs().length; const pr=cmdSay('encerra a t1'); const card=await until(()=>cmdMsgs().slice(n).find(m=>m.k==='plano' && m.agente && !m.done), 20000);
    const b=card && await until(()=>document.querySelector(`[data-cmdplano="${cmdMsgs().indexOf(card)}"][data-ok="1"]`), 5000); if(b) b.click(); await pr; await until(()=>!CMD.busy, 40000); await sleep(800);
    await ok('agente: "Sim" no cartão executa de verdade e o resultado volta pro agente', /RES: A pessoa confirmou/.test(fala(cmdMsgs().slice(n))) && (!T('t1') || taskEncerrada(T('t1'))), fala(cmdMsgs().slice(n)).slice(0,160)+' · t1='+(T('t1')?T('t1').status:'sumiu')); }
  // ferramentas que não sobem: não aceita a resposta inventada, cai no planejador
  L=await pede('falha mcp');
  await ok('agente: servidor de ferramentas falhou → resposta inventada é descartada e o planejador atende', !/fingindo/.test(desc(L)+fala(L)) && L.some(m=>m.r==='bot'), desc(L));
  await ok('agente: guardou a sessão pra lembrar da conversa', lsGet('cmdagsid:'+cmdRepo())==='fake-ag-1', lsGet('cmdagsid:'+cmdRepo()));
  await R('SHOT agente-final');
  // áudio: o que este WebView oferece (não liga o microfone aqui — pediria permissão na tela)
  let vozes=0; try{ vozes=speechSynthesis.getVoices().length; }catch(_){ }
  await R('VOZ reconhecimento='+(cmdVoiceApi()?'disponível':'INDISPONÍVEL')+' · síntese='+(window.speechSynthesis?'sim':'não')+' · vozes='+vozes+' · linha de estado='+(!!document.getElementById('cmdVozSt')));
  // abrir no próprio Starfork: o código que a tarefa editou (aba da tarefa, no arquivo) e a imagem entregue (aba Documento)
  const ref3=((cmdRefs().find(r=>r.id==='t3'))||{}).ref||'t3';
  { const n=cmdMsgs().length; cmdSay('abre o código da '+ref3); await until(()=>!CMD.busy && /ABRI: /.test(fala(cmdMsgs().slice(n))), 40000); await sleep(1500);
    const tab=TABS.find(x=>x.id==='task:t3'), tx=fala(cmdMsgs().slice(n));
    await ok('abrir código: o agente abre o arquivo mais alterado na aba da tarefa', !!tab && tab.path==='src/frete.ts' && activeTab==='task:t3' && /Abri src\/frete\.ts/.test(tx) && /versao\.ts/.test(tx), tx.slice(0,170)+' · aba='+(tab?tab.path:'não abriu')+' · ativa='+activeTab);
    const visto=await until(()=>typeof fwPath!=='undefined' && fwPath==='src/frete.ts' && /startsWith/.test(String(fwContent||'')+document.body.innerText), 12000);
    await ok('abrir código: o arquivo editado aparece na tela da tarefa', !!visto, 'fwPath='+(typeof fwPath!=='undefined'?fwPath:'?')); await sleep(400); await R('SHOT abrir-codigo'); await sleep(900);
    openTab('comando'); await until(()=>document.getElementById('cmdQ'), 15000); await sleep(500); }
  { const n=cmdMsgs().length; cmdSay('abre a imagem da '+ref3); await until(()=>!CMD.busy && /ABRI: /.test(fala(cmdMsgs().slice(n))), 40000); await sleep(1500);
    const tab=TABS.find(x=>x.kind==='doc' && x.taskId==='t3' && x.ref==='art:proof-1.png'), tx=fala(cmdMsgs().slice(n));
    await ok('abrir imagem: o agente abre a imagem entregue numa aba do Starfork', !!tab && /Abri proof-1\.png \(imagem\)/.test(tx), tx.slice(0,170)+' · aba='+(tab?tab.id:'não abriu'));
    const img=await until(()=>[...document.querySelectorAll('.cvdoc img, .cvpb img')].find(i=>i.naturalWidth>0), 12000);
    await ok('abrir imagem: a imagem carrega dentro do app, sem aviso de erro', !!img && !document.querySelector('.toast.warn, .toast.err, .toast.bad'), (img?img.naturalWidth+'px':'sem <img> carregada')+' · avisos='+[...document.querySelectorAll('.toast')].map(t=>t.textContent.slice(0,50)).join(' | ')); await sleep(400); await R('SHOT abrir-imagem'); await sleep(900);
    openTab('comando'); await until(()=>document.getElementById('cmdQ'), 15000); await sleep(500); }
  // voz Ultron: sem chave cadastrada, pede a chave e, se a pessoa dispensar, fala com o efeito sobre a voz do macOS
  { const orig=cmdVoiceListen, antes=lsGet('cmdvozfx')||'natural'; cmdVoiceListen=()=>{}; CMDV.on=true; CMDV.fxFalhou=false; CMDV.neuralAte=0; cmdVozPaint();
    try{ const sel=$id('cmdVozFx'); sel.value='ultron'; sel.dispatchEvent(new Event('change'));
      const folha=await until(()=>document.querySelector('.sfsheet [data-sh-in][type=password]'), 6000), tx=(document.querySelector('.sfsheet')||{}).textContent||'';
      await ok('voz Ultron: escolher sem chave pede a chave e avisa que o texto sai da máquina', !!folha && /passa a ir pra Microsoft/.test(tx), tx.slice(0,160)); await R('SHOT voz-ultron-chave'); await sleep(900);
      const no=document.querySelector('.sfsheet [data-sh-no]'); if(no) no.click();
      const tocou=await until(()=>!!CMDV.src, 12000), b=tocou&&CMDV.src.buffer.getChannelData(0); let pico=0; if(b) for(const v of b) pico=Math.max(pico, Math.abs(v));
      await ok('voz Ultron: sem chave, o efeito toca sobre a voz do macOS', !!tocou && Math.abs(pico-0.9)<0.01 && Math.abs(CMDV.src.playbackRate.value-0.84)<0.01 && !document.querySelector('.toast.warn'), 'pico='+pico.toFixed(3)+' · escolha='+lsGet('cmdvozfx'));
      await ok('voz Ultron: o seletor fica em Ultron e oferece trocar a chave', sel.value==='ultron' && !!sel.querySelector('option[value="ultron-chave"]'), sel.value);
      let erro=''; try{ await invokeQuiet('comando_fala_neural',{ texto:'teste' }); }catch(e){ erro=String((e&&e.message)||e); }
      await ok('voz Ultron: sem chave nada vai pra internet', /FALA_SEM_CHAVE/.test(erro), erro);
    }finally{ cmdVozCala(); CMDV.on=false; CMDV.speaking=false; CMDV.neuralAte=0; lsSet('cmdvozfx', antes); cmdVoiceListen=orig; cmdVozPaint(); cmdVoicePaint(); } }
  // voz tratada: o app grava a fala com a voz do macOS, decodifica e toca pela cadeia de filtros (sem ligar o microfone)
  { let wav=''; try{ wav=await invokeQuiet('comando_fala',{ texto:'Teste da voz tratada.', voz:'', ritmo:190 }); }catch(e){ wav='ERRO '+String((e&&e.message)||e); }
    await ok('voz tratada: o app grava a fala do macOS em WAV', /^UklGR/.test(wav) && wav.length>20000, String(wav).slice(0,40)+' · '+String(wav).length);
    CMDV.on=true; CMDV.fxFalhou=false; const antes=CMDV.falaSeq||0; let listen=0; const orig=cmdVoiceListen; cmdVoiceListen=(x)=>{ if(x) listen++; };
    try{ cmdSpeak('Teste da voz tratada.'); const tocou=await until(()=>!!CMDV.src, 8000); const st=CMDV.ctx?CMDV.ctx.state:'sem contexto'; const dur=CMDV.src&&CMDV.src.buffer?CMDV.src.buffer.duration:0;
      await ok('voz tratada: decodifica e começa a tocar pelos filtros', !!tocou && dur>0.5 && !CMDV.fxFalhou, 'contexto='+st+' · duração='+dur+' · falhou='+!!CMDV.fxFalhou);
      const acabou=await until(()=>!CMDV.speaking, 9000);
      await ok('voz tratada: ao terminar de falar volta a ouvir', st!=='running' || (!!acabou && listen>0), 'contexto='+st+' · acabou='+!!acabou+' · voltou a ouvir='+listen);
      cmdSpeak('Outra frase mais comprida para dar tempo de interromper no meio da fala.'); await until(()=>!!CMDV.src, 8000); cmdVozCala();
      await ok('voz tratada: calar interrompe na hora', !CMDV.src && (CMDV.falaSeq||0)>antes); }
    finally{ cmdVoiceListen=orig; CMDV.on=false; CMDV.speaking=false; cmdVozCala(); } }
  // NÚCLEO DA VOZ: com a voz ligada aparece o anel; ele segue quem está com a palavra e desenha o áudio real da fala
  { const hud=()=>document.getElementById('cmdHud'), tinta=()=>{ const cv=document.getElementById('cmdHudCv'); try{ const d=cv.getContext('2d').getImageData(0,0,cv.width,cv.height).data; let n=0; for(let i=3;i<d.length;i+=4) if(d[i]>40) n++; return n; }catch(_){ return -1; } };
    await sleep(300); // a voz foi desligada no bloco acima SEM repintar: o núcleo tem que se acertar sozinho no quadro seguinte
    if(document.hidden) cmdHudPaint(); // janela de teste coberta: o quadro de animação não roda, quem acerta é a próxima pintura
    await ok('núcleo: com a voz desligada não aparece nem anima', hud() && hud().hidden && !CMDH.raf, 'hidden='+(hud()&&hud().hidden)+' raf='+CMDH.raf);
    const orig=cmdVoiceListen; cmdVoiceListen=()=>{}; CMDV.on=true; CMDV.fxFalhou=false;
    try{
      const frase='Três tarefas abertas: a do frete está rodando, a do login espera a sua resposta e a da versão está pronta para aprovar.';
      cmdSpeak(frase); await until(()=>!!CMDV.src, 8000); await sleep(700);
      let pico=0; try{ const f=new Uint8Array(CMDV.analisa.frequencyBinCount); for(let k=0;k<12 && pico<20;k++){ CMDV.analisa.getByteFrequencyData(f); pico=Math.max(pico, ...f); await sleep(80); } }catch(_){ }
      const rodando=CMDV.ctx && CMDV.ctx.state==='running';
      await ok('núcleo: falando — aparece, mostra a frase e o anel está desenhado', !hud().hidden && hud().dataset.estado==='falando' && document.getElementById('cmdHudL').textContent===frase && tinta()>300, 'estado='+hud().dataset.estado+' · tinta='+tinta()+' · linha='+document.getElementById('cmdHudL').textContent.slice(0,40));
      await ok('núcleo: as barras leem o áudio REAL da fala (analisador)', !rodando || pico>20, 'contexto='+(CMDV.ctx&&CMDV.ctx.state)+' · pico='+pico);
      await ok('núcleo: no modo voz as sugestões saem da frente', getComputedStyle(document.querySelector('.cmdchips')).display==='none');
      await sleep(300); await R('SHOT hud-falando'); await sleep(500); cmdVozCala(); CMDV.speaking=false;
      CMDV.live=true; cmdHudOuve('abre o código da tarefa do frete'); await sleep(300);
      await ok('núcleo: ouvindo — o que foi entendido aparece ao vivo', hud().dataset.estado==='ouvindo' && /abre o código/.test(document.getElementById('cmdHudL').textContent) && CMDH.energia>0.05, 'estado='+hud().dataset.estado+' · energia='+CMDH.energia);
      await sleep(200); await R('SHOT hud-ouvindo'); await sleep(500);
      CMDV.live=false; CMD.busy=true; const m0=CMDAG.msg; CMDAG.msg={ agora:'procurando “frete”…', acts:[] }; cmdHudPaint(); await sleep(300);
      await ok('núcleo: trabalhando — diz o que o agente faz agora', hud().dataset.estado==='pensando' && /procurando/.test(document.getElementById('cmdHudL').textContent), 'estado='+hud().dataset.estado);
      await sleep(200); await R('SHOT hud-trabalhando'); await sleep(500); CMD.busy=false; CMDAG.msg=m0;
    } finally { cmdVoiceListen=orig; CMDV.on=false; CMDV.live=false; CMDV.speaking=false; CMD.busy=false; cmdVozCala(); cmdVoicePaint(); }
    await sleep(200); await ok('núcleo: desligou a voz, some e para de animar', hud().hidden && !CMDH.raf && getComputedStyle(document.querySelector('.cmdchips')).display!=='none', 'hidden='+hud().hidden+' raf='+CMDH.raf); }
  // enquanto o agente trabalha aparece UMA bolha de andamento, não duas (26/11)
  { const ms=cmdMsgs(), m={ r:'bot', k:'agente', ag:true, state:'wait', text:'', agora:'pensando…', acts:[] }; ms.push(m); CMD.busy=true; cmdPaint(true); await sleep(150);
    const n=document.querySelectorAll('#cmdLog .pltyping').length; ms.splice(ms.indexOf(m),1); cmdPaint(true); await sleep(100); const n2=document.querySelectorAll('#cmdLog .pltyping').length; CMD.busy=false; cmdPaint(true);
    await ok('agente: uma bolha de "pensando…" só enquanto trabalha (e a genérica continua pro planejador)', n===1 && n2===1, 'com agente='+n+' · sem agente='+n2); }
  // "me manda o link": o endereço volta ESCRITO pro agente (26/11: voltava só "[Comando mostrou: link]")
  { const t=cmdTasks().find(x=>cmdLinks(x).length), esperado=t?cmdLinks(t)[0][1]:'', r=t?cmdAgMsgTx({ k:'link', id:t.id }):'sem tarefa com link na fixture';
    await ok('agente: o resultado de "links" leva o endereço por escrito', !!esperado && String(r).includes(esperado) && /Links de /.test(r) && !/\[Comando mostrou/.test(r), String(r).slice(0,160));
    const h=cmdMd('[PR #12](https://example.com/org/repo/pull/12)'); await ok('agente: link escrito na resposta vira link clicável', /data-exthref="https:\/\/example\.com\/org\/repo\/pull\/12"/.test(h), h.slice(0,140)); }
  // código que não está aberto NUNCA vira outra tarefa parecida (26/11: "PR da 1260" virou cartão da FND-1256)
  { const n0=cmdMsgs().length, r=await cmdAgFerramenta({ tool:'agir', args:{ acao:'abrir_pr', tarefas:['T999'], alvo:'homol' } });
    await ok('agente: código inexistente não é trocado por tarefa parecida, e não mostra cartão', /NADA foi feito/.test(r) && /T999/.test(r) && cmdMsgs().length===n0 && !CMDAG.espera, String(r).slice(0,140));
    // encerrada própria do teste: as da fixture têm id t1,t2… que colide com as referências T1,T2 das abertas
    const enc={ id:'zz-900', title:'Tarefa encerrada de teste', status:'merged', flag:'closed' }; state.tasks.push(enc); let r2; try{ r2=await cmdAgFerramenta({ tool:'agir', args:{ acao:'abrir_pr', tarefas:['zz-900'], alvo:'homol' } }); } finally { state.tasks.splice(state.tasks.indexOf(enc),1); }
    await ok('agente: tarefa encerrada → diz que está encerrada, sem cartão', /já está encerrada/.test(r2) && cmdMsgs().length===n0 && !CMDAG.espera, String(r2).slice(0,160)); }
  // VARREDURA: tudo o que a ferramenta "ver" devolve tem CONTEÚDO — nunca um "[Comando mostrou: …]" vazio, nunca "carregando"
  { const r3=(cmdRefs().find(r=>r.id==='t3')||cmdRefs()[2]||{}).ref, n0=cmdMsgs().length; const ruins=[];
    for(const o of Object.keys(CMD_AG_VER)){ const precisa=['tarefa','plano','provas','arquivos','pr_ci','porque_parou','o_que_foi_feito','links'].includes(o);
      const args=o==='issue'?{ o_que:o, alvo:'LW-302' }:o==='epico'?{ o_que:o, alvo:'x' }:precisa?{ o_que:o, alvo:r3 }:{ o_que:o, periodo:'hoje' };
      let r=''; try{ r=String(await Promise.race([cmdAgFerramenta({ tool:'ver', args }), new Promise(x=>setTimeout(()=>x('DEMOROU mais de 40 s'), 40000))])); }catch(e){ r='EXCEÇÃO '+e; }
      await R('VER '+o+' → '+r.replace(/\n/g,' ⏎ ').slice(0,260));
      if(/\[Comando mostrou|carregando|lendo o que|^Feito \(sem mensagem\)|^DEMOROU|^EXCEÇÃO|undefined|\[object/i.test(r) || r.trim().length<8) ruins.push(o); }
    await ok('agente: as '+Object.keys(CMD_AG_VER).length+' leituras da ferramenta "ver" devolvem conteúdo de verdade', !ruins.length, 'sem conteúdo: '+(ruins.join(', ')||'nenhuma'));
    await ok('agente: ler sem "mostrar" não enche o chat de cartão', cmdMsgs().length===n0, 'msgs '+n0+'→'+cmdMsgs().length); CMD.sel=null; CMD.view=''; cmdPaint(true); }
  // PR DE BRANCH pra outro destino numa tarefa ENCERRADA (26/11: "abre o PR da 1260 pra homol também")
  { const enc={ id:'zz-901', title:'Seletor de pesquisas à esquerda', status:'merged', flag:'closed', branch:'fix/zz-901-ajuste' }; const poe=()=>{ if(!state.tasks.includes(enc)) state.tasks.push(enc); }; poe(); const eraOn=CMDAG.on; CMDAG.on=true; const vigia=setInterval(poe, 50); // o refresh do app troca a lista: a tarefa de teste volta
    try{
      const pr=cmdAgFerramenta({ tool:'agir', args:{ acao:'pr_de_branch', tarefas:['zz-901'], alvo:'homol' } });
      const card=await until(()=>CMDAG.espera && !CMDAG.espera.done, 8000); await sleep(200);
      const el=[...document.querySelectorAll('#cmdLog .cmdmsg.bot')].pop(), tx=el?el.textContent:'';
      await ok('pr de branch: tarefa encerrada mostra o cartão certo e espera o sim', !!card && /Abrir um PR da branch pra homol/.test(tx) && /da branch fix\/zz-901-ajuste/.test(tx) && /zz-901|Seletor de pesquisas/.test(tx), tx.replace(/\s+/g,' ').slice(0,160));
      await R('SHOT pr-de-branch'); await sleep(400); cmdAgDecide('não'); const r=await pr;
      await ok('pr de branch: "não" cancela e nada é aberto', /RECUSOU/.test(r), String(r).slice(0,100));
      poe(); const pr2=cmdAgFerramenta({ tool:'agir', args:{ acao:'pr_de_branch', tarefas:['zz-901'], alvo:'homol', texto:'fix/zz-901-ajuste' } }); await until(()=>CMDAG.espera && !CMDAG.espera.done, 8000); await sleep(200); cmdAgDecide('sim'); const r2=String(await Promise.race([pr2, new Promise(x=>setTimeout(()=>x('DEMOROU'), 90000))]));
      await ok('pr de branch: "sim" chama o GitHub e o resultado (PR ou o motivo) volta pro agente', /confirmou/.test(r2) && /(PR aberto|Já existia um PR aberto) de fix\/zz-901-ajuste pra homol: http|Não abri o PR: /.test(r2), r2.slice(0,220));
      const r3=await cmdAgFerramenta({ tool:'agir', args:{ acao:'pr_de_branch', tarefas:['zz-901'] } });
      await ok('pr de branch: sem destino volta pra IA, sem cartão', /NADA foi feito/.test(r3) && /campo alvo/.test(r3) && !CMDAG.espera, String(r3).slice(0,120));
    } finally { clearInterval(vigia); CMDAG.on=eraOn; CMDAG.espera=null; { const i=state.tasks.indexOf(enc); if(i>=0) state.tasks.splice(i,1); } cmdPaint(true); } }
  // SUBIDA TRAVADA: o claude fica mudo antes de começar → o app mata em poucos segundos e sobe de novo, sem a pessoa fazer nada
  { const n0=cmdMsgs().length, t0=Date.now(); await cmdSay('trava na subida'); await until(()=>!CMD.busy && cmdMsgs().slice(n0).some(m=>m.r==='bot' && /SUBIU-DE-NOVO/.test(m.text||'')), 60000); const s=Math.round((Date.now()-t0)/1000);
    const tx=(cmdMsgs().slice(n0).find(m=>m.r==='bot' && /SUBIU-DE-NOVO/.test(m.text||''))||{}).text||cmdMsgs().slice(n0).map(m=>m.text||m.k).join(' | ');
    await ok('IA que trava na subida: o app sobe de novo sozinho e a resposta chega (sem esperar minutos)', /SUBIU-DE-NOVO/.test(tx) && s<40, s+' s · '+String(tx).slice(0,80)); }
  // ═══ HISTÓRICO, COPIAR, MEMÓRIA E PROJETO (02/12, uso real: Comando travando com conversa longa; "esqueceu" ao trocar de projeto; tarefa no projeto errado)
  { const ms=cmdMsgs(), n0=ms.length; for(let i=0;i<140;i++) ms.push(i%2?{ r:'bot', k:'md', text:'resposta de teste número '+i }:{ r:'you', text:'pergunta de teste número '+i }); CMD.mostra=0; const t0=performance.now(); cmdPaint(true); const ms1=performance.now()-t0; await sleep(150);
    const log=document.getElementById('cmdLog'), conta=()=>log.querySelectorAll('.cmdmsg.you, .cmdmsg.bot').length, c1=conta(), mais=log.querySelector('[data-cmdmais]');
    await ok('histórico: a tela desenha só as últimas 50 mensagens e oferece ver as anteriores', c1===50 && !!mais && /guardadas/.test(mais.textContent), 'na tela='+c1+' · guardadas='+ms.length+' · botão='+(mais?mais.textContent:'não tem')+' · pintou em '+Math.round(ms1)+' ms');
    mais.click(); await sleep(150); await ok('histórico: "ver anteriores" mostra mais 50, sem perder nada', conta()===100 && ms.length===n0+140, 'na tela='+conta());
    // copiar: toda mensagem tem o botão; o texto copiado é o da mensagem
    let copiado=null; try{ Object.defineProperty(navigator, 'clipboard', { configurable:true, value:{ writeText:(t)=>{ copiado=t; return Promise.resolve(); } } }); }catch(_){ }
    const bolhas=[...log.querySelectorAll('.cmdmsg.you, .cmdmsg.bot')], ultBot=bolhas[bolhas.length-1], ultVc=bolhas[bolhas.length-2];
    ultBot.querySelector('.cmdcp').click(); const cpBot=copiado; ultVc.querySelector('.cmdcp').click(); const cpVc=copiado;
    await ok('copiar: cada mensagem tem o botão e copia o texto dela', bolhas.every(b=>b.querySelector('.cmdcp')) && cpBot==='resposta de teste número 139' && cpVc==='pergunta de teste número 138', 'bot="'+cpBot+'" você="'+cpVc+'"');
    ms.splice(n0); CMD.mostra=0; cmdPaint(true); await sleep(200); await R('SHOT comando-copiar'); await sleep(400);
    // memória: UMA sessão pra conversa (não por projeto), e o que ficou sem resposta volta pro agente
    await ok('memória: a sessão do agente é uma só, qualquer que seja o projeto aberto', cmdAgSidKey()==='cmdagsid' && !/repo|\//.test(cmdAgSidKey()), cmdAgSidKey());
    { const m0=ms.length; ms.push({ r:'bot', k:'md', ag:true, text:'resposta completa anterior' }, { r:'you', text:'a tarefa foi criada no repo errado, o certo é o loja-api' }, { r:'sys', text:'interrompido quando o app fechou — peça de novo' }, { r:'you', text:'pode abrir no repo correto?' });
      const N=cmdAgNovidades().join(' ¦ '); ms.splice(m0);
      await ok('memória: mensagem que ficou sem resposta (app fechou no meio) volta pro agente', /ficou sem resposta\): a tarefa foi criada no repo errado/.test(N) && /interrompido quando o app fechou/.test(N) && !/resposta completa anterior/.test(N) && !/pode abrir no repo correto/.test(N), N.slice(0,220)); }
    { const turno=cmdAgenteTurno({ pedido:'x', proj:'loja-web', projetos:['loja-web','loja-api'] }); await ok('projeto: o agente recebe quais projetos existem', /projetos nesta máquina: loja-web, loja-api/.test(turno)); }
    // projeto: o cartão diz em qual projeto a tarefa vai nascer; projeto que não existe volta pra IA sem cartão
    { const eraOn=CMDAG.on; CMDAG.on=true; try{ const args={ acao:'criar_demanda', titulo:'Selo de frete grátis no carrinho', texto:'Mostrar o selo de frete grátis no carrinho quando o pedido passa de 200 reais.', requisitos:['selo aparece acima de 200','some abaixo de 200','tem teste'] };
        const pr=cmdAgFerramenta({ tool:'agir', args }); await until(()=>CMDAG.espera && !CMDAG.espera.done, 8000); await sleep(200); const card=[...document.querySelectorAll('#cmdLog .cmdmsg.bot')].pop().textContent.replace(/\s+/g,' ');
        await ok('projeto: o cartão de criar tarefa diz em qual projeto ela vai nascer', new RegExp('no projeto '+pathBase(cmdRepo())).test(card), card.slice(0,150)); await R('SHOT projeto-no-cartao'); await sleep(300); cmdAgDecide('não'); await pr;
        const n1=cmdMsgs().length, r=await cmdAgFerramenta({ tool:'agir', args:Object.assign({}, args, { projeto:'projeto-que-nao-existe' }) });
        await ok('projeto: projeto que não existe volta pra IA com a lista, sem cartão', /NADA foi feito/.test(r) && /não existe projeto/.test(r) && /Projetos: /.test(r) && cmdMsgs().length===n1 && !CMDAG.espera, r.slice(0,150));
        const r2=await cmdAgFerramenta({ tool:'agir', args:{ acao:'parar', tarefas:[(cmdRefs()[3]||{}).ref], projeto:'repo' } });
        await ok('projeto: o campo projeto só vale pra criar tarefa', /NADA foi feito/.test(r2) && /só vale em criar_demanda/.test(r2), r2.slice(0,110));
      } finally { CMDAG.on=eraOn; CMDAG.espera=null; cmdPaint(true); } } }
  // ═══ ANEXOS no chat do Comando (02/12): clipe, colar e arrastar; o agente recebe o arquivo na pasta dele; tarefa nova nasce com o anexo
  { const q=document.getElementById('cmdQ'), pendEl=()=>document.getElementById('cmdPend');
    await ok('anexos: o chat tem o clipe e a fila de anexos', !!document.getElementById('cmdAtt') && !!pendEl() && getComputedStyle(pendEl()).display==='none');
    // um PNG de verdade (1×1 vermelho) e um texto, "colados" pelo mesmo evento do ⌘V
    const b64='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==', bin=atob(b64), u8=new Uint8Array(bin.length); for(let i=0;i<bin.length;i++) u8[i]=bin.charCodeAt(i);
    const png=new File([u8], 'print-do-bug.png', { type:'image/png' }), txt=new File(['erro: frete nulo na linha 42 do calculo'], 'log-do-frete.txt', { type:'text/plain' });
    const cola=async(files)=>{ const dt=new DataTransfer(); files.forEach(f=>dt.items.add(f)); const n0=CMD.pend.length; q.onpaste({ clipboardData:dt, preventDefault(){ } }); await until(()=>CMD.pend.length>=n0+files.length, 15000); };
    await cola([png]); await sleep(200);
    await ok('anexos: colar um print põe ele na fila, com miniatura', CMD.pend.length===1 && CMD.pend[0].kind==='image' && !!pendEl().querySelector('.attchip img') && getComputedStyle(pendEl()).display!=='none', 'fila='+CMD.pend.length+' · '+(CMD.pend[0]&&CMD.pend[0].name));
    await cola([png]); await sleep(200); await ok('anexos: o mesmo arquivo de novo não entra duas vezes', CMD.pend.length===1, 'fila='+CMD.pend.length);
    // arrastar um texto (mesmo caminho do drop)
    { const dt=new DataTransfer(); dt.items.add(txt); q.ondrop({ dataTransfer:dt, preventDefault(){ } }); await until(()=>CMD.pend.length===2, 15000); }
    await ok('anexos: arrastar um arquivo de texto entra na fila com o conteúdo', CMD.pend.length===2 && CMD.pend[1].kind==='text' && /frete nulo/.test(CMD.pend[1].text||''), 'fila='+CMD.pend.length);
    // remover pelo ✕ e pôr de volta
    pendEl().querySelectorAll('[data-attrm]')[1].click(); await sleep(150); const semTxt=CMD.pend.length===1; { const dt=new DataTransfer(); dt.items.add(txt); q.ondrop({ dataTransfer:dt, preventDefault(){ } }); await until(()=>CMD.pend.length===2, 15000); }
    await ok('anexos: o ✕ tira da fila', semTxt && CMD.pend.length===2);
    await sleep(300); await R('SHOT anexos-fila'); await sleep(500);
    // ocupado: enviar não apaga o texto nem os anexos
    q.value='texto que não pode sumir'; CMD.busy=true; document.getElementById('cmdForm').requestSubmit(); await sleep(200);
    await ok('anexos: com a IA ocupada, enviar NÃO apaga o texto nem os anexos', q.value==='texto que não pode sumir' && CMD.pend.length===2, 'texto="'+q.value+'" fila='+CMD.pend.length); CMD.busy=false;
    // enviar de verdade: a mensagem aparece com os anexos, a fila esvazia, o agente recebe o bloco e o arquivo está na pasta dele
    q.value='o que tem nesse print?'; const n0=cmdMsgs().length; document.getElementById('cmdForm').requestSubmit();
    await until(()=>cmdMsgs().length>n0 && !CMD.busy && cmdMsgs().slice(n0).some(m=>m.r==='bot' && /VI-ANEXO/.test(m.text||'')), 40000); await sleep(300);
    const eu=cmdMsgs().slice(n0).find(m=>m.r==='you'), resp=(cmdMsgs().slice(n0).find(m=>m.r==='bot' && /VI-ANEXO/.test(m.text||''))||{}).text||'';
    const bolha=[...document.querySelectorAll('#cmdLog .cmdmsg.you')].pop();
    await ok('anexos: a mensagem enviada mostra os anexos e a fila esvazia', !!eu && (eu.atts||[]).length===2 && CMD.pend.length===0 && getComputedStyle(pendEl()).display==='none' && !!bolha && bolha.querySelectorAll('.attchip').length===2 && q.value==='', 'atts='+(eu&&(eu.atts||[]).length)+' fila='+CMD.pend.length);
    await ok('anexos: o agente recebe a imagem NA PASTA DELE (arquivo existe, com os bytes) e o texto inteiro no pedido', /anexos\/print-do-bug[^ ]*\.png existe=true bytes=\d\d/.test(resp) && /TEXTO=erro: frete nulo na linha 42/.test(resp) && /pedido=o que tem nesse print\?/.test(resp), resp.slice(0,230));
    await sleep(200); await R('SHOT anexos-enviado'); await sleep(500);
    // só anexo, sem texto: também envia
    await cola([new File([u8], 'outro-print.png', { type:'image/png' })]); const n1=cmdMsgs().length; q.value=''; document.getElementById('cmdForm').requestSubmit();
    await until(()=>cmdMsgs().length>n1 && !CMD.busy && cmdMsgs().slice(n1).some(m=>m.r==='bot' && /VI-ANEXO/.test(m.text||'')), 40000);
    await ok('anexos: mandar só o anexo, sem escrever nada, também vai', (cmdMsgs().slice(n1).find(m=>m.r==='you')||{}).text==='Veja o anexo.' && cmdMsgs().slice(n1).some(m=>/outro-print/.test(m.text||'')), JSON.stringify((cmdMsgs().slice(n1).find(m=>m.r==='you')||{}).text));
    // conversa salva: leve (sem a miniatura), e o que está em memória continua com ela
    cmdSalvar(); await sleep(700); const salvo=JSON.stringify(cmdAnexosLeves(cmdMsgs().slice(n0))), noDisco=lsGet('cmdchat')||''; /* só as mensagens deste bloco (o webview de teste guarda conversa de rodadas antigas) */
    { const limpo=salvo.replace(/VI-ANEXO[^"]*/g,''), iImg=limpo.indexOf('data:image'), iTx=limpo.indexOf('frete nulo na linha 42 do calculo');
      await ok('anexos: a conversa guardada não carrega a miniatura nem o texto do anexo', /print-do-bug/.test(salvo) && /print-do-bug/.test(noDisco) && iImg<0 && iTx<0, 'tamanho='+salvo.length+(iImg>=0?' · miniatura em: '+limpo.slice(Math.max(0,iImg-160),iImg+30):'')+(iTx>=0?' · texto em: '+limpo.slice(Math.max(0,iTx-200),iTx+40):'')); }
    // tarefa nova nasce com o anexo: o cartão diz, e depois do "sim" o arquivo está nas referências da tarefa
    { const eraOn=CMDAG.on; CMDAG.on=true; CMD.anexos={ itens:[CMD.anexos.itens.find(a=>a.kind==='text')||eu.atts.find(a=>a.kind==='text')], at:Date.now() };
      try{ const antes=new Set(state.tasks.map(t=>t.id));
        const pr=cmdAgFerramenta({ tool:'agir', args:{ acao:'criar_demanda', titulo:'Corrigir frete nulo no cálculo', texto:'O cálculo do frete devolve nulo na linha 42 quando o CEP não tem faixa. Corrigir e cobrir com teste.', requisitos:['CEP sem faixa devolve frete zero, não nulo','Teste cobre o caso do log anexado','Nenhum outro cálculo muda'] } });
        await until(()=>CMDAG.espera && !CMDAG.espera.done, 8000); await sleep(200); const card=[...document.querySelectorAll('#cmdLog .cmdmsg.bot')].pop().textContent.replace(/\s+/g,' ');
        await ok('anexos: o cartão de criar tarefa diz qual anexo vai junto', /com 1 anexo: log-do-frete/.test(card), card.slice(0,200)); await R('SHOT anexos-criar-tarefa'); await sleep(400);
        cmdAgDecide('sim'); const r=String(await Promise.race([pr, new Promise(x=>setTimeout(()=>x('DEMOROU'), 60000))])); await until(()=>state.tasks.some(t=>!antes.has(t.id)), 15000);
        const nomeAnexo=String(CMD.anexos.itens[0].path||'').split('/').pop(); const nova=state.tasks.find(t=>!antes.has(t.id)); let ref=''; if(nova){ for(const nome of [nomeAnexo]){ try{ const f=await invoke('read_file',{ taskId:nova.id, path:'.cardume/refs/'+nome }); ref=String((f&&f.content)||''); }catch(e){ ref='ERRO '+String((e&&e.message)||e).slice(0,80); } } }
        await ok('anexos: a tarefa criada nasce com o arquivo nas referências dela', !!nova && /frete nulo na linha 42/.test(ref), 'resultado='+r.slice(0,90)+' · ref='+ref.slice(0,60));
        // instruir com anexo: pede com_anexos; sem ele não leva; ação que não leva anexo avisa
        const alvo=cmdRefs().find(x=>x.id==='t9')||cmdRefs()[8], r2=await cmdAgFerramenta({ tool:'agir', args:{ acao:'instruir', tarefas:[alvo.ref], texto:'use este log pra reproduzir', com_anexos:true } });
        const relNaTarefa='.cardume/refs/'+String(CMD.anexos.itens[0].path||'').split('/').pop(); /* a cópia dentro da tarefa mantém o nome */ let noWt=''; try{ const f=await invoke('read_file',{ taskId:alvo.id, path:relNaTarefa }); noWt=String((f&&f.content)||''); }catch(e){ noWt='ERRO '+String((e&&e.message)||e).slice(0,80); }
        window.__e2eMexidas=new Set([nova&&nova.id, alvo.id]); // estas duas seguem mudando de estado sozinhas (a IA de mentira trabalha): a varredura não as conta
        await ok('anexos: instruir com com_anexos leva o arquivo pra dentro da tarefa', /Instrução enviada/.test(r2) && !!relNaTarefa && /frete nulo na linha 42/.test(noWt) && !/conteúdo integral|frete nulo/.test((cmdMsgs().filter(m=>m.k==='pergunta'&&m.id===alvo.id).pop()||{}).q||'x frete nulo') && /com 1 anexo: log-do-frete/.test((cmdMsgs().filter(m=>m.k==='pergunta'&&m.id===alvo.id).pop()||{}).q||''), r2.slice(0,90)+' · '+relNaTarefa+' · na tarefa='+noWt.slice(0,50));
        const r3=await cmdAgFerramenta({ tool:'agir', args:{ acao:'parar', tarefas:[alvo.ref], com_anexos:true } });
        await ok('anexos: ação que não leva anexo avisa em vez de ignorar', /NADA foi feito/.test(r3) && /não leva anexo/.test(r3), r3.slice(0,120));
        CMD.anexos={ itens:CMD.anexos.itens, at:Date.now()-16*60000 }; const r4=await cmdAgFerramenta({ tool:'agir', args:{ acao:'instruir', tarefas:[alvo.ref], texto:'de novo', com_anexos:true } });
        await ok('anexos: depois de 15 minutos o anexo antigo não vai junto sozinho', /NADA foi feito/.test(r4) && /não anexou nada/.test(r4), r4.slice(0,120));
      } finally { CMDAG.on=eraOn; CMDAG.espera=null; CMD.anexos=null; CMD.sel=null; cmdPaint(true); } } }
  // chamada torta de "agir" (caso real de 26/11): volta pra IA e a pessoa NÃO vê cartão de confirmação
  { const n0=cmdMsgs().length; const r=await cmdAgFerramenta({ tool:'agir', args:{ acao:'epico_acao', alvo:'' } });
    await ok('agente: ação sem os campos volta pra IA sem mostrar cartão', /NADA foi feito/.test(r) && cmdMsgs().length===n0 && !CMDAG.espera, String(r).slice(0,120)+' · msgs '+n0+'→'+cmdMsgs().length);
    const r2=await cmdAgFerramenta({ tool:'agir', args:{ acao:'epico_acao', alvo:'Épico que não existe', texto:'comecar' } });
    await ok('agente: épico inexistente volta pra IA sem mostrar cartão', /não existe épico/.test(r2) && cmdMsgs().length===n0 && !CMDAG.espera, String(r2).slice(0,120)); }
  // menu do "/": fecha ao apagar
  { const q=document.getElementById('cmdQ'), b=document.getElementById('cmdAc'); q.value='/'; q.setSelectionRange(1,1); q.dispatchEvent(new Event('input')); const aberto=getComputedStyle(b).display!=='none'; q.value=''; q.dispatchEvent(new Event('input'));
    await ok('menu do "/" abre e fecha', aberto && getComputedStyle(b).display==='none'); }
  await ok('sem barra de destino; o lado direito é das pendências (ou some quando a pessoa recolhe)', !document.getElementById('cmdAlvo') && (lsGet('cmdpainel')==='fechado' ? (document.getElementById('cmdSide')||{ hidden:true }).hidden!==false : !!document.querySelector('#cmdSide .pdpn')));
  // referência de tarefa sem código é DELA: a lista reordenar não muda quem é o "T7" (antes era a posição)
  { const antes=cmdRefs().map(r=>r.id+'='+r.ref).sort().join(','); state.tasks.reverse(); const depois=cmdRefs().map(r=>r.id+'='+r.ref).sort().join(','); state.tasks.reverse();
    await ok('referência de tarefa não muda quando a lista reordena', antes===depois && new Set(cmdRefs().map(r=>r.ref)).size===cmdRefs().length, cmdRefs().slice(0,3).map(r=>r.id+'='+r.ref).join(' ')); }
  // ═══ VARREDURA DO "AGIR" (26/11): TODA ação × 5 jeitos de chamar (sem campos, código que não existe, descrição que não
  // existe, tarefa encerrada, chamada boa). O que se cobra: resposta com conteúdo, nenhum cartão de confirmação em chamada
  // ruim, e NUNCA agir numa tarefa diferente da pedida. Todo cartão é respondido com "não" — nada destrutivo roda aqui.
  { const VER=new Set(Object.values(CMD_AG_VER)), ACS=Object.keys(CMD_ACOES).filter(a=>(!VER.has(a) || a==='plano' || a==='checks') && !['trocar_projeto','abertas','erros','perguntar_agente','tela'].includes(a));
    const enc={ id:'zz-902', title:'Tarefa de teste já integrada', status:'merged', flag:'closed', branch:'fix/zz-902-ajuste' }, poe=()=>{ if(!state.tasks.includes(enc)) state.tasks.push(enc); }; poe();
    const boa=cmdRefs().find(r=>r.id==='t7')||cmdRefs()[5], eraOn=CMDAG.on; CMDAG.on=true; let cartao='';
    const vigia=setInterval(()=>{ poe(); const m=CMDAG.espera; if(m && !m.done){ const els=[...document.querySelectorAll('#cmdLog .cmdmsg.bot')]; cartao=(els.length?els[els.length-1].textContent:'cartão').replace(/\s+/g,' ').slice(0,160); cmdAgDecide('não'); } }, 80);
    const sig=()=>JSON.stringify(state.tasks.filter(t=>t!==enc && !(window.__e2eMexidas&&window.__e2eMexidas.has(t.id))).map(t=>[t.id,t.status,t.flag||''])), NEG=/n[aã]o achei|NADA foi feito|Diga |encerrada|n[aã]o existe|n[aã]o est[aá]|N[aã]o consegui|[Qq]ual |n[aã]o conhe|nenhum|Nenhum|n[aã]o tem|precisa|Procurei|n[aã]o combinou|RECUSOU|Use buscar|faltou|n[aã]o deu|N[ÃA]O deu|Isso é leitura|n[aã]o abr|sem /;
    const RUIM=/\[Comando mostrou|^Feito \(sem mensagem\)|undefined|\[object|NaN|Deu erro ao executar|^DEMOROU|carregando…|lendo o que/;
    const BOM={ comecar_issue:{ alvo:'LW-303' }, issue:{ alvo:'LW-303' }, mover_issue:{ alvo:'LW-303', texto:'Em andamento' }, atribuir_issue:{ alvo:'LW-303', texto:'ana lima' }, comentar_issue:{ alvo:'LW-303', texto:'comentário de teste' }, mandar_time:{ alvo:'LW-303' },
      abrir_pr:{ alvo:'homol' }, pr_de_branch:{ alvo:'homol' }, liberar_teto:{ alvo:'5', texto:'teste' }, epico:{ alvo:'x' }, epico_acao:{ alvo:'x', texto:'comecar' }, apagar_memoria:{ alvo:'PR passa por homol' }, memoria:{ alvo:'homol' },
      ligar_skill:{ alvo:'x' }, desligar_skill:{ alvo:'x' }, vincular_epico:{ alvo:'x' }, desvincular_epico:{ alvo:'x' }, passar_cartao:{ alvo:'LW-303', texto:'ana lima' }, devolver_cartao:{ alvo:'LW-303', texto:'teste' }, aceitar_aprendizado:{ alvo:'1' }, descartar_aprendizado:{ alvo:'1' }, responder:{ alvo:'1' } };
    const VAR={ vazio:()=>({}), codigo:()=>({ tarefas:['ZZ-99999'], alvo:'ZZ-99999' }), descricao:()=>({ tarefas:['unicórnio roxo voador'], alvo:'unicórnio roxo voador' }), encerrada:()=>({ tarefas:['zz-902'] }),
      boa:(a)=>Object.assign({ tarefas:[boa.ref], texto:'texto de teste da varredura', titulo:'Título de teste da varredura', requisitos:['um critério verificável de teste'] }, BOM[a]||{}) };
    { let ult=sig(), parado=Date.now(); const t0=Date.now(); while(Date.now()-parado<5000 && Date.now()-t0<90000){ await sleep(400); const a=sig(); if(a!==ult){ ult=a; parado=Date.now(); } } await R('varredura: estado parado depois de '+Math.round((Date.now()-t0)/1000)+' s'); }
    let n=0, flags=0; const t00=Date.now();
    for(const v of Object.keys(VAR)){ for(const acao of ACS){ const antes=sig(), n0=cmdMsgs().length, t0=Date.now(); cartao=''; n++;
        let r=''; try{ r=String(await Promise.race([cmdAgFerramenta({ tool:'agir', args:Object.assign({ acao }, VAR[v](acao)) }), new Promise(x=>setTimeout(()=>x('DEMOROU mais de 45 s'), 45000))])); }catch(e){ r='EXCEÇÃO '+String((e&&e.message)||e); }
        await sleep(60); const ms=Date.now()-t0, mudou=sig()!==antes, semTarefa=CMD_SEM_TAREFA.has(acao), f=[];
        if(RUIM.test(r) || r.trim().length<6 || /^EXCEÇÃO/.test(r)) f.push('SEM-CONTEÚDO');
        if(cartao && v==='vazio') f.push('CARTÃO-EM-CHAMADA-VAZIA');
        if(cartao && (v==='codigo' || v==='descricao')) f.push('CARTÃO-PRA-ALVO-QUE-NÃO-EXISTE');
        if(cartao && v==='encerrada' && acao!=='pr_de_branch' && !semTarefa && acao!=='criar_demanda') f.push('CARTÃO-PRA-ENCERRADA');
        if(mudou && v!=='boa') f.push('MUDOU-TAREFA-EM-CHAMADA-RUIM');
        if(v!=='boa' && !semTarefa && !cartao && !NEG.test(r) && !['criar_demanda','abrir_ambiente','abrir_simulador','ler_codigo'].includes(acao)) f.push('NÃO-DISSE-QUE-NÃO-ACHOU');
        if(ms>30000) f.push('LENTO-'+Math.round(ms/1000)+'s');
        if(f.length) flags++;
        await R('AG '+(f.length?'⚑ '+f.join(',')+' ':'')+acao+' ['+v+']'+(cartao?' {cartão: '+cartao.slice(0,90)+'}':'')+' → '+r.replace(/\n/g,' ⏎ ').slice(0,v==='boa'||f.length?210:120));
        // limpa o que a chamada deixou no chat pra próxima não herdar
        cmdMsgs().splice(n0); CMD.sel=null; CMD.view=''; if(CMD.busy && !CMDAG.espera) CMD.busy=false; } }
    clearInterval(vigia); CMDAG.on=eraOn; CMDAG.espera=null; { const i=state.tasks.indexOf(enc); if(i>=0) state.tasks.splice(i,1); } try{ openTab('comando'); }catch(_){ } cmdPaint(true);
    await ok('varredura do agir: '+ACS.length+' ações × 5 jeitos de chamar ('+n+' chamadas em '+Math.round((Date.now()-t00)/1000)+' s) sem nenhum alerta', flags===0, flags+' com alerta — veja as linhas "AG ⚑"'); }
  // VARREDURA DO "VER" EM ALVO RUIM: código que não existe, descrição que não existe e tarefa encerrada — nunca lê OUTRA tarefa no lugar
  { const enc={ id:'zz-903', title:'Tarefa de teste já integrada', status:'merged', flag:'closed', branch:'fix/zz-903-ajuste' }, poe=()=>{ if(!state.tasks.includes(enc)) state.tasks.push(enc); }; poe(); const vigia=setInterval(poe, 60); const ruins=[]; let n=0;
    for(const o of ['tarefa','plano','provas','arquivos','pr_ci','porque_parou','o_que_foi_feito','links','issue','epico']){ for(const [v, alvo] of [['codigo','ZZ-99999'],['descricao','unicórnio roxo voador'],['encerrada','zz-903'],['vazio','']]){ n++; const n0=cmdMsgs().length;
        let r=''; try{ r=String(await Promise.race([cmdAgFerramenta({ tool:'ver', args:{ o_que:o, alvo } }), new Promise(x=>setTimeout(()=>x('DEMOROU mais de 40 s'), 40000))])); }catch(e){ r='EXCEÇÃO '+e; }
        const outra=/\bT\d+\b|Migração|Painel de estoque|Relatório mensal|Integração com|Revisão das|Cache das/.test(r) && v!=='vazio' && !(v==='encerrada');
        const neg=/[Nn]ão achei|Diga de qual|não está|não existe|encerrada|integrada|zz-903|Nenhum|não tem|ainda não/.test(r), ruim=/\[Comando mostrou|undefined|\[object|^DEMOROU|^EXCEÇÃO|lendo o que|carregando…/.test(r) || r.trim().length<6;
        const f=(outra?'LEU-OUTRA-TAREFA ':'')+(ruim?'SEM-CONTEÚDO ':'')+(!neg && v!=='encerrada' && !(v==='vazio' && o==='provas')?'NÃO-DISSE-QUE-NÃO-ACHOU ':'');
        if(f) ruins.push(o+'['+v+']'); await R('VR '+(f?'⚑ '+f:'')+o+' ['+v+'] → '+r.replace(/\n/g,' ⏎ ').slice(0,170)); cmdMsgs().splice(n0); CMD.sel=null; CMD.view=''; } }
    clearInterval(vigia); { const i=state.tasks.indexOf(enc); if(i>=0) state.tasks.splice(i,1); } cmdPaint(true);
    await ok('varredura do ver em alvo ruim: '+n+' leituras sem nenhum alerta', !ruins.length, ruins.join(', ')||'nenhum'); }
  /* ═══ VIGIA DE PRs (09/12): a aba, a lista de repositórios, os PRs e os achados. O GitHub de verdade não entra aqui (a
     build de teste não tem conta ligada): os PRs são postos na tela pra conferir o desenho e os botões. */
  /* o relógio do Vigia (a cada 10 min) não pode varrer no meio destas checagens: os PRs daqui só existem na memória */
  vgConferir=async()=>{};
  { openTab('vigia'); await until(()=>document.querySelector('#vigiaPage .vgpg') && VG.carregado, 15000); await sleep(300);
    const pg=document.getElementById('vigiaPage');
    await ok('vigia: a aba abre pela lateral, vazia e explicando o que faz', !!document.getElementById('vigiaBtn') && /Nenhum repositório ainda/.test(pg.textContent) && /Nada é comentado no GitHub sem o seu clique/.test(pg.textContent), pg.textContent.replace(/\s+/g,' ').slice(0,120));
    const i=document.getElementById('vgNovo'); i.value='isso não é um repositório'; document.getElementById('vgAdd').requestSubmit(); await sleep(300);
    await ok('vigia: texto que não é repositório é recusado antes de ir pro GitHub', (VG.cfg.repos||[]).length===0);
    /* a configuração grava e volta saneada: repetido sai, "rodar provas" nasce desligado */
    VG.cfg.repos=[{ slug:'minha-org/loja-web' }, { slug:'MINHA-ORG/LOJA-WEB' }, { slug:'minha-org/loja-api', rodar:true }, { slug:'ruim' }]; await vgSalva(); const lido=await invoke('vigia_config');
    await ok('vigia: a lista de repositórios é guardada no disco e volta limpa', lido.repos.length===2 && lido.repos[0].rodar===false && lido.repos[1].rodar===true && lido.cadaMin===10, JSON.stringify(lido).slice(0,200));
    VG.prs=[
      { slug:'minha-org/loja-api', number:31, title:'Relatórios por cliente e webhook', url:'https://example.com/minha-org/loja-api/pull/31', autor:'ana', base:'main', headSha:'abcdef1234567', revisadoSha:'abcdef1234567', revisadoEm:Date.now()-5*60000, rodou:true, ms:89000, estado:'pronto', updatedAt:'2026-12-09T12:00:00Z',
        resumo:'O PR adiciona listagem e download de relatórios por cliente. Tem duas falhas graves de segurança.',
        achados:[{ gravidade:'critica', tipo:'seguranca', titulo:"Injeção de comando via parâmetro 'cliente' em listar()", arquivo:'src/relatorios.js', linha:9, explicacao:'O nome do cliente vem da URL e entra direto no comando do sistema.', confirmado:true, prova:"node .vigia-prova/prova_cmdi.js\narquivo marcador criado pela injeção? true", correcao:'Use `execFile` com a lista de argumentos, ou `fs.readdir`.' },
          { gravidade:'media', tipo:'seguranca', titulo:'Comparação de token não é segura contra tempo', arquivo:'src/relatorios.js', linha:18, explicacao:'`===` vaza o tamanho do prefixo certo.', confirmado:false, prova:'', correcao:'Use `crypto.timingSafeEqual`.' }] },
      { slug:'minha-org/loja-web', number:12, title:'Ajuste no rodapé', url:'https://example.com/minha-org/loja-web/pull/12', autor:'bruno', base:'main', headSha:'111', revisadoSha:'111', revisadoEm:Date.now()-60*60000, estado:'pronto', achados:[], resumo:'Só troca texto do rodapé.', updatedAt:'2026-12-09T10:00:00Z' },
      { slug:'minha-org/loja-web', number:14, title:'Carrinho novo', url:'https://example.com/minha-org/loja-web/pull/14', autor:'ana', base:'main', headSha:'222', estado:'fila', updatedAt:'2026-12-09T11:00:00Z' },
      { slug:'minha-org/loja-web', number:15, title:'Rascunho do checkout', autor:'ana', base:'main', headSha:'333', estado:'rascunho', rascunho:true, updatedAt:'2026-12-09T09:00:00Z' }];
    VG.aberto={ 'minha-org/loja-api#31':true }; VG.html=''; vgPaint(); await sleep(300);
    const cards=[...pg.querySelectorAll('.vgpr')], t=pg.textContent.replace(/\s+/g,' ');
    await ok('vigia: os PRs aparecem com o selo certo, do número maior pro menor', cards.length===4 && cards.map(c=>(c.querySelector('.vgnum')||{}).textContent).join(',')==='#31,#15,#14,#12' && /2 achados · pior: crítica/.test(t) && /nada encontrado/.test(t) && /na fila/.test(t) && /rascunho — espera ficar pronto/.test(t), cards.map(c=>c.querySelector('.vgselo').textContent).join(' | '));
    await ok('vigia: o achado mostra gravidade, arquivo e linha, se foi provado, a prova e a correção', /provado/.test(t) && /suspeita/.test(t) && /src\/relatorios\.js:9/.test(t) && /arquivo marcador criado pela injeção\? true/.test(t) && /Como corrigir/.test(t) && /só leitura|rodando provas/.test(t));
    await sleep(200); await R('SHOT vigia'); await sleep(500);
    /* comentar: abre o texto pra conferir, só com os achados marcados; nada vai pro GitHub sem o "sim" */
    pg.querySelector('[data-vgmarca][data-i="1"]').click(); await sleep(100); pg.querySelector('[data-vgcomenta]').click(); await sleep(300);
    const ta=pg.querySelector('[data-vgtexto]'), temBtn=!!pg.querySelector('[data-vgenvia]');
    await ok('vigia: "Comentar no PR" mostra o texto pra conferir antes, só com o que ficou marcado', !!ta && temBtn && /Injeção de comando/.test(ta.value) && !/Comparação de token/.test(ta.value) && /pode haver falso positivo/.test(ta.value), ta?ta.value.slice(0,120).replace(/\n/g,' ⏎ '):'sem texto');
    await R('SHOT vigia-comentar'); await sleep(400);
    let pediu='', chamou=0; const askOrig=askYes, invOrig=window.__TAURI__.core.invoke; askYes=async(m)=>{ pediu=m; return false; };
    pg.querySelector('[data-vgenvia]').click(); await sleep(400); askYes=askOrig;
    await ok('vigia: enviar o comentário pede a confirmação da pessoa, e o "não" não manda nada', /Comentar no PR #31 de minha-org\/loja-api, em seu nome\?/.test(pediu) && !VG.prs[0].comentadoEm, pediu.slice(0,90));
    pg.querySelector('[data-vgcancela]').click(); await sleep(200);
    /* rodar provas: ligar pede confirmação explicando o risco */
    let aviso=''; askYes=async(m)=>{ aviso=m; return false; }; const cb=pg.querySelector('[data-vgrodar="0"]'); cb.checked=true; cb.dispatchEvent(new Event('change', { bubbles:true })); await sleep(300); askYes=askOrig;
    await ok('vigia: ligar "rodar provas" avisa que é código de terceiros rodando na máquina, e o "não" mantém desligado', /EXECUTAR código dos PRs/.test(aviso) && /confia em quem abre PR/.test(aviso) && VG.cfg.repos[0].rodar===false, aviso.slice(0,80));
    /* layout em duas colunas (10/12): projetos à esquerda; à direita os PRs separados por projeto; clicar num projeto mostra só ele */
    { const cols=pg.querySelector('.vgcols'), lado=pg.querySelector('.vgside'), eu=lado && lado.getBoundingClientRect(), dr=pg.querySelector('.vgmain').getBoundingClientRect(), grp=[...pg.querySelectorAll('.vgside .vgpr .vgnum')].map(b=>b.textContent), doc=pg.querySelector('.vgmain .vgdoc');
      const ladoALado=innerWidth<=860 || (eu.right<=dr.left+1 && Math.abs(eu.top-dr.top)<4), semVazar=pg.scrollWidth<=pg.clientWidth+1;
      await ok('vigia: projetos e PRs numa coluna à esquerda e a leitura do PR escolhido à direita (o PR em alerta primeiro, já aberto)', !!cols && ladoALado && semVazar && grp[0]==='#31' && !!doc && doc.dataset.vgdoc==='minha-org/loja-api#31' && /O que este PR faz/.test(doc.textContent) && /No GitHub/.test(doc.textContent) && lado.querySelectorAll('[data-vgproj]').length===3 && /Todos os projetos/.test(lado.textContent) && !!lado.querySelector('.vgrepo-a'), 'janela='+innerWidth+' lado='+Math.round(eu.left)+'-'+Math.round(eu.right)+' dir='+Math.round(dr.left)+' lista='+grp.join(','));
      lado.querySelector('[data-vgproj="minha-org/loja-web"]').click(); await sleep(250); const so=[...pg.querySelectorAll('.vgpr .vgnum')].map(x=>x.textContent).join(','), tit=pg.querySelector('#vgListaT').textContent, semAl=!pg.querySelector('#vgAlertas'), aberto=pg.querySelector('.vgrepo.on .vgcfg').open;
      pg.querySelector('.vgside [data-vgproj=""]').click(); await sleep(250);
      await ok('vigia: clicar num projeto mostra só os PRs e alertas dele (e abre os ajustes dele); "Todos os projetos" volta', so==='#15,#14,#12' && /PRs de loja-web/.test(tit) && semAl && aberto && pg.querySelectorAll('.vgpr').length===4 && !!pg.querySelector('#vgAlertas'), so+' | '+tit.slice(0,50)+' semAl='+semAl+' aberto='+aberto); }
    /* leitura (10/12): clicar num PR troca a explicação da direita; e fica DITO se a revisão foi ou não publicada no GitHub */
    { const k31='minha-org/loja-api#31', p31=VG.prs.find(x=>x.number===31), doc=()=>pg.querySelector('.vgmain .vgdoc');
      pg.querySelector('[data-vgabre="minha-org/loja-web#15"]').click(); await sleep(250); const d15=doc().dataset.vgdoc, on15=(pg.querySelector('.vgpr.on .vgnum')||{}).textContent;
      pg.querySelector('[data-vgabre="'+k31+'"]').click(); await sleep(250);
      await ok('vigia: clicar num PR da lista abre a explicação dele à direita e marca a linha', d15==='minha-org/loja-web#15' && on15==='#15' && doc().dataset.vgdoc===k31 && /Tem problema grave/.test(doc().querySelector('.vgver').textContent), d15+' on='+on15+' → '+doc().dataset.vgdoc);
      const semAuto=doc().querySelector('[data-vggit]').textContent.replace(/\s+/g,' '), r1=VG.cfg.repos.find(r=>r.slug==='minha-org/loja-api'); r1.auto='comentar'; VG.html=''; vgPaint(); await sleep(200);
      const comAuto=doc().querySelector('[data-vggit]').textContent.replace(/\s+/g,' '), linha=(pg.querySelector('.vgpr[data-vgk="'+k31+'"] .vggh')||{}).textContent, btn=doc().querySelector('[data-vgpublica]');
      let pediu=''; const askO=askYes; askYes=async(m)=>{ pediu=m; return false; }; if(btn) btn.click(); await sleep(300); askYes=askO;
      await ok('vigia: revisão que NÃO foi pro GitHub aparece como "não publicado" (na lista e na leitura), com "Publicar agora" — que pede confirmação, e o "não" não publica', /só me avisar/.test(semAuto) && /NÃO foi publicada no GitHub/.test(comAuto) && linha==='não publicado' && !!btn && /Publicar esta revisão no PR #31 de minha-org\/loja-api, em seu nome\?/.test(pediu) && !p31.autoFez, semAuto.slice(0,70)+' | '+comAuto.slice(0,70)+' | '+linha+' | '+pediu.slice(0,50));
      Object.assign(p31, { autoFez:'comentou', autoSha:p31.revisadoSha, autoEm:Date.now(), autoUrl:'https://example.com/pull/31#review-1' }); VG.html=''; vgPaint(); await sleep(200);
      const feito=doc().querySelector('[data-vggit]').textContent.replace(/\s+/g,' '), linha2=(pg.querySelector('.vgpr[data-vgk="'+k31+'"] .vggh')||{}).textContent;
      await ok('vigia: revisão publicada diz que comentou, quando, e dá o atalho pro que foi publicado', /Comentei esta revisão no PR, em seu nome/.test(feito) && /ver o que foi publicado/.test(feito) && linha2==='comentado no GitHub' && !doc().querySelector('[data-vgpublica]'), feito.slice(0,110)+' | '+linha2);
      delete p31.autoFez; delete p31.autoSha; delete p31.autoEm; delete p31.autoUrl; r1.auto=''; VG.ver=k31; VG.html=''; vgPaint(); await sleep(200); }
    /* alertas (09/12): PR com problema fica no topo, com o autor, até a pessoa marcar que leu; o contador aparece no menu */
    { const k31='minha-org/loja-api#31', p31=VG.prs.find(x=>x.number===31), al=()=>pg.querySelector('#vgAlertas'), cnt=document.getElementById('vigiaCnt');
      VG.ver=k31; VG.html=''; vgPaint(); await sleep(200); const c0=al() && al().querySelectorAll('.vgpr').length, tA=al() ? (al().textContent+' '+pg.querySelector('.vgdoc').textContent).replace(/\s+/g,' ') : '';
      await ok('vigia: PR com problema aparece em "Precisam do seu olhar", com o autor em destaque, o que foi achado e o contador no menu', c0===1 && (al().querySelector('.vgpr-t strong')||{}).textContent==='ana' && /2 achados · pior: crítica/.test(tA) && /Tem problema grave/.test(tA) && /Injeção de comando/.test(tA) && /src\/relatorios\.js:9/.test(tA) && !cnt.hidden && cnt.textContent==='1' && !!pg.querySelector('.vgpr.vgalerta[data-vgk="'+k31+'"]'), 'n='+c0+' cnt='+cnt.textContent+' | '+tA.slice(0,160));
      p31.mudancas=[{ titulo:'Quem pode apagar pedido', arquivo:'app/pedidos.py', linha:31, antes:'só admin', depois:'admin e membro', motivo:'', avaliacao:'arriscada', porque:'Qualquer membro passa a apagar pedidos.' }, { titulo:'Tempo da sessão', arquivo:'app/config.py', linha:3, antes:'30 minutos', depois:'60 minutos', motivo:'Chamado SUP-412', avaliacao:'faz-sentido', porque:'Motivo declarado e coerente.' }]; p31.contraprova='feita'; p31.cobertura={ alterados:6, lidos:6, naoVistos:[], conferido:['login das rotas novas'] }; p31.descartados=[{ titulo:'SQL em listar', motivo:'coluna vem de lista fixa' }]; VG.html=''; vgPaint(); await sleep(250);
      const muds=[...pg.querySelectorAll('.vgdoc[data-vgdoc="'+k31+'"] .vgmud')], tM=muds.map(m=>m.textContent.replace(/\s+/g,' ')).join(' || '), tC=(pg.querySelector('.vgdoc[data-vgdoc="'+k31+'"] .vgcob')||{}).textContent||'';
      await ok('vigia: cada mudança de regra mostra antes → depois, o que o autor disse (ou que não disse) e se faz sentido; e como a revisão foi conferida', muds.length===2 && /arriscada.*Quem pode apagar pedido.*só admin.*admin e membro.*Nada — a mudança não está explicada/.test(tM) && /faz sentido.*Tempo da sessão.*Chamado SUP-412/.test(tM) && /leu 6 de 6 arquivos/.test(tC) && /contraprova feita, 1 suspeita descartada/.test(tC) && /Mudanças de regra/.test(pg.querySelector('.vgdoc').textContent), tM.slice(0,220)+' | '+tC.slice(0,90));
      pg.querySelector('.vgdoc [data-vglido="'+k31+'"]').click(); await until(()=>!al(), 6000); await sleep(200); const noDisco=await invoke('vigia_listar').catch(()=>[]), cardL=pg.querySelector('.vgpr[data-vgk="'+k31+'"]');
      await ok('vigia: "Li — tirar o alerta" tira o PR da área de alertas, zera o contador e fica guardado; os achados continuam no PR', !al() && cnt.hidden && VG.prs.find(x=>x.number===31).lidoSha==='abcdef1234567' && !cardL.classList.contains('vgalerta') && !!pg.querySelector('.vgdoc [data-vgnaolido]') && pg.querySelectorAll('.vgdoc .vgach').length>=1, 'cnt.hidden='+cnt.hidden+' lido='+VG.prs.find(x=>x.number===31).lidoSha);
      { const q=VG.prs.find(x=>x.number===31); Object.assign(q, { title:p31.title, url:p31.url, achados:p31.achados, mudancas:p31.mudancas, resumo:p31.resumo, revisadoEm:p31.revisadoEm, rodou:true, ms:p31.ms, contraprova:'feita', cobertura:p31.cobertura, descartados:p31.descartados, updatedAt:p31.updatedAt }); const novoSha=Object.assign({}, q, { revisadoSha:'fff9999', headSha:'fff9999' }); await ok('vigia: revisão de um commit novo com problema volta a alertar (o "li" vale pro commit lido)', vgAlerta(novoSha)===true && vgAlerta(q)===false); }
      VG.html=''; vgPaint(); await sleep(150); pg.querySelector('[data-vgnaolido="'+k31+'"]').click(); await until(()=>!!al(), 6000);
      await ok('vigia: "devolver o alerta" traz o PR de volta pra área de alertas', !!al() && !cnt.hidden && !VG.prs.find(x=>x.number===31).lidoSha);
      { const q=VG.prs.find(x=>x.number===31); Object.assign(q, { title:p31.title, url:p31.url, achados:p31.achados, resumo:p31.resumo, revisadoEm:p31.revisadoEm, rodou:true, ms:p31.ms, updatedAt:p31.updatedAt }); delete q.mudancas; delete q.contraprova; delete q.cobertura; delete q.descartados; VG.html=''; vgPaint(); await sleep(150); }
      /* o que ele fez sozinho: a tela do histórico abre na aba, vazia explica; com itens, filtra */
      document.getElementById('vgFeitos').click(); await until(()=>/O que o Vigia fez sozinho/.test(pg.textContent), 6000); await sleep(300); const vazio=/ainda não aprovou nem comentou nenhum PR sozinho/.test(pg.textContent);
      VG.feitos.L=[{ em:Date.now()-3600000, fez:'aprovou', slug:'minha-org/loja-web', number:150, title:'Cupom no carrinho', autor:'ana', base:'main', sha:'abc123456789', url:'https://example.com/pull/150', graves:0, medios:0, baixos:1, regras:0 }, { em:Date.now()-86400000, fez:'comentou', slug:'minha-org/loja-api', number:31, title:'Relatórios por cliente e webhook', autor:'bruno', base:'main', sha:'abcdef1234567', url:'https://example.com/pull/31', graves:1, medios:1, baixos:0, regras:2 }]; VG.html=''; vgPaint(); await sleep(200);
      const linhas=()=>[...pg.querySelectorAll('.vgft tbody tr')].map(r=>r.textContent.replace(/\s+/g,' ')), l0=linhas(); const ff=document.getElementById('vgFeitosF'); ff.value='aprovou'; ff.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200); const l1=linhas();
      await ok('vigia: "O que ele fez sozinho" lista o que aprovou e comentou (com autor, PR, commit e o que havia) e filtra', vazio && l0.length===2 && /aprovou.*Cupom no carrinho.*#150.*ana.*1 baixo/.test(l0[0]) && /comentou.*#31.*bruno.*1 achado grave · 1 médio · 2 regras pra olhar/.test(l0[1]) && l1.length===1 && /aprovou/.test(l1[0]), 'vazio='+vazio+' | '+l0.join(' || ').slice(0,200));
      VG.feitosF='todos'; document.getElementById('vgFeitosVolta').click(); await until(()=>!!pg.querySelector('.vgpr'), 6000); await sleep(150); }
    /* modo automático (comentar / aprovar sozinho): por repositório, desligado por padrão, e ligar pede confirmação dizendo o que ele fará */
    { const sel0=pg.querySelector('[data-vgauto="0"]'), padrao=sel0 && sel0.value==='' && [...sel0.options].map(o=>o.value).join(',')===',comentar,aprovar';
      let av=''; askYes=async(m)=>{ av=m; return false; }; sel0.value='aprovar'; sel0.dispatchEvent(new Event('change', { bubbles:true })); await sleep(350); const negou=(VG.cfg.repos[0].auto||'')==='' && pg.querySelector('[data-vgauto="0"]').value==='';
      askYes=async()=>true; const s1=pg.querySelector('[data-vgauto="0"]'); s1.value='aprovar'; s1.dispatchEvent(new Event('change', { bubbles:true })); await sleep(500); askYes=askOrig; const noDisco=(await invoke('vigia_config')).repos[0].auto;
      await ok('vigia: "comentar e aprovar sozinho" é por repositório, vem desligado, avisa o que faz antes de ligar (o "não" mantém desligado) e fica guardado', padrao && negou && /COMENTAR e APROVAR sozinho os PRs de minha-org\/loja-web/.test(av) && /NÃO aprova/.test(av) && /conta nas regras de merge/.test(av) && /pode tentar enganá-la/.test(av) && noDisco==='aprovar', 'padrao='+padrao+' negou='+negou+' disco='+noDisco+' | '+av.slice(0,70));
      /* com o automático ligado, um PR que o motor não tem guardado: o erro aparece no cartão e nada quebra */
      const pz={ slug:'minha-org/loja-web', number:12, estado:'pronto', achados:[], revisadoSha:'111' }; await vgAuto(pz); await sleep(200); const c12=VG.prs.find(x=>x.number===12);
      await ok('vigia: se o automático não consegue publicar, o motivo fica no cartão do PR (não some em silêncio)', !!c12 && /não está mais na lista/.test(c12.autoErro||''), String(c12 && c12.autoErro).slice(0,100)); delete c12.autoErro;
      const s2=pg.querySelector('[data-vgauto="0"]'); s2.value=''; s2.dispatchEvent(new Event('change', { bubbles:true })); await sleep(400);
      await ok('vigia: voltar pra "só me avisar" desliga sem perguntar', (await invoke('vigia_config')).repos[0].auto===''); VG.html=''; vgPaint(); await sleep(150); }
    /* vários PRs (09/12): marcar, pesquisar, filtrar, revisar em fila de 4, relatório e PR mergeado saindo */
    const cardsN=()=>pg.querySelectorAll('.vgpr').length, digita=async(v)=>{ const q=document.getElementById('vgBusca'); q.focus(); q.value=v; q.dispatchEvent(new Event('input', { bubbles:true })); await sleep(200); };
    await digita('carrinho'); const b1=cardsN(), foco1=document.activeElement && document.activeElement.id; await digita('#31'); const b2=cardsN(), t2=pg.querySelector('.vgpr').textContent; await digita('minha-org/loja-web#12'); const b3=cardsN(); await digita('nada disso existe'); const b4=cardsN(), vazio=/Nenhum PR bate com a pesquisa/.test(pg.textContent); await digita('');
    await ok('vigia: pesquisar por palavra, por #número e por repositório#número mostra só o PR certo, sem perder o foco do campo', b1===1 && foco1==='vgBusca' && b2===1 && /#31/.test(t2) && b3===1 && b4===0 && vazio && cardsN()===4, [b1,foco1,b2,b3,b4,vazio,cardsN()].join(','));
    { const f=document.getElementById('vgFiltro'); f.value='achados'; f.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200); const fa=cardsN(); const f2=document.getElementById('vgFiltro'); f2.value='espera'; f2.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200); const fe=cardsN(); const f3=document.getElementById('vgFiltro'); f3.value='todos'; f3.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200);
      await ok('vigia: o filtro mostra só os PRs com achados, ou só os que esperam revisão', fa===1 && fe===1 && cardsN()===4, fa+','+fe); }
    { const semSel=document.getElementById('vgRevMarc').disabled; const td=document.getElementById('vgTodos'); td.checked=true; td.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200); const todos=vgSelecionados().length, rot=document.getElementById('vgRevMarc').textContent;
      const td2=document.getElementById('vgTodos'); td2.checked=false; td2.dispatchEvent(new Event('change', { bubbles:true })); await sleep(150); const c1=pg.querySelector('[data-vgsel="minha-org/loja-api#31"]'); c1.checked=true; c1.dispatchEvent(new Event('change', { bubbles:true })); await sleep(150); const c2=pg.querySelector('[data-vgsel="minha-org/loja-web#12"]'); c2.checked=true; c2.dispatchEvent(new Event('change', { bubbles:true })); await sleep(200);
      await ok('vigia: dá pra marcar vários PRs (um a um ou todos) e os botões dizem quantos', semSel && todos===4 && /Revisar marcados \(4\)/.test(rot) && vgSelecionados().length===2 && /Revisar marcados \(2\)/.test(document.getElementById('vgRevMarc').textContent) && /Gerar relatório \(2\)/.test(document.getElementById('vgRelGera').textContent), todos+' '+rot); }
    await R('SHOT vigia-varios'); await sleep(400);
    /* relatório (o artefato): abre na própria aba, só com o que ficou marcado, e vai pro disco */
    document.getElementById('vgRelGera').click(); await sleep(300); const doc=document.getElementById('vgRelDoc'), dtx=doc?doc.textContent.replace(/\s+/g,' '):'';
    await ok('vigia: "Gerar relatório" abre o documento com os PRs marcados: resumo, tabela, achados com arquivo, prova e correção', !!doc && /Problemas encontrados/.test(pg.textContent) && /2 PRs revisados · 1 achado \(1 crítica; 1 com prova executada\)/.test(dtx) && !/Comparação de token/.test(dtx) && !!doc.querySelector('table') && /Injeção de comando/.test(dtx) && /src\/relatorios\.js:9/.test(dtx) && /provado \(a prova rodou\)/.test(dtx) && /Nada encontrado neste PR/.test(dtx) && !/Carrinho novo/.test(dtx), dtx.slice(0,160));
    await R('SHOT vigia-relatorio'); await sleep(400);
    document.getElementById('vgRelSalva').click(); await until(()=>VG.rel && VG.rel.salvo, 8000); await sleep(200);
    await ok('vigia: o relatório é guardado como arquivo (.md e .html) e a tela diz onde', !!(VG.rel.salvo && /Vigia de PRs\/vigia-2-prs-\d{12}\.md$/.test(VG.rel.salvo.md) && /\.html$/.test(VG.rel.salvo.html)) && /Guardado em/.test(pg.textContent) && !!document.getElementById('vgRelPasta'), JSON.stringify(VG.rel.salvo||{}).slice(0,200));
    await R('RELATORIO '+(VG.rel.salvo?VG.rel.salvo.md:'')+'\t'+(VG.rel.salvo?VG.rel.salvo.html:''));
    document.getElementById('vgRelVolta').click(); await sleep(250);
    await ok('vigia: "voltar" devolve a lista, com a marcação como estava', !VG.rel && cardsN()===4 && vgSelecionados().length===2);
    /* fila de verdade contra o motor: 6 PRs que o motor não conhece — cada um ocupa uma vaga, devolve erro e a fila anda até o fim */
    { const extra=[901,902,903,904,905,906].map(n=>({ slug:'minha-org/loja-web', number:n, title:'PR de teste '+n, autor:'ana', base:'main', headSha:'x'+n, estado:'fila', updatedAt:'2026-12-01T00:00:00Z' })); VG.prs.push(...extra); let pico=0; const med=setInterval(()=>{ pico=Math.max(pico, vgNRodando()); }, 5);
      const n=vgEnfileira(extra.map(vgChave), false); pico=Math.max(pico, vgNRodando()); const naEspera=VG.espera.length; await until(()=>!vgNRodando() && !VG.espera.length, 20000); clearInterval(med);
      const fim=extra.map(e=>vgPr(vgChave(e))).filter(Boolean);
      await ok('vigia: 6 revisões pedidas de uma vez → 4 começam e 2 esperam; a fila anda sozinha e erro de um não trava os outros', n===6 && pico===4 && naEspera===2 && fim.length===6 && fim.every(p=>p.estado==='erro' && /não está mais na lista/.test(p.erro||'')), 'n='+n+' pico='+pico+' espera='+naEspera+' estados='+fim.map(p=>p.estado).join(','));
      VG.prs=VG.prs.filter(p=>p.number<900); VG.html=''; vgPaint(); await sleep(200); }
    /* PR mergeado: sai da marcação e a pessoa é avisada (a lista em si vem do motor, coberta no teste do mescla) */
    { VG.sel['minha-org/loja-web#12']=true; vgSairam([{ slug:'minha-org/loja-web', number:12, title:'Ajuste no rodapé', como:'mergeado' }]); await sleep(200); const tt=(document.getElementById('appToast')||{ textContent:'' }).textContent;
      await ok('vigia: PR mergeado sai da marcação e aparece o aviso de que saiu da lista', !VG.sel['minha-org/loja-web#12'] && /loja-web #12 foi mergeado — saiu da lista/.test(tt), tt.slice(-140)); VG.sel={}; VG.html=''; vgPaint(); await sleep(150); }
    const semVaga=await invoke('vigia_parar', { chave:null });
    await ok('vigia: "parar" sem nada rodando não quebra', semVaga===false);
    /* criar tarefa: leva o pedido pronto pro Comando, sem criar nada sozinho */
    pg.querySelector('[data-vgtarefa]').click(); await until(()=>document.getElementById('cmdQ') && /Vigia achou no PR #31/.test(document.getElementById('cmdQ').value), 6000);
    const q=document.getElementById('cmdQ'); await ok('vigia: "Criar tarefa pra corrigir" leva o pedido pronto pro Comando', /no projeto loja-api/.test(q.value) && /Injeção de comando/.test(q.value), q.value.slice(0,120)); q.value='';
    VG.cfg.repos=[]; await vgSalva(); VG.prs=[]; }
  /* ═══ PENDÊNCIAS DA PESSOA (09/12): anotar pelo painel e pelo agente, ligar tarefas (por número, por texto, "essa tarefa"), concluir, aviso de pronta */
  { openTab('comando'); await until(()=>document.getElementById('cmdQ'), 15000); lsSet('cmdpainel','aberto'); await pdCarrega(); PD.itens=[]; await pdGrava(); CMD.sideHtml=null; cmdPaint(true); await sleep(300);
    const side=document.getElementById('cmdSide'), R9=cmdRefs(), c=(i)=>R9[i].code||R9[i].ref;
    await ok('pendências: o painel fica ao lado da conversa e a caixa de escrever é um bloco só', !!side.querySelector('.pdpn') && /Nada anotado/.test(side.textContent) && !!document.querySelector('#cmdForm.cmdbox #cmdPend') && !!document.querySelector('#cmdForm .cmdbox-row #cmdSend'), side.textContent.replace(/\s+/g,' ').slice(0,80));
    document.getElementById('pdNova').value='Responder o questionário de segurança do cliente'; side.querySelector('[data-pdform]').requestSubmit(); await sleep(300);
    await ok('pendências: anotar pelo painel cria a pendência e guarda no disco', pdLista().length===1 && (await invoke('pendencias_ler')).length===1 && /questionário de segurança/.test(side.textContent));
    /* pelo agente: anotar já ligando tarefas */
    const r1=await cmdAgFerramenta({ tool:'agir', args:{ acao:'anotar_pendencia', texto:'Fechar o filtro de datas com o time de produto', tarefas:[c(2)] } });
    await ok('pendências: o agente anota e já liga a tarefa citada', /Anotei a pendência/.test(r1) && pdLista()[0].tarefas.length===1 && pdLista()[0].tarefas[0].id===R9[2].id, r1.slice(0,140));
    /* "liga a tarefa X à pendência Y": pelo NÚMERO, por pedaço do texto, várias de uma vez, e "essa tarefa" (a em foco) */
    const r2=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'1', tarefas:[c(3)] } });
    await ok('pendências: "liga a tarefa à pendência 1" (pelo número)', /Liguei/.test(r2) && pdLista()[0].tarefas.length===2, r2.slice(0,120));
    const r3=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'questionário de segurança', tarefas:[c(4), c(5)] } });
    await ok('pendências: "liga essas duas à pendência do questionário" (pelo texto, várias de uma vez)', /Liguei/.test(r3) && pdLista()[1].tarefas.length===2, r3.slice(0,140));
    CMD.sel=R9[6].id; const r4=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'filtro de datas' } }); CMD.sel=null;
    await ok('pendências: "liga essa tarefa" sem dizer qual usa a tarefa em foco', /Liguei/.test(r4) && pdLista()[0].tarefas.some(t=>t.id===R9[6].id), r4.slice(0,120));
    const r5=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'1', tarefas:[c(3)] } });
    await ok('pendências: ligar de novo a mesma tarefa não duplica', /já estavam ligadas/.test(r5) && pdLista()[0].tarefas.length===3, r5.slice(0,100));
    const r6=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'pendência que não existe', tarefas:[c(3)] } }), r7=await cmdAgFerramenta({ tool:'agir', args:{ acao:'ligar_pendencia', alvo:'1', tarefas:['ZZ-99999'] } });
    await ok('pendências: pendência ou tarefa que não existe volta dizendo o que não achou, sem ligar nada', /NADA foi feito: não achei a pendência/.test(r6) && /NADA foi feito: não achei estas tarefas: ZZ-99999/.test(r7) && pdLista()[0].tarefas.length===3, r6.slice(0,70)+' | '+r7.slice(0,70));
    const v1=await cmdAgFerramenta({ tool:'ver', args:{ o_que:'pendencias' } });
    await ok('pendências: "o que eu tenho pra fazer?" devolve a lista numerada com as tarefas e o estado de cada uma', /Pendências abertas da pessoa \(2\)/.test(v1) && /1\) Fechar o filtro.*tarefas ligadas:/.test(v1) && /2\) Responder o questionário/.test(v1), v1.replace(/\n/g,' ⏎ ').slice(0,200));
    CMD.sideHtml=null; cmdPaint(true); await sleep(300);
    await ok('pendências: o painel mostra as tarefas ligadas com o estado de cada uma', side.querySelectorAll('.pdi').length===2 && side.querySelectorAll('.pdi')[0].querySelectorAll('.pdt').length===3 && !!side.querySelector('.pdt small'), 'etiquetas='+side.querySelectorAll('.pdt').length);
    /* ligar pelo painel: + ligar tarefa → escolhe na lista */
    side.querySelectorAll('[data-pdliga]')[1].click(); await sleep(250); const sel=side.querySelector('[data-pdescolhe]'), antes=pdLista()[1].tarefas.length; sel.value=R9[8].id; sel.dispatchEvent(new Event('change', { bubbles:true })); await sleep(250);
    await ok('pendências: ligar tarefa pelo painel (escolhendo na lista)', pdLista()[1].tarefas.length===antes+1 && pdLista()[1].tarefas.some(t=>t.id===R9[8].id));
    /* todas as tarefas ligadas terminaram → destaque no painel + aviso no chat, UMA vez */
    { const p=pdNova('Levar a entrega pra homol', Date.now(), 'pz1'), enc={ id:'zz-905', title:'Tarefa já integrada', status:'merged', flag:'closed' }; state.tasks.push(enc); p.tarefas=[{ id:'zz-905', code:'', title:'Tarefa já integrada', repo:'' }]; PD.itens.unshift(p);
      const n0=cmdMsgs().length; pdVigia(); pdVigia(); if(!state.tasks.includes(enc)) state.tasks.push(enc); CMD.sideHtml=null; cmdPaint(true);
      const destaque=!!side.querySelector('.pdi.pronta [data-pdconclui]'); await sleep(300); // lido na hora: uma atualização do app no meio da espera troca state.tasks e leva a tarefa de mentira embora
      const avisos=cmdMsgs().slice(n0).filter(m=>/pronta pra concluir/.test(m.text||''));
      await ok('pendências: quando as tarefas ligadas terminam, avisa no chat uma vez e destaca no painel', avisos.length===1 && /Levar a entrega pra homol/.test(avisos[0].text) && destaque, 'avisos='+avisos.length+' destaque='+destaque);
      await sleep(200); await R('SHOT pendencias'); await sleep(500);
      const r8=await cmdAgFerramenta({ tool:'agir', args:{ acao:'concluir_pendencia', alvo:'entrega pra homol' } });
      await ok('pendências: "terminei" conclui a pendência', /Concluí a pendência/.test(r8) && pdLista().find(x=>x.id==='pz1').feita===true, r8.slice(0,90));
      const r9=await cmdAgFerramenta({ tool:'agir', args:{ acao:'concluir_pendencia', alvo:'filtro de datas' } });
      await ok('pendências: concluir com tarefa ainda aberta conclui, mas avisa que faltam tarefas', /Concluí/.test(r9) && /ainda NÃO terminaram/.test(r9), r9.slice(0,150));
      const r10=await cmdAgFerramenta({ tool:'agir', args:{ acao:'reabrir_pendencia', alvo:'filtro de datas' } });
      await ok('pendências: reabrir volta a pendência pra lista', /Reabri/.test(r10) && pdLista().find(x=>/filtro de datas/.test(x.texto)).feita===false, r10.slice(0,80));
      { const i=state.tasks.indexOf(enc); if(i>=0) state.tasks.splice(i,1); } }
    /* marcar a caixa no painel conclui; recolher esconde o painel */
    { const cb=side.querySelector('.pdi:not(.feita) [data-pdfeita]'), id=cb.dataset.pdfeita; cb.checked=true; cb.dispatchEvent(new Event('change', { bubbles:true })); await sleep(250);
      await ok('pendências: marcar a caixa conclui', pdLista().find(x=>x.id===id).feita===true && /Concluídas \(\d\)/.test(side.textContent)); }
    document.getElementById('cmdPainelBtn').click(); await sleep(300); const recolhido=document.getElementById('cmdSide').hidden && document.querySelector('.cmdpg').classList.contains('solo') && /Mostrar tarefas e pendências/.test(document.getElementById('cmdPainelBtn').textContent);
    document.getElementById('cmdPainelBtn').click(); await sleep(300);
    await ok('pendências: o botão recolhe o painel (a conversa ocupa a tela) e traz de volta', recolhido && !!document.querySelector('#cmdSide .pdpn'));
    /* AO VIVO (15/12): a via rápida abre a tarefa (com o foco na tela), responde em cartão, e na dúvida entrega ao agente */
    { const refs=cmdRefs(), alvo=refs[0]; openTab('comando'); await sleep(300);
      cmdMsgs().push({ r:'bot', k:'txt', text:'Pronto.' }); // a conversa não está no meio de uma pergunta do Comando
      const n0=cmdMsgs().length; let viuFoco=false; const olho=setInterval(()=>{ if(document.querySelector('.cmdvivo-foco')) viuFoco=true; }, 40);
      const t0=Date.now(); await cmdSay('via rapida abre a primeira'); const dur=Date.now()-t0; clearInterval(olho); await sleep(500);
      const tAlvo=alvo&&T(alvo.id), rasc=!!tAlvo && tAlvo.status==='draft' && !taskStarted(tAlvo); // rascunho não iniciado abre no editor (openOrEdit): qual tarefa é a primeira depende de quando o app conferiu as integradas
      const abriu=!!alvo && (activeTab==='task:'+alvo.id || (rasc && /^form:/.test(String(activeTab)))), dep=(()=>{ const m=cmdMsgs(); let i=m.length-1; while(i>=0 && !(m[i].r==='you' && /via rapida abre a primeira/.test(m[i].text||''))) i--; return i<0?[]:m.slice(i+1); })(), disse=dep.some(m=>/^Abrindo /.test(m.text||'')); // pelo pedido, não pela posição: a conversa guarda um teto de mensagens e corta as antigas
      await ok('ao vivo: pedido curto abre a tarefa pela via rápida, mostrando o foco na tela, sem subir o agente', abriu && disse && viuFoco && !dep.some(m=>m.ag), 'disse='+disse+' depois='+dep.map(m=>(m.k||m.r)+':'+String(m.text||'').slice(0,24)).join('|')+' aba='+activeTab+' alvo='+(alvo&&alvo.id)+(rasc?' (rascunho)':'')+' foco='+viuFoco+' ms='+dur);
      openTab('comando'); await sleep(300); const n1=cmdMsgs().length; await cmdSay('via rapida o que me espera'); await sleep(300);
      await ok('ao vivo: leitura simples responde com o cartão do app', cmdMsgs().slice(n1).some(m=>m.k==='espera'));
      const n2=cmdMsgs().length; await cmdSay('via rapida inventa'); await until(()=>!CMD.busy, 20000); await sleep(300);
      await ok('ao vivo: tarefa que não existe na resposta não abre nada — o agente assume', activeTab!=='task:ZZ-999' && cmdMsgs().slice(n2).some(m=>m.r==='bot' && /não sei/.test(m.text||'')), cmdMsgs().slice(n2).map(m=>(m.k||m.r)+':'+String(m.text||'').slice(0,30)).join(' | '));
      const n3=cmdMsgs().length; await cmdSay('abre a central'); await sleep(400);
      await ok('ao vivo: navegação pelo nome da tela sai na hora, sem IA', (tabById(activeTab)||{}).kind==='flow' && cmdMsgs().slice(n3).some(m=>/^Abri Central/.test(m.text||'')), 'aba='+activeTab);
      openTab('comando'); await sleep(400);
      /* prints: o foco marcando a tarefa e a pílula da voz fora da conversa */
      { const el=alvo?cmdVivoElTarefa(alvo.id):null, pf=cmdMostra(el, 'Abrindo '+(alvo?(alvo.code||alvo.ref):'a tarefa'), 2500); await sleep(350); await R('SHOT vivo-1-foco'); await pf; await sleep(300);
        CMD.spoken=cmdMsgs().length; CMDV.on=true; CMDV.live=true; CMDH.ouvindo='abre a tarefa do carrinho'; cmdTela('entregas'); await sleep(500); /* a Central também é a conversa: a pílula só aparece fora dela */ cmdVivoPill(); const pill=document.getElementById('cmdVivoPill');
        await ok('ao vivo: fora da conversa a voz continua ligada e a pílula mostra quem está com a palavra', !!pill && !pill.hidden && CMDV.on && /OUVINDO/.test(pill.textContent), pill?pill.textContent.slice(0,80):'sem pílula');
        await R('SHOT vivo-2-pilula'); await sleep(600);
        CMDV.on=false; CMDV.live=false; CMDH.ouvindo=''; cmdVivoPill(); openTab('comando'); await sleep(300); } }
    /* arquivos do computador (11/12): o agente lista a pasta pessoal e é barrado em pasta oculta */
    { const l1=await cmdAgFerramenta({ tool:'ver', args:{ o_que:'pasta_do_computador', alvo:'~' } }), l2=await cmdAgFerramenta({ tool:'ver', args:{ o_que:'pasta_do_computador', alvo:'~/.ssh' } }), l3=await cmdAgFerramenta({ tool:'ver', args:{ o_que:'arquivo_do_computador', alvo:'Downloads/nao-existe-mesmo.xls' } });
      await ok('arquivos do computador: lista a pasta pessoal, recusa pasta oculta e diz quando o arquivo não existe', /^(Em “~”|Nada em “~”)/.test(l1) && /Não consegui listar: .*ocult/.test(l2) && /Não consegui trazer o arquivo: não achei/.test(l3), [l1,l2,l3].map(x=>String(x).slice(0,70)).join(' | ')); }
    /* lembrete com material colado (09/12, uso real): a pendência fica curta, o material vai inteiro e dá pra ler depois */
    const sqlD='CREATE TABLE logs.app_log ( id bigint, created_at timestamptz ) PARTITION BY RANGE (created_at);';
    const rd1=await cmdAgFerramenta({ tool:'agir', args:{ acao:'anotar_pendencia', texto:'Criar o schema de auditoria', detalhe:'alinhado com o Rafael: '+sqlD } });
    await new Promise(r=>setTimeout(r,300)); const pD=pdLista().find(x=>/schema de auditoria/.test(x.texto)), noDisco=(await invoke('pendencias_ler')).find(x=>/schema de auditoria/.test(x.texto));
    const rd2=await cmdAgFerramenta({ tool:'ver', args:{ o_que:'pendencias', alvo:'schema de auditoria' } }), detEl=document.querySelector('#cmdSide .pddet .pddet-t');
    await ok('pendências: material colado vai inteiro pro detalhe, fica no disco, aparece no painel e o agente consegue ler depois', /com os detalhes guardados junto/.test(rd1) && !!pD && pD.detalhe.includes(sqlD) && !!noDisco && String(noDisco.detalhe||'').includes(sqlD) && /DETALHES GUARDADOS:[\s\S]*PARTITION BY RANGE/.test(rd2) && !!detEl && detEl.textContent.includes(sqlD), rd1.slice(0,90)+' | '+rd2.slice(0,90)+' | painel='+!!detEl);
    await cmdAgFerramenta({ tool:'agir', args:{ acao:'concluir_pendencia', alvo:'schema de auditoria' } }); await new Promise(r=>setTimeout(r,200));
    PD.itens=[]; await pdGrava(); CMD.sideHtml=null; cmdPaint(true); }
  /* ═══ REDESENHO DO COMANDO + PENDÊNCIAS (09/12) — PROPOSTA pra aprovação: prints do desenho no app, com dados fictícios */
  { openTab('comando'); await until(()=>document.getElementById('cmdQ'), 15000); lsSet('cmdpainel','aberto');
    const ms=cmdMsgs(), m0=ms.length; ms.splice(0); await pdCarrega(); const guard=PD.itens; PD.itens=[]; CMD.sideHtml=null; cmdPaint(true); await sleep(400);
    await R('SHOT redesenho-1-vazio'); await sleep(500);
    const R9=cmdRefs(), t=(i)=>({ id:R9[i].id, code:R9[i].code||R9[i].ref, title:R9[i].title, repo:R9[i].repo });
    ms.push({ r:'you', text:'me lembra de fechar o filtro de datas com o time de produto, tem a ver com a '+(R9[2].code||R9[2].ref)+' e a '+(R9[3].code||R9[3].ref) }, { r:'bot', k:'md', ag:true, text:'Anotei a pendência: **Fechar o filtro de datas com o time de produto**, ligada a '+(R9[2].code||R9[2].ref)+' e '+(R9[3].code||R9[3].ref)+'. Ela fica no painel ao lado; quando as duas tarefas terminarem eu te aviso.' },
      { r:'you', text:'e não posso esquecer de responder o questionário de segurança do cliente' }, { r:'bot', k:'md', ag:true, text:'Anotado: **Responder o questionário de segurança do cliente**. Essa não tem tarefa ligada — quer que eu ligue alguma?' });
    PD.itens=[ Object.assign(pdNova('Fechar o filtro de datas com o time de produto', Date.now(), 'px1'), { tarefas:[t(2), t(3)] }), Object.assign(pdNova('Responder o questionário de segurança do cliente', Date.now(), 'px2'), {}), Object.assign(pdNova('Levar a entrega do seletor de pesquisas pra homol', Date.now(), 'px3'), { tarefas:[{ id:'t1', code:'', title:'Migração do cadastro de clientes', repo:'' }] }), Object.assign(pdNova('Revisar o contrato da transportadora', Date.now()-86400000, 'px4'), { feita:true, feitaEm:Date.now() }) ];
    CMD.sideHtml=null; cmdPaint(true); await sleep(500); await R('SHOT redesenho-2-pendencias'); await sleep(600);
    /* com um anexo na fila e o texto digitado: a caixa de escrever como um bloco só */
    const q=document.getElementById('cmdQ'); q.value='olha esse print do erro e cria uma tarefa pra corrigir'; cmdGrow();
    const b64='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==', bin=atob(b64), u8=new Uint8Array(bin.length); for(let i=0;i<bin.length;i++) u8[i]=bin.charCodeAt(i);
    { const dt=new DataTransfer(); dt.items.add(new File([u8], 'erro-no-checkout.png', { type:'image/png' })); q.onpaste({ clipboardData:dt, preventDefault(){ } }); await until(()=>CMD.pend.length>=1, 10000); }
    await sleep(400); await R('SHOT redesenho-3-caixa'); await sleep(600);
    /* painel recolhido: a conversa ocupa a tela toda */
    document.getElementById('cmdPainelBtn').click(); await sleep(400); await R('SHOT redesenho-4-recolhido'); await sleep(600);
    document.getElementById('cmdPainelBtn').click(); q.value=''; cmdGrow(); CMD.pend.splice(0); cmdAnexosPaint(); PD.itens=guard; ms.splice(0); CMD.sideHtml=null; cmdPaint(true); }
}catch(e){ await R('ERRO roteiro '+String((e&&e.message)||e).slice(0,200)+' · '+String((e&&e.stack)||'').replace(/\n/g,' ← ').slice(0,300)); } // no WebKit a pilha não traz a mensagem
await R('FIM');
})();
