// CONECTOR MCP (11/12): a ponta do app pro Claude controlar o Starfork de fora (conector personalizado).
// O servidor (conector-mcp.mjs, só em 127.0.0.1) escreve pedidos numa ponte própria; aqui eles são atendidos com a MESMA
// função do agente do Comando (cmdAgFerramenta) — nenhuma regra nova. Dois tipos de pedido chegam:
//   · ACESSO: o Claude quer se conectar → a pessoa aprova aqui (só ler, ou ler e agir) ou recusa;
//   · FERRAMENTA: buscar / ver / perguntar_agente / agir. Toda ação de fora pede o sim na tela (ajuste, ligado por padrão).
// Desligado por padrão. Ligar NÃO expõe nada pra internet: o endereço só existe neste Mac até a pessoa criar um túnel.
// @conector-puro
/** O texto do pedido de acesso: quem pede, pra onde volta, o código pra conferir com a página do navegador. */
function conAcessoTx(a){ a=a||{}; const quem=String(a.cliente||'Claude').slice(0,60), volta=String(a.retorno||'').slice(0,60), agir=(a.pediu||[]).includes('starfork.agir');
  return 'O '+quem+' quer se conectar ao seu Starfork'+(volta?' (retorno: '+volta+')':'')+'.\n\nConfira se a página aberta no navegador mostra o código '+String(a.visto||'????')+'. Se você não pediu esta conexão agora, recuse.\n\n'
    +(agir?'Ele pediu pra ler e pra agir. No próximo passo você escolhe se libera só a leitura.':'Ele pediu só leitura.'); }
/** Pedidos de acesso que ainda não viraram pergunta na tela (um id nunca é perguntado duas vezes). */
function conNovos(acessos, vistos){ return (acessos||[]).filter(a=>a && a.id && !vistos.has(a.id)); }
/** A linha de situação dos Ajustes. */
function conStatusTx(s){ if(!s) return 'verificando…'; if(!s.ligado) return 'Desligado. Nenhum endereço aberto.';
  const n=(s.acessos||[]).length, ag=(s.acessos||[]).filter(a=>a.agir).length;
  return 'No ar só neste Mac: '+s.endereco+' · '+(n?n+(n===1?' acesso liberado':' acessos liberados')+(ag?' ('+ag+' com agir)':' (só leitura)'):'nenhum acesso liberado ainda')+' · '+(s.chamadas||0)+' chamadas registradas'+(s.ruins?' · '+s.ruins+(s.ruins===1?' caso ruim na fila':' casos ruins na fila'):''); }
// @conector-puro-fim
const CON={ on:false, laco:null, lendo:false, fila:Promise.resolve(), vistos:new Set(), perguntas:Promise.resolve(), st:null };
function conLigado(){ return lsGet('conectorMcp')==='1'; }
function conConfirmaTudo(){ return lsGet('conectorConfirma')!=='0'; }
async function conLiga(){ const s=await invoke('conector_ligar',{ acoes:(typeof cmdAgenteAcoes==='function' && typeof CMD_ACOES!=='undefined')?cmdAgenteAcoes(CMD_ACOES):'' }); CON.on=true; CON.st=s; clearInterval(CON.laco); CON.laco=setInterval(conTick, 1000); return s; }
async function conDesliga(){ CON.on=false; clearInterval(CON.laco); CON.st=await invoke('conector_desligar'); return CON.st; }
function conTick(){ if(!CON.on || CON.lendo) return; CON.lendo=true;
  invoke('conector_ponte_ler').then(L=>{ L=L||{};
    (L.pedidos||[]).forEach(req=>{ CON.fila=CON.fila.then(async()=>{ let texto=''; try{ texto=await cmdAgFerramenta(Object.assign({}, req, { remoto:true })); }catch(e){ texto='Erro ao executar no Starfork: '+String((e&&e.message)||e); }
      await invoke('conector_ponte_responder',{ id:req.id, texto:String(texto==null?'':texto) }).catch(()=>{}); }); });
    conNovos(L.acessos, CON.vistos).forEach(a=>{ CON.vistos.add(a.id); CON.perguntas=CON.perguntas.then(()=>conPergunta(a)).catch(()=>{}); });
  }).catch(()=>{}).finally(()=>{ CON.lendo=false; }); }
