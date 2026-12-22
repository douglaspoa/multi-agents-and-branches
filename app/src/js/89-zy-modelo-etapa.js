// MODELO CERTO POR ETAPA (22/12, pedido do dono) — a parte da tela. O motor (src/model-choice.ts) escolhe o modelo de
// cada etapa pela tabela do dia; a pesquisa diária (app/src-tauri/src/modelos.rs) refaz a tabela. Aqui:
//  - o modelo em uso na etapa de AGORA fica sempre à vista na tarefa (com "automático" e o motivo);
//  - Ajustes › Motores mostra a tabela, o que foi medido, a última pesquisa e a chave pra desligar a troca;
//  - a regra da organização que desliga a troca é espelhada no computador (o motor lê a cada turno);
//  - uma vez por dia, com o app aberto, a pesquisa roda sozinha.
// @mod-puro-inicio
const MOD_ETAPAS=[['plan','Planejar'],['build','Construir'],['review','Revisar'],['security','Segurança'],['test','Testar'],['design','Desenhar'],['docs','Documentar']];
const MOD_PAPEL={ planner:'plan', investigator:'plan', builder:'build', reviewer:'review', performance:'review', security:'security', tester:'test', designer:'design', docs:'docs' };
function modE(s){ return String(s==null?'':s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }
/** o papel que está (ou vai) falando: o da etapa atual da tarefa → quem constrói → o primeiro */
function modPapelAtual(t){ const rs=(t&&Array.isArray(t.roles))?t.roles:[]; return rs.find(r=>r&&r.role===t.stage)||rs.find(r=>r&&r.role==='builder')||rs[0]||null; }
/** o modelo da etapa de agora: { model, auto, motivo, etapa } — sem papel, cai no modelo da tarefa */
function modDaTarefa(t){ const r=modPapelAtual(t); if(!r) return { model:(t&&t.model)||'', auto:false, motivo:'', etapa:'' };
  const auto=r.modelBy==='auto'; return { model:r.model||(auto?'':(t.model||'')), auto, motivo:auto?String(r.modelWhy||''):'', etapa:MOD_PAPEL[r.role]||'' }; }
function modEtapaNome(k){ return (MOD_ETAPAS.find(e=>e[0]===k)||[])[1]||''; }
function modFonte(f){ return f==='medido'?'medido nas suas tarefas':f==='medido+pesquisa'?'medido aqui e confirmado na pesquisa':'pesquisa na web'; }
function modQuando(agora, ts){ if(!ts) return 'nunca'; const m=Math.max(0, Math.floor((agora-ts)/60000)); return m<1?'agora':m<60?'há '+m+' min':m<1440?'há '+Math.floor(m/60)+' h':'há '+Math.floor(m/1440)+' d'; }
/** o bloco de Ajustes. o = estado do modelos_estado + { agora, nome(id) } */
function modAjustesHtml(o){
  const E=modE, tab=(o.tabela&&o.tabela.porEtapa)||{}, pl=o.placar||[], pq=o.pesquisa||{}, nome=o.nome||(x=>x), min=o.minAmostras||8;
  // o motivo vem com o id técnico ("contra 56% do claude-…"): na tela, o nome de gente
  const ids=[...new Set(pl.map(p=>p.model).concat(Object.keys(tab).map(k=>tab[k]&&tab[k].model)).filter(Boolean))].sort((a,b)=>b.length-a.length);
  const frase=(t)=>ids.reduce((acc,id)=>acc.split(id).join(nome(id)), String(t||''));
  const sw=(id, on, dis)=>`<label class="ajsw"><input type="checkbox" role="switch" id="${id}"${on?' checked':''}${dis?' disabled':''}><span class="ajsw-t" aria-hidden="true"></span></label>`;
  const linhas=MOD_ETAPAS.map(([k,n])=>{ const e=tab[k]; const med=pl.filter(p=>p.etapa===k).map(p=>`${E(nome(p.model))}: ${p.bons} de ${p.n}`).join(' · ');
    return `<tr><th scope="row">${n}</th><td>${e?`<b>${E(nome(e.model))}</b>`:'<span class="dim">o seu padrão</span>'}</td><td>${e?E(frase(e.motivo))+` <span class="dim">(${E(modFonte(e.fonte))})</span>`:'<span class="dim">sem evidência pra trocar</span>'}</td><td class="modmed">${med||'<span class="dim">sem medida</span>'}</td></tr>`; }).join('');
  const novos=((o.tabela&&o.tabela.modelos)||[]).filter(m=>m.novo);
  const estado=o.rodando?'Pesquisando agora…':pq.em?(pq.ok?`Última pesquisa ${E(modQuando(o.agora, pq.em))}${pq.custoUsd?` · custou US$ ${Number(pq.custoUsd).toFixed(2).replace('.',',')}`:''}`:`A última pesquisa (${E(modQuando(o.agora, pq.em))}) não terminou: ${E(pq.erro||'erro')}`):'Ainda não houve pesquisa — até lá, nada é trocado.';
  const org=o.autoOrg===false;
  return `<article class="ajeng modcard" id="ajModelos"><header><div class="ajnm"><b>Modelo certo por etapa</b><small>Cada etapa da tarefa roda no modelo que está rendendo mais naquele tipo de trabalho. Vale só onde você deixou o modelo no padrão — modelo que você escolhe na tarefa nunca é trocado.</small></div></header>`
    +`<div class="ajrow"><div class="ajl"><b>Trocar de modelo sozinho</b><small>${org?'Desligado pela sua organização.':'Desligado, toda etapa usa o modelo que você escolheu.'}</small></div><div class="ajc">${sw('modAuto', o.auto!==false && !org, org)}</div></div>`
    +`<div class="ajrow"><div class="ajl"><b>Pesquisar todo dia</b><small>Uma vez por dia, com o app aberto, procura modelos novos e confere quem rende mais. Gasta da sua IA: em geral menos de US$ 1 por pesquisa.</small></div><div class="ajc">${sw('modPesq', o.pesquisaDiaria!==false, false)}</div></div>`
    +`<div class="modtab-w"><table class="modtab"><thead><tr><th scope="col">Etapa</th><th scope="col">Modelo</th><th scope="col">Por quê</th><th scope="col">Medido nas suas tarefas</th></tr></thead><tbody>${linhas}</tbody></table></div>`
    +(novos.length?`<p class="modnota">Modelos novos nesta pesquisa: ${novos.map(m=>`<b>${E(nome(m.id))}</b>${m.ok===false?' (não consegui confirmar na sua conta)':''}${m.nota?' — '+E(m.nota):''}`).join('; ')}.</p>`:'')
    +(o.tabela&&o.tabela.resumo?`<p class="modnota">${E(o.tabela.resumo)}</p>`:'')
    +`<p class="modnota dim">A medição só decide sozinha quando dois modelos têm pelo menos ${min} entregas medidas na mesma etapa.</p>`
    +`<footer><button type="button" class="btn sm" id="modAgora"${o.rodando?' disabled':''}>${o.rodando?'pesquisando…':'pesquisar agora'}</button><span class="dim" role="status">${estado}</span></footer></article>`;
}
// @mod-puro-fim

const MOD={ estado:null, lendo:false, quando:0 };
function modInv(cmd, args){ return (typeof invokeQuiet==='function'?invokeQuiet:invoke)(cmd, args); }
function modNome(id){ try{ const n=(typeof aiModelName==='function' && id)?aiModelName(id):''; if(n && n!==id) return n; return (typeof boardModelName==='function' && boardModelName(id))||id; }catch(_){ return id; } }
function modConhecidos(){ try{ return (typeof AI_CLAUDE_MODELS!=='undefined'?AI_CLAUDE_MODELS:[]).map(m=>m&&(m.id||m.value||m)).filter(x=>typeof x==='string' && x); }catch(_){ return []; } }
/** rótulo do modelo da etapa de agora (barra do terminal e pílula da conversa) */
function modRotulo(t){ const d=modDaTarefa(t); const base=(typeof aiRunLabel==='function')?aiRunLabel(t.engine, d.model||t.model):(d.model||t.engine||''); return d.auto?base+' · automático':base; }
function modDica(t){ const d=modDaTarefa(t); return d.auto?`Modelo escolhido sozinho pra etapa de ${modEtapaNome(d.etapa).toLowerCase()||'agora'}: ${d.motivo||'indicado pela pesquisa do dia'}. Escolha outro aqui e ele passa a valer.`:''; }
async function modLe(forca){ if(MOD.lendo) return MOD.estado; if(!forca && MOD.estado && Date.now()-MOD.quando<15000) return MOD.estado;
  MOD.lendo=true; try{ MOD.estado=await modInv('modelos_estado'); MOD.quando=Date.now(); }catch(_){ } finally{ MOD.lendo=false; } return MOD.estado; }
function modPintaAjustes(){ const h=document.getElementById('ajModelosHost'); if(!h) return; const s=MOD.estado; if(!s){ h.innerHTML='<p class="dim">carregando…</p>'; return; }
  const html=modAjustesHtml(Object.assign({}, s, { agora:Date.now(), nome:modNome })); if(h.__h===html) return; h.__h=html; h.innerHTML=html;
  const a=document.getElementById('modAuto'), p=document.getElementById('modPesq'), b=document.getElementById('modAgora');
  if(a) a.onchange=async()=>{ try{ await ajSetting('modeloAuto', a.checked?'on':'off'); if(typeof ajSaved==='function') ajSaved(); await modLe(true); modPintaAjustes(); }catch(e){ showErr(e,'Não consegui salvar'); } };
  if(p) p.onchange=async()=>{ try{ await ajSetting('modeloPesquisa', p.checked?'on':'off'); if(typeof ajSaved==='function') ajSaved(); await modLe(true); modPintaAjustes(); }catch(e){ showErr(e,'Não consegui salvar'); } };
  if(b) b.onclick=()=>modPesquisa(true);
}
/** monta o bloco dentro de Ajustes › Motores (chamado pelo 67-ajustes) */
function modAjustesMonta(){ modPintaAjustes(); modLe(true).then(modPintaAjustes); }
async function modPesquisa(forca){
  if(MOD.estado && MOD.estado.rodando) return;
  if(MOD.estado){ MOD.estado=Object.assign({}, MOD.estado, { rodando:true }); modPintaAjustes(); }
  try{ const s=await modInv('modelos_pesquisar', { conhecidos:modConhecidos(), forca:!!forca }); if(s){ MOD.estado=s; MOD.quando=Date.now(); }
    if(forca && s && s.pesquisa){ if(s.pesquisa.ok) toast('Pesquisa de modelos concluída.','ok'); else toast('A pesquisa de modelos não terminou: '+String(s.pesquisa.erro||'erro').slice(0,120),'warn'); } }
  catch(e){ if(forca) showErr(e,'Não consegui pesquisar os modelos'); await modLe(true); }
  modPintaAjustes();
}
/** a regra da organização (Ajustes › Regras da organização) vira um ajuste deste computador: o motor lê a cada turno */
async function modEspelhaOrg(pol){ try{ const quer=(pol && pol.modeloAuto===false)?'off':'on'; if(MOD.orgGravado===quer) return; await invoke('write_setting',{ key:'modeloAutoOrg', value:quer }); MOD.orgGravado=quer; }catch(_){ } }
// uma vez por dia com o app aberto: o próprio comando decide se está na hora (e se está ligado); aqui só batemos na porta
if(typeof tickLoop==='function') tickLoop('modPesquisaDiaria', ()=>{ modPesquisa(false); }, 30*60*1000, 90*1000, { local:true });
// a regra da organização chega sem ninguém abrir tela: relê de tempos em tempos (orgPolGet espelha no computador)
// saiu da conta, ficou sem organização ou a organização não é Enterprise: a regra dela deixa de valer aqui. Com a nuvem
// ainda carregando não se conclui nada (vale o último espelho).
function modOrgFora(){ try{
  if(typeof orgSessOk==='function' && !orgSessOk()) return true;
  if(typeof cloudData==='undefined' || !cloudData) return false;
  const org=typeof orgCur==='function'?orgCur():null; if(!org) return true;
  return typeof orgPlanOf==='function' && orgPlanOf(org, Date.now())!=='empresa';
}catch(_){ return false; } }
async function modOrgTick(){ if(modOrgFora()){ await modEspelhaOrg(null); return; } if(typeof orgPolGet==='function') await orgPolGet(true).catch(()=>{}); }
if(typeof tickLoop==='function') tickLoop('modOrgEspelho', modOrgTick, 10*60*1000, 20*1000, { local:true });