/** O pedido de acesso vira pergunta na tela. Sem resposta = nada liberado (o pedido expira sozinho em 5 min). */
async function conPergunta(a){ if(typeof pushNotif==='function') pushNotif('O Claude pediu acesso ao Starfork', 'Abra o Starfork pra aprovar ou recusar. Código '+String(a.visto||''), null);
  const ok=await askYes(conAcessoTx(a), 'Liberar o Starfork para o Claude?'); let agir=false;
  if(ok && (a.pediu||[]).includes('starfork.agir')) agir=await askYes('Confirmar = o Claude pode ler E agir (criar demanda, instruir, aprovar…). Cada ação de fora ainda pede o seu sim na tela, a não ser que você desligue isso nos Ajustes.\n\nCancelar = ele só lê.', 'Deixar o Claude também agir?');
  try{ await invoke('conector_acesso_responder',{ id:a.id, ok:!!ok, agir:!!agir }); if(typeof toast==='function') toast(ok?(agir?'Acesso liberado: ler e agir':'Acesso liberado: só leitura'):'Acesso recusado', ok?'ok':'info'); }
  catch(e){ if(typeof showErr==='function') showErr(e, 'responder ao pedido de acesso'); } conAjustesPinta(); }
/* ── Ajustes ── */
function conAjustesHtml(){ return ajRow('Conector do Claude (MCP)', 'Deixa o Claude ver e controlar este Starfork como um conector. Fica só neste Mac (127.0.0.1): nada vai pra internet até você criar um endereço público. Cada conexão pede o seu sim aqui. <span id="conSt">'+esc(conStatusTx(CON.st))+'</span>', ajSw('cfgConector', conLigado(), 'ligar'))
  +ajRow('Confirmar toda ação que vem de fora', 'Ligado: qualquer ação pedida pelo Claude aparece no Comando e só roda com o seu sim. Desligado: só as ações sem volta pedem confirmação.', ajSw('cfgConectorConfirma', conConfirmaTudo(), 'sempre confirmar')+' <button type="button" class="btn sm quiet" id="conRevogar">cortar acessos</button>'); }
function conAjustesPinta(){ const el=document.getElementById('conSt'); if(!el) return; invoke('conector_status').then(s=>{ CON.st=s; const e2=document.getElementById('conSt'); if(e2) e2.textContent=conStatusTx(s); }).catch(()=>{}); }
document.addEventListener('change', async e=>{ const t=e.target; if(!t || !t.id) return;
  if(t.id==='cfgConectorConfirma'){ lsSet('conectorConfirma', t.checked?'1':'0'); return; }
  if(t.id!=='cfgConector') return;
  try{ if(t.checked){ await conLiga(); lsSet('conectorMcp','1'); } else { lsSet('conectorMcp','0'); await conDesliga(); } }
  catch(err){ t.checked=!t.checked; lsSet('conectorMcp', t.checked?'1':'0'); if(typeof showErr==='function') showErr(err, 'ligar o conector'); }
  conAjustesPinta(); });
document.addEventListener('click', async e=>{ if(!e.target.closest || !e.target.closest('#conRevogar')) return;
  if(!(await askYes('Todo acesso já dado ao Claude deixa de valer na hora. Pra usar de novo, ele precisa pedir e você aprovar outra vez.', 'Cortar os acessos do conector?'))) return;
  try{ const r=await invoke('conector_revogar'); CON.vistos.clear(); if(r && r.religar && conLigado()) await conLiga(); if(typeof toast==='function') toast('Acessos cortados', 'ok'); }catch(err){ if(typeof showErr==='function') showErr(err, 'cortar os acessos'); }
  conAjustesPinta(); });
// ao abrir o app: se a pessoa deixou ligado, sobe de novo (o servidor sai junto com o app)
try{ if(window.__TAURI__ && conLigado()) setTimeout(()=>{ conLiga().catch(()=>{}); }, 5000); }catch(_){ }
