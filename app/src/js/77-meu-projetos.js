// MEU TRABALHO POR PROJETO + AGENTES AO VIVO (15/12) — pedido do dono: "a tela de meu trabalho está confusa, deveria ser
// cards por projeto, é uma tela muito vazia" e "quando o terminal manda diversos agentes fazerem tarefas fico meio
// perdido no que eles estão fazendo, quanto tempo vai demorar, não tem previsão nem ideia de progresso — dá pra gamificar".
//
// O que muda:
//  · Meu trabalho abre com o PLACAR do dia (rodando agora, precisam de você, entregas de hoje, sequência de dias com
//    entrega) e um CARD POR PROJETO desta máquina — não só o projeto aberto. Cada card separa o que precisa de você, o
//    que está rodando, o que espera revisão, a fila e as entregas dos últimos 7 dias. A lista antiga continua em "Lista".
//  · Tarefa rodando mostra PROGRESSO de verdade: minutos trabalhados contra a previsão salva (ou, sem previsão, a mediana
//    das entregas do próprio projeto), os marcos por onde já passou e a última ação do agente.
//  · A CORRIDA DOS AGENTES: os sub-agentes que a IA do terminal disparou, um por raia — quem terminou (com a posição de
//    chegada), quem está rodando e em que passo, e quanto falta pela mediana dos que já chegaram. Aparece no card da
//    tarefa e numa faixa em cima do terminal da tarefa.
// Nada aqui é chute: sem dado pra prever, a tela diz "sem previsão ainda". A fonte é o painel_progresso (painel.rs).

// @mp-puro-inicio (testado em app/tests/meu-projetos.test.mjs)
const MP_DIA=86400000, MP_MIN=60000;
const MP_VOCE_ST=['plan-review','asking','needs-you','error','conflict','blocked'], MP_REV_ST=['review','delivered'], MP_FIM_ST=['merged','done','cancelled'], MP_RUN_ST=['running','thinking'];
function mpFim(t){ return !!t && (t.flag==='closed' || MP_FIM_ST.includes(t.status)); }
function mpEntregue(t){ return !!t && (t.status==='merged' || t.status==='done'); }
/** Em que parte do card a tarefa mora: voce · rodando · revisar · fila · feita ('' = não aparece). */
function mpSecao(t){
  if(!t || t.status==='draft') return '';
  if(mpFim(t)) return mpEntregue(t)?'feita':''; // encerrada sem entregar não é entrega
  if((+t.asks||0)>0 || MP_VOCE_ST.includes(t.status) || t.flag==='blocked') return 'voce';
  if(MP_REV_ST.includes(t.status) || t.prUrl) return 'revisar';
  if(t.busy || MP_RUN_ST.includes(t.status)) return 'rodando';
  return 'fila';
}
/** O status que a etiqueta mostra — as MESMAS chaves do STATUS_META (pergunta aberta vence; PR aberto vira pr-open). */
function mpSt(t){ if(!t) return ''; if((+t.asks||0)>0) return 'asking'; if(t.flag==='closed' && !MP_FIM_ST.includes(t.status)) return 'closed'; if(t.prUrl && !mpFim(t)) return 'pr-open'; return t.status; }
/** Rodando de que jeito: trabalhando (processo vivo) · livre (terminal aberto, IA sem pedido) · parada (sem processo). */
function mpRitmo(t){ return t.busy?'trabalhando':t.term?'livre':'parada'; }
function mpMinTx(m){ m=Math.max(0, Math.round(+m||0)); return m<60?m+' min':Math.floor(m/60)+'h'+String(m%60).padStart(2,'0'); }
function mpFaltaTx(min){ return min==null?'':min<1?'falta menos de 1 min':'falta ~'+mpMinTx(min); }
/** Progresso da tarefa. base 'previsao': há previsão salva DA TAREFA — minutos trabalhados contra ela, com porcentagem
 *  (nunca 100% sozinha). base 'historico': só há o costume do projeto (pelo menos 3 entregas) — vira FAIXA (de lo a hi
 *  minutos), sem porcentagem: medido em entregas reais, a mediana sozinha erra mais de 50% em metade dos casos e uma em
 *  cada cinco tarefas leva mais que o dobro. Ainda assim a barra mostra um número (pedido do dono, 15/12): `aprox`,
 *  o tempo gasto contra a mediana, sempre escrito com "~" e junto da faixa. base '': não dá pra dizer. */
function mpProgresso(t){
  const feito=Math.max(0, Math.round(+t.mins||0));
  if(+t.estMin>0){ const esp=+t.estMin; return { base:'previsao', feito, esperado:Math.round(esp), pct:Math.min(.97, feito/esp), falta:Math.max(0, Math.round(esp-feito)), passou:feito>esp?Math.round(feito-esp):0, ate:Math.round(+t.estHi||0), n:0, lo:0, hi:0 }; }
  if(+t.projMed>0 && (+t.projN||0)>=3){ const med=Math.round(+t.projMed), lo=Math.round(+t.projLo||med), hi=Math.max(lo, Math.round(+t.projHi||med));
    return { base:'historico', feito, esperado:med, pct:null, aprox:Math.min(.95, feito/med), falta:null, passou:feito>hi?feito-hi:0, ate:0, n:+t.projN, lo, hi, pos:Math.min(1, feito/(hi*1.25)), pLo:lo/(hi*1.25), pHi:.8 }; }
  return { base:'', feito, esperado:0, pct:null, falta:null, passou:0, n:0, ate:0, lo:0, hi:0 };
}
function mpFaixaTx(p){ return p.lo===p.hi?'~'+mpMinTx(p.lo):p.hi<60?'de '+p.lo+' a '+p.hi+' min':'de '+mpMinTx(p.lo)+' a '+mpMinTx(p.hi); }
function mpProgressoTx(p){
  if(p.base==='historico') return mpMinTx(p.feito)+' de trabalho · '+(p.passou?'já passou do costume daqui ('+mpFaixaTx(p)+')':'aqui costuma levar '+mpFaixaTx(p));
  if(!p.esperado) return p.feito?mpMinTx(p.feito)+' de trabalho · sem previsão ainda':'sem previsão ainda';
  const de=p.feito+' de ~'+mpMinTx(p.esperado);
  if(!p.passou) return de+' · '+mpFaltaTx(p.falta);
  if(p.ate && p.feito<=p.ate) return de+' · passou '+mpMinTx(p.passou)+', ainda dentro da faixa prevista';
  return de+' · passou '+mpMinTx(p.passou)+' da previsão';
}
/** Quanto ainda falta, pra faixa da conversa. Sem previsão da tarefa é sempre uma FAIXA: o costume menos o que já foi. */
function mpRestaTx(p){
  if(p.base==='previsao') return p.passou?'passou '+mpMinTx(p.passou)+' da previsão':mpFaltaTx(p.falta);
  if(p.base!=='historico') return 'sem previsão ainda';
  if(p.passou) return 'já passou do costume daqui ('+mpFaixaTx(p)+')';
  const lo=p.lo-p.feito, hi=p.hi-p.feito; if(hi<1) return 'no limite do costume daqui';
  return lo>=1 && lo!==hi?'deve faltar '+mpFaixaTx({ lo, hi }):'deve faltar até ~'+mpMinTx(hi);
}
function mpProgressoDeOnde(p){ return p.base==='previsao'?'previsão feita ao criar a tarefa — é estimativa':p.base==='historico'?'faixa das '+p.n+' últimas entregas deste projeto — não é promessa':'ainda não há 3 entregas neste projeto pra comparar'; }
/** Marcos da tarefa. atual = índice (0..3) do marco em que ela está; -1 = nem começou; 4 = todos passados (integrada).
 *  fase vem do banco: 1 teve atividade · 2 editou arquivo · 3 rodou comando depois de editar. */
const MP_MARCOS=['Entendendo','Construindo','Conferindo','Entregue'];
function mpMarco(t){ if(mpEntregue(t)) return 4; if(MP_REV_ST.includes(t.status) || t.prUrl) return 3; return Math.max(0, Math.min(3, +t.fase||0))-1; }
function mpMediana(v){ const s=(v||[]).filter(x=>x>0).sort((a,b)=>a-b), n=s.length; return !n?0:n%2?s[(n-1)/2]:(s[n/2-1]+s[n/2])/2; }
function mpDur(ms){ const s=Math.max(0, Math.round((+ms||0)/1000)); if(s<60) return s+' s'; const m=Math.floor(s/60); return m<10?m+' min'+(s%60?' '+String(s%60).padStart(2,'0')+' s':''):mpMinTx(m); }
/** Sub-agente: feito · rodando (deu sinal há pouco, ou a sessão está ocupada) · quieto (sem sinal — pode ter parado). */
function mpAgEstado(a, agora, ocupada){ if(!a) return ''; if(a.done) return 'feito'; const q=agora-(+a.last||0); return (q<3*MP_MIN || (ocupada && q<15*MP_MIN))?'rodando':'quieto'; }
/** Levas: agentes cujos períodos se encostam (folga de 90 s) saíram juntos. Devolve as levas em ordem. */
function mpLevas(ags, agora, ocupada){
  const L=(ags||[]).slice().sort((a,b)=>(+a.start||0)-(+b.start||0)), out=[]; let fim=-Infinity;
  for(const a of L){ const est=mpAgEstado(a, agora, ocupada), e=est==='feito'?(+a.end||+a.last||+a.start):est==='rodando'?agora:(+a.last||+a.start);
    if(!out.length || (+a.start||0)>fim+90000){ out.push([a]); fim=e; } else { out[out.length-1].push(a); fim=Math.max(fim, e); } }
  return out;
}
/** A leva de agora (a última): quem chegou (com a posição), quem roda, e quanto falta pela mediana dos que JÁ terminaram
 *  nesta sessão (precisa de 2). falta em ms; null = não dá pra prever. */
function mpLeva(ags, agora, ocupada){
  const todas=mpLevas(ags, agora, ocupada); if(!todas.length) return null;
  const durs=(ags||[]).filter(a=>a.done && +a.end>+a.start).map(a=>a.end-a.start), med=durs.length>=2?mpMediana(durs):0;
  const it=todas[todas.length-1].map(a=>{ const est=mpAgEstado(a, agora, ocupada); return Object.assign({}, a, { est, dur:Math.max(0, (est==='feito'?(+a.end||+a.last):est==='rodando'?agora:(+a.last||+a.start))-(+a.start||0)) }); });
  const feitos=it.filter(a=>a.est==='feito').sort((a,b)=>a.end-b.end); feitos.forEach((a,i)=>{ a.pos=i+1; });
  const rod=it.filter(a=>a.est==='rodando').sort((a,b)=>a.start-b.start), qui=it.filter(a=>a.est==='quieto');
  let falta=null, passou=false, chega=0;
  if(rod.length && med){ chega=Math.max(...rod.map(a=>a.start+med)); falta=chega-agora; if(falta<=0){ falta=0; passou=true; } }
  const ini=Math.min(...it.map(a=>+a.start||0));
  return { ags:feitos.concat(rod, qui), total:it.length, feitos:feitos.length, rodando:rod.length, quietos:qui.length, med, nMed:durs.length, falta, passou, chega, ini,
    fim:rod.length?0:Math.max(...it.map(a=>a.est==='feito'?+a.end:+a.last||0)), antes:(ags||[]).length-it.length };
}
function mpLevaTx(l){
  if(!l) return '';
  if(!l.rodando) return l.quietos?(l.feitos+' de '+l.total+' terminaram · '+(l.quietos===1?'1 sem sinal':l.quietos+' sem sinal')):(l.total===1?'1 agente terminou':'os '+l.total+' agentes terminaram')+' em '+mpDur(l.fim-l.ini);
  const base=l.feitos+' de '+l.total+(l.feitos===1?' terminou':' terminaram');
  if(l.falta==null) return base+' · previsão quando 2 terminarem';
  return base+' · '+(l.passou?'os que faltam já passaram do tempo dos outros':mpFaltaTx(l.falta/MP_MIN));
}
/** quanto da raia o agente já andou: 1 = chegou; null = sem mediana pra comparar (raia sem medida). */
function mpAgPct(a, med){ if(a.est==='feito') return 1; if(!med) return null; return Math.min(.95, a.dur/med); }
/** dias de CALENDÁRIO (hora local) entre o instante e agora: 0 = hoje, 1 = ontem. */
function mpDiasAtras(ms, agora){ const a=new Date(agora); a.setHours(0,0,0,0); const d=new Date(+ms||0); d.setHours(0,0,0,0); return Math.round((a-d)/MP_DIA); }
/** Sequência de dias seguidos com entrega. Hoje sem entrega ainda não quebra: conta até ontem e avisa (vale=false). */
function mpSeq(fins, agora){ const dias=new Set((fins||[]).filter(f=>f>0).map(f=>mpDiasAtras(f, agora))); let i=dias.has(0)?0:1, n=0; while(dias.has(i)){ n++; i++; } return { n, hoje:dias.has(0) }; }
/** Um grupo por projeto, com as tarefas já nas seções e as entregas dos últimos 7 dias por dia (dias[6] = hoje). */
function mpGrupos(tasks, repoAtivo, agora){
  const m=new Map();
  for(const t of tasks||[]){
    const s=mpSecao(t); if(!s) continue;
    let g=m.get(t.repo); if(!g){ g={ repo:t.repo, proj:t.proj||'', ativo:t.repo===repoAtivo, voce:[], rodando:[], revisar:[], fila:[], feitas:[], dias:[0,0,0,0,0,0,0], ult:0 }; m.set(t.repo, g); }
    if(s==='feita'){ const d=mpDiasAtras(t.finishedAt, agora); if(d>=0 && d<7){ g.feitas.push(t); g.dias[6-d]++; } }
    else g[s].push(t);
    g.ult=Math.max(g.ult, +t.lastTs||0, +t.finishedAt||0, +t.createdAt||0);
  }
  const rec=(a,b)=>(+b.lastTs||+b.createdAt||0)-(+a.lastTs||+a.createdAt||0);
  for(const g of m.values()){
    g.voce.sort(rec); g.revisar.sort(rec); g.fila.sort((a,b)=>(+a.createdAt||0)-(+b.createdAt||0)); g.feitas.sort((a,b)=>(+b.finishedAt||0)-(+a.finishedAt||0));
    g.rodando.sort((a,b)=>(b.busy?1:0)-(a.busy?1:0) || rec(a,b));
    g.abertas=g.voce.length+g.rodando.length+g.revisar.length+g.fila.length; g.parado=!g.abertas && !g.feitas.length;
  }
  const peso=g=>g.voce.length?3:g.rodando.some(t=>t.busy)?2:g.abertas?1:0;
  return [...m.values()].sort((a,b)=>peso(b)-peso(a) || (b.ativo?1:0)-(a.ativo?1:0) || b.ult-a.ult);
}
/** Reparte os cards em duas colunas pela altura ESTIMADA (pelo que o card contém, não pelo que está aberto na tela —
 *  abrir ou fechar a corrida não muda ninguém de coluna): cada card vai pra coluna mais curta até ali. Guarda a ordem. */
function mpPeso(g){ return 3+g.voce.length*2+g.rodando.reduce((n,t)=>n+5+((t.agentes||[]).length?6:0), 0)+g.revisar.length+g.fila.length+(g.feitas.length?2:0); }
function mpColunas(G){ const cols=[[],[]], h=[0,0]; (G||[]).forEach((g,i)=>{ const k=h[1]<h[0]?1:0; cols[k].push({ g, i }); h[k]+=mpPeso(g); }); return cols; }
/** O placar do dia, de todos os projetos. */
function mpPlacar(tasks, agora){
  let rodando=0, sub=0, voce=0, revisar=0, hoje=0; const fins=[], dias=[0,0,0,0,0,0,0];
  for(const t of tasks||[]){ const s=mpSecao(t);
    if(s==='rodando'){ if(t.busy){ rodando++; const l=mpLeva(t.agentes, agora, true); if(l) sub+=l.rodando; } }
    else if(s==='voce') voce++; else if(s==='revisar') revisar++;
    else if(s==='feita'){ const d=mpDiasAtras(t.finishedAt, agora); fins.push(+t.finishedAt||0); if(d===0) hoje++; if(d>=0 && d<7) dias[6-d]++; } }
  return { rodando, sub, voce, revisar, hoje, seq:mpSeq(fins, agora), d7:dias.reduce((a,b)=>a+b, 0), dias };
}
/** busca: título, projeto ou branch (sem acento, sem caixa). */
function mpBate(t, q){ const n=s=>String(s||'').toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g,''); const x=n(q).trim(); return !x || n([t.title, t.proj, t.branch, t.id].join(' ')).includes(x); }
// @mp-puro-fim

const MP={ tasks:[], at:0, ok:false, busy:false, err:'', race:{}, keys:[], visto:{}, agDe:{}, timer:0, tick:0 };
const MP_IC={
  chama:'<path d="M8 1.8c.5 2.3 3.3 3.6 3.3 6.6A3.3 3.3 0 0 1 8 11.8a3.3 3.3 0 0 1-3.3-3.4c0-1.2.5-2.1 1.3-2.8.1.9.6 1.5 1.3 1.8-.2-2 .1-3.9.7-5.6z" stroke-linejoin="round"/><path d="M5.2 14.2h5.6" stroke-linecap="round"/>',
  bandeira:'<path d="M4 14V2.6M4 3.2h7.6L9.9 5.7l1.7 2.5H4" stroke-linecap="round" stroke-linejoin="round"/>',
  raio:'<path d="M8.9 1.8 3.6 9h3.9l-.7 5.2L12.4 7H8.3z" stroke-linejoin="round"/>',
  grade:'<rect x="2.4" y="2.4" width="4.6" height="4.6" rx="1"/><rect x="9" y="2.4" width="4.6" height="4.6" rx="1"/><rect x="2.4" y="9" width="4.6" height="4.6" rx="1"/><rect x="9" y="9" width="4.6" height="4.6" rx="1"/>',
  lista:'<path d="M5.5 4h8M5.5 8h8M5.5 12h8M2.5 4h.010M2.5 8h.010M2.5 12h.010" stroke-linecap="round"/>',
  seta:'<path d="m6 3.5 4.5 4.5L6 12.5" stroke-linecap="round" stroke-linejoin="round"/>',
};
function mpIc(k){ return `<svg class="semi mpi" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.45" aria-hidden="true">${MP_IC[k]||''}</svg>`; }
function mpVista(){ return lsGet('meu:vista')==='lista'?'lista':'projetos'; }
function mpAtivo(){ return mpVista()==='projetos'; }
function mpVistaHtml(){ const v=mpVista(); return `<div class="mpvista" role="tablist" aria-label="como ver o meu trabalho">${[['projetos','Por projeto','grade'],['lista','Lista','lista']].map(([k,l,i])=>`<button type="button" role="tab" data-mpvista="${k}" aria-selected="${k===v}">${mpIc(i)}<span>${l}</span></button>`).join('')}</div>`; }
function mpRepo(){ return (typeof state!=='undefined'&&state.repo)||''; }
function mpKey(t){ return t.repo+'\u0001'+t.id; }
function mpRef(t){ let i=MP.keys.findIndex(k=>k.repo===t.repo && k.id===t.id); if(i<0){ MP.keys.push({ repo:t.repo, id:t.id }); i=MP.keys.length-1; } return i; }
async function mpLoad(force){
  if(MP.busy || (!force && Date.now()-MP.at<3500)) return;
  MP.busy=true;
  try{ const r=await invokeQuiet('painel_progresso'); MP.tasks=Array.isArray(r)?r:[]; MP.ok=true; MP.err=''; }
  catch(e){ MP.err=String((e&&e.message)||e||'').slice(0,200); }
  MP.at=Date.now(); MP.busy=false;
  mpFestejos();
  if(typeof semAtiva==='function' && semAtiva()==='meu' && mpAtivo()) semPaint('meu');
}
// a leva de agentes que acabou de fechar (todos chegaram) ganha um aviso — uma vez, e só de quem o app VIU rodando
function mpFestejos(){
  const agora=Date.now();
  for(const t of MP.tasks){ if(!(t.agentes||[]).length) continue; const l=mpLeva(t.agentes, agora, !!t.busy), k=mpKey(t), antes=MP.visto[k];
    if(l) MP.visto[k]={ rod:l.rodando, ini:l.ini };
    if(l && antes && antes.rod>0 && antes.ini===l.ini && !l.rodando && !l.quietos && l.total>1 && typeof toast==='function') toast('Esquadrão completo — '+l.total+' agentes em '+mpDur(l.fim-l.ini)+' · '+mdTitle(t.title||''), 'ok'); }
}
function mpStChip(t){ const st=mpSt(t); return typeof stBadge==='function'?stBadge(st):esc(st); }
function mpQuando(ms){ if(!ms) return ''; const a=agoShort(ms); return a==='agora'?'agora':'há '+a; }
function mpBarsHtml(dias, rotulo){ const mx=Math.max(1, ...dias), D=['dom','seg','ter','qua','qui','sex','sáb'], hj=new Date().getDay();
  return `<span class="mpbars" role="img" aria-label="${escA(rotulo)}">${dias.map((n,i)=>`<i class="${n?'on':''}${i===6?' hoje':''}" style="--h:${n?Math.max(.22, n/mx).toFixed(2):0}" title="${escA(D[(hj-(6-i)+7)%7]+': '+nPl(n,'entrega'))}"></i>`).join('')}</span>`; }
function mpMarcosHtml(t){ const at=mpMarco(t), run=!!t.busy;
  return `<ol class="mpmarcos" aria-label="marcos da tarefa">${MP_MARCOS.map((m,i)=>`<li class="${i<at?'ok':i===at?'at'+(run?' run':''):''}"${i===at?' aria-current="step"':''}><i aria-hidden="true"></i><span>${m}</span></li>`).join('')}</ol>`; }
// ── a corrida dos agentes (a mesma no card da tarefa e na faixa do terminal)
function mpRaceHtml(key, ags, ocupada, o){
  o=o||{}; const agora=Date.now(), l=mpLeva(ags, agora, ocupada); if(!l) return '';
  const aberto=MP.race[key]!==undefined?MP.race[key]:(o.aberto!==undefined?o.aberto:l.rodando>0);
  const pct=l.total?l.feitos/l.total:0;
  const lanes=!aberto?'':`<ol class="mplanes">${l.ags.map(a=>{ const p=mpAgPct(a, l.med);
    const meta=[a.tipo&&a.tipo!=='general-purpose'?a.tipo:'', nPl(a.steps,'passo'), a.est==='feito'?mpDur(a.dur):''].filter(Boolean).join(' · ');
    const linha=a.est==='feito'?(a.said||'terminou'):a.est==='quieto'?('sem sinal '+mpQuando(a.last)+(a.doing?' · parou em: '+a.doing:'')):(a.doing||'começando…');
    return `<li class="mplane ${a.est}${p==null?' semmed':''}"><span class="mplane-pos" aria-hidden="true">${a.est==='feito'?a.pos+'º':a.est==='rodando'?'<i class="mplive"></i>':'–'}</span>`+
      `<div class="mplane-tx"><b>${esc(a.desc||'agente sem descrição')}</b><small>${esc(meta)}${a.est==='rodando'?`${meta?' · ':''}<span data-mpel="${a.start}"></span>`:''}</small></div>`+
      `<div class="mplane-track" role="progressbar" aria-valuemin="0" aria-valuemax="100"${p!=null?` aria-valuenow="${Math.round(p*100)}"`:''} aria-label="${escA((a.desc||'agente')+' — '+(a.est==='feito'?'terminou':a.est==='rodando'?'rodando':'sem sinal'))}"><i class="mplane-fill"${a.est==='rodando'&&l.med?` data-mpt0="${a.start}" data-mpmed="${Math.round(l.med)}"`:''} style="--p:${p==null?0:p.toFixed(3)}"></i><span class="mplane-flag">${mpIc('bandeira')}</span></div>`+
      `<span class="mplane-pct"${a.est==='rodando'&&l.med?` data-mppct0="${a.start}" data-mpmed="${Math.round(l.med)}"`:''}>${a.est==='feito'?'100%':p!=null&&a.est==='rodando'?'~'+Math.round(p*100)+'%':''}</span>`+
      `<p class="mplane-do">${a.est==='feito'?semIc('check'):'<span aria-hidden="true">›</span>'}<span>${esc(linha)}</span></p></li>`; }).join('')}</ol>`+
    `<p class="mprace-nota">${esc(l.med?'Previsão pela mediana '+(l.nMed===2?'dos 2':'dos '+l.nMed)+' que já terminaram nesta sessão ('+mpDur(l.med)+' cada).':'Sem previsão ainda: ela aparece quando 2 agentes desta sessão terminarem.')}${l.antes?' '+esc('Antes desta leva: '+nPl(l.antes,'agente')+'.'):''}</p>`;
  return `<div class="mprace${l.rodando?' viva':''}${aberto?' aberta':''}" data-mprace="${escA(key)}">`+
    `<button type="button" class="mprace-h" id="${escA(o.id||'mprc')}" data-mpracetg="${escA(key)}" aria-expanded="${aberto}"><span class="mprace-ic" aria-hidden="true">${mpIc('raio')}</span><span class="mprace-t">${l.total===1?'1 agente':l.total+' agentes'}</span>`+
    `<span class="mprace-s"${l.rodando&&l.chega?` data-mpchega="${l.chega}" data-mpbase="${escA(l.feitos+' de '+l.total+(l.feitos===1?' terminou':' terminaram'))}"`:''}>${esc(mpLevaTx(l))}</span>`+
    `<span class="mprace-bar" aria-hidden="true"><i style="--p:${pct.toFixed(3)}"></i></span><span class="mprace-pct">${Math.round(pct*100)}%</span><span class="mprace-ch" aria-hidden="true">${mpIc('seta')}</span></button>${lanes}</div>`;
}
function mpRowHtml(t, sec){
  const i=mpRef(t), tit=esc(mdTitle(t.title||'tarefa')), k=mpKey(t);
  if(sec==='rodando'){
    const p=mpProgresso(t), rit=mpRitmo(t), temAg=(t.agentes||[]).length>0;
    const cab=rit==='trabalhando'?(p.base==='historico'?`<span class="mpt-pct" title="${escA('estimativa: tempo gasto contra o costume deste projeto')}">~${Math.round(p.aprox*100)}%</span>`:p.pct==null?'<span class="mpt-pct sem">sem previsão</span>':`<span class="mpt-pct">${Math.round(p.pct*100)}%</span>`):`<span class="mpt-tag">${rit==='livre'?'IA livre no terminal':'sem processo rodando'}</span>`;
    return `<div class="mpt run ${rit}" data-mpk="${i}"><div class="mpt-go" id="mpgo${i}" role="button" tabindex="0" data-mpabrir="${i}" aria-label="${escA('abrir '+mdTitle(t.title||'tarefa'))}">`+
      `<div class="mpt-l1">${rit==='trabalhando'?'<i class="mplive" aria-hidden="true"></i>':'<i class="mpdot" aria-hidden="true"></i>'}<b class="mpt-t">${tit}</b>${cab}</div>`+
      (rit!=='trabalhando'?'':p.base==='historico'?`<div class="mpt-bar faixa${p.passou?' passou':''}" role="img" aria-label="${escA(mpProgressoTx(p))}" style="--lo:${p.pLo.toFixed(3)};--hi:${p.pHi.toFixed(3)}"><b aria-hidden="true"></b><i style="--p:${p.pos.toFixed(3)}"></i></div>`
        :`<div class="mpt-bar${p.pct==null?' semmed':''}${p.passou?' passou':''}" role="progressbar" aria-valuemin="0" aria-valuemax="100"${p.pct!=null?` aria-valuenow="${Math.round(p.pct*100)}"`:''} aria-label="progresso pela previsão"><i style="--p:${p.pct==null?0:p.pct.toFixed(3)}"></i></div>`)+
      (rit==='trabalhando'?
        `<p class="mpt-eta" title="${escA(mpProgressoDeOnde(p))}">${esc(mpProgressoTx(p))}<small>${esc(mpProgressoDeOnde(p))}</small></p>`:'')+
      mpMarcosHtml(t)+(t.lastText?`<p class="mpt-do"><span aria-hidden="true">›</span><span>${esc(t.lastText)}</span><time>${esc(mpQuando(t.lastTs))}</time></p>`:'')+`</div>`+
      (temAg?mpRaceHtml(k, t.agentes, !!t.busy, { id:'mprc'+i }):'')+`</div>`;
  }
  const sub=sec==='voce'&&t.lastText?`<p class="mpt-sub">${esc(t.lastText)}</p>`:'';
  return `<div class="mpt ${sec}" data-mpk="${i}"><div class="mpt-go" id="mpgo${i}" role="button" tabindex="0" data-mpabrir="${i}" aria-label="${escA('abrir '+mdTitle(t.title||'tarefa'))}"><div class="mpt-l1"><b class="mpt-t">${tit}</b>${sec==='fila'||sec==='feita'?'':mpStChip(t)}<time>${esc(mpQuando(sec==='feita'?t.finishedAt:(t.lastTs||t.createdAt)))}</time></div>${sub}</div></div>`;
}
const MP_SEC=[['voce','Precisa de você',9],['rodando','Rodando',9],['revisar','Pra revisar',3],['fila','Na fila',2]];
function mpCardHtml(g, ord){
  const res=[g.voce.length?nPl(g.voce.length,'precisa de você','precisam de você'):'', g.rodando.length?g.rodando.length+' rodando':'', g.revisar.length?g.revisar.length+' pra revisar':''].filter(Boolean).join(' · ')||(g.fila.length?nPl(g.fila.length,'na fila','na fila'):'nada em aberto');
  const secs=MP_SEC.map(([k,l,max])=>{ const L=g[k]; if(!L.length) return ''; const tudo=!!MP.race['mais:'+g.repo+':'+k], vis=tudo?L:L.slice(0,max);
    return `<section class="mpsec s-${k}"><h3><i aria-hidden="true"></i>${l}<span>${L.length}</span></h3>${vis.map(t=>mpRowHtml(t, k)).join('')}${L.length>vis.length?`<button type="button" class="mpmais" data-mpmais="${escA(g.repo+':'+k)}">mais ${L.length-vis.length}</button>`:''}</section>`; }).join('');
  const d7=g.feitas.length, ult=g.feitas.slice(0,2);
  const pe=`<footer class="mpc-pe"><div class="mpc-pe1">${mpBarsHtml(g.dias, 'entregas por dia nos últimos 7 dias')}<span><b>${d7}</b> ${d7===1?'entrega':'entregas'} em 7 dias</span></div>${ult.length?`<div class="mpc-ult">${ult.map(t=>`<div class="mpt feita" data-mpk="${mpRef(t)}"><div class="mpt-go" id="mpgo${mpRef(t)}" role="button" tabindex="0" data-mpabrir="${mpRef(t)}" aria-label="${escA('abrir '+mdTitle(t.title||''))}"><div class="mpt-l1">${semIc('check')}<b class="mpt-t">${esc(mdTitle(t.title||''))}</b><time>${esc(mpQuando(t.finishedAt))}</time></div></div></div>`).join('')}</div>`:''}</footer>`;
  return `<article class="mpc${g.ativo?' ativo':''}${g.voce.length?' pede':''}" style="--pc:${projColor(g.repo)};order:${ord||0}" aria-label="${escA('projeto '+g.proj)}">`+
    `<header class="mpc-h"><span class="mpc-dot" aria-hidden="true"></span><h2>${esc(g.proj||pathBase(g.repo))}</h2>${g.ativo?'<span class="mpc-tag">aberto</span>':`<button type="button" class="mpc-go" data-mpproj="${escA(g.repo)}" aria-label="${escA('abrir o projeto '+g.proj)}">abrir${mpIc('seta')}</button>`}<p class="mpc-res">${esc(res)}</p></header>`+
    (secs||`<p class="mpc-vazio">${semIc('check')} Nada em aberto neste projeto.</p>`)+pe+`</article>`;
}
function mpHtml(){
  const agora=Date.now(), q=(typeof meuQ!=='undefined'&&meuQ)||'';
  if(!MP.at && !MP.busy) mpLoad(true); // só a 1ª leitura sai daqui (render nunca dispara leitura em laço); o resto é do mpLaco
  const todas=MP.tasks, vis=q?todas.filter(t=>mpBate(t, q)):todas;
  const P=mpPlacar(todas, agora), G=mpGrupos(vis, mpRepo(), agora), vivos=G.filter(g=>!g.parado), parados=G.filter(g=>g.parado);
  const hr=new Date().getHours(), oi=hr<12?'Bom dia':hr<18?'Boa tarde':'Boa noite';
  const seqTx=P.seq.n?(P.seq.hoje?'a de hoje já conta':'entregue hoje pra manter'):'começa na próxima entrega';
  const tile=(cls, ic, n, l, sub)=>`<div class="mptile ${cls}"><span class="mptile-ic" aria-hidden="true">${ic}</span><b class="mptile-n">${n}</b><span class="mptile-l">${l}</span><small>${sub}</small></div>`;
  const placar=`<section class="mpplacar" aria-label="placar de hoje">`+
    tile('t-run'+(P.rodando?' on':''), P.rodando?'<i class="mplive"></i>':mpIc('raio'), P.rodando, P.rodando===1?'tarefa rodando agora':'tarefas rodando agora', P.sub?esc(nPl(P.sub,'sub-agente trabalhando','sub-agentes trabalhando')):(P.rodando?'sem sub-agentes agora':'nenhum agente trabalhando'))+
    tile('t-voce'+(P.voce?' on':''), semIc('ask'), P.voce, P.voce===1?'precisa de você':'precisam de você', P.revisar?esc(nPl(P.revisar,'pronta pra revisar','prontas pra revisar')):'nada esperando revisão')+
    tile('t-hoje'+(P.hoje?' on':''), semIc('check'), P.hoje, P.hoje===1?'entrega hoje':'entregas hoje', esc(P.d7+' em 7 dias')+mpBarsHtml(P.dias, 'entregas por dia, todos os projetos'))+
    tile('t-seq'+(P.seq.n?' on':''), mpIc('chama'), P.seq.n, P.seq.n===1?'dia seguido com entrega':'dias seguidos com entrega', esc(seqTx))+`</section>`;
  let corpo;
  if(!MP.ok) corpo=MP.err?emptyHtml({ icon:'alert', title:'Não consegui ler os projetos', help:MP.err }):`<div class="mpgrid" aria-busy="true"><div class="mpcol"><div class="mpc mpc-sk"></div></div><div class="mpcol"><div class="mpc mpc-sk"></div></div></div>`;
  else if(!vivos.length) corpo=emptyHtml({ icon:'inbox', title:q?'Nada com “'+q+'”.':'Nada em aberto em nenhum projeto', help:q?'Busque pelo título da tarefa ou pelo nome do projeto.':'Crie uma demanda pra começar — ela aparece aqui, no card do projeto.' });
  else{ const C=mpColunas(vivos), col=k=>`<div class="mpcol">${C[k].map(x=>mpCardHtml(x.g, x.i)).join('')}</div>`;
    corpo=`<div class="mpgrid${vivos.length===1?' um':''}">${col(0)}${C[1].length?col(1):''}</div>`; }
  const par=parados.length?`<p class="mpparados"><b>${nPl(parados.length,'projeto parado','projetos parados')}</b> (nada em aberto, nenhuma entrega em 7 dias): ${parados.map(g=>`<button type="button" class="mpparado" data-mpproj="${escA(g.repo)}">${esc(g.proj||pathBase(g.repo))}</button>`).join('')}</p>`:'';
  return `<div class="sempg meupg mp"><header class="mph"><div class="mph-t"><p class="mph-e">Meu trabalho · ${esc(semHojeTx())}</p><h1>${oi}.</h1></div>`+
    `<div class="mph-a">${mpVistaHtml()}<label class="meuq">${semIc('search')}<input id="meuQ" type="search" placeholder="Buscar tarefa ou projeto" value="${escA(q)}" aria-label="buscar nas minhas tarefas" autocomplete="off" spellcheck="false"></label>`+
    `</div></header>${placar}${corpo}${par}</div>`;
}
function mpAbrir(i){ const k=MP.keys[+i]; if(!k) return; if(k.repo===mpRepo()){ if(typeof openWorkspace==='function') openWorkspace(k.id); } else if(typeof switchToProjectTask==='function') switchToProjectTask(k.repo, k.id); }
function mpWire(pg){
  pg.querySelectorAll('[data-mpvista]').forEach(b=>b.onclick=()=>{ lsSet('meu:vista', b.dataset.mpvista); if(typeof meuQ!=='undefined') meuQ=''; pg.__html=''; semPaint('meu'); if(mpAtivo()) mpLoad(true); });
  pg.querySelectorAll('[data-mpabrir]').forEach(el=>{ el.onclick=()=>mpAbrir(el.dataset.mpabrir); el.onkeydown=e=>{ if(e.key==='Enter'||e.key===' '){ e.preventDefault(); mpAbrir(el.dataset.mpabrir); } }; });
  pg.querySelectorAll('[data-mpproj]').forEach(b=>b.onclick=async()=>{ try{ if(window.switchProject) await window.switchProject(b.dataset.mpproj); }catch(_){ } mpLoad(true); });
  pg.querySelectorAll('[data-mpracetg]').forEach(b=>b.onclick=()=>{ const k=b.dataset.mpracetg; MP.race[k]=b.getAttribute('aria-expanded')!=='true'; semPaint('meu'); }); // o foco volta pelo id (semPaint)
  pg.querySelectorAll('[data-mpmais]').forEach(b=>b.onclick=()=>{ MP.race['mais:'+b.dataset.mpmais]=true; semPaint('meu'); });
  mpTick();
}
// o que depende do relógio (tempo decorrido, raia andando, "falta ~") muda no lugar, sem repintar a tela
function mpTick(){
  if(typeof document==='undefined' || document.hidden) return;
  const agora=Date.now(), put=(el, tx)=>{ if(el.__tx!==tx){ el.__tx=tx; el.textContent=tx; } };
  document.querySelectorAll('[data-mpel]').forEach(el=>put(el, 'há '+mpDur(agora-(+el.dataset.mpel||agora))));
  document.querySelectorAll('[data-mpt0]').forEach(el=>{ const p=Math.min(.95, Math.max(0, (agora-(+el.dataset.mpt0||agora))/(+el.dataset.mpmed||1))).toFixed(3); if(el.__p!==p){ el.__p=p; el.style.setProperty('--p', p); } });
  document.querySelectorAll('[data-mppct0]').forEach(el=>put(el, '~'+Math.round(Math.min(.95, Math.max(0, (agora-(+el.dataset.mppct0||agora))/(+el.dataset.mpmed||1)))*100)+'%'));
  document.querySelectorAll('[data-mpchega]').forEach(el=>{ const f=(+el.dataset.mpchega||0)-agora; put(el, el.dataset.mpbase+' · '+(f<=0?'os que faltam já passaram do tempo dos outros':mpFaltaTx(f/MP_MIN))); });
}
// laço: só com a tela na frente (Meu trabalho por projeto) ou com a faixa de agentes de um terminal visível
function mpLaco(){
  if(typeof document==='undefined' || document.hidden) return;
  if(typeof semAtiva==='function' && semAtiva()==='meu' && mpAtivo()) mpLoad(false);
  agFaixaBusca(); tlProgBusca();
}
// ── o progresso da própria tarefa em cima do terminal (16/12: com um agente só a conversa não mostrava nem % nem previsão)
function tlProgSlot(t){ const h=tlProgHtml(t); return `<div class="agfaixa tlprog" id="tlProg" data-task="${escA(t.id)}">${h}</div>`; }
function tlProgHtml(t){
  const d=MP.tasks.find(x=>x.id===t.id && x.repo===mpRepo()); if(!d || mpFim(t) || MP_REV_ST.includes(t.status)) return '';
  const viva=typeof fwIsWorking==='function'?fwIsWorking(t):!!t.busy; if(!viva && !MP_RUN_ST.includes(t.status)) return '';
  const p=mpProgresso(d), n=p.pct!=null?p.pct:p.aprox, pc=n==null?'':(p.base==='historico'?'~':'')+Math.round(n*100)+'%', m=MP_MARCOS[mpMarco(d)]||'Começando';
  return `<div class="tlprog-l${viva?' viva':''}" title="${escA(mpProgressoTx(p)+' · '+mpProgressoDeOnde(p))}">${viva?'<i class="mplive" aria-hidden="true"></i>':'<i class="mpdot" aria-hidden="true"></i>'}<b class="tlprog-m">${esc(viva?m:'Parada em '+m.toLowerCase())}</b>`+
    `<div class="mpt-bar${n==null?' semmed':''}${p.passou?' passou':''}" role="progressbar" aria-valuemin="0" aria-valuemax="100"${n!=null?` aria-valuenow="${Math.round(n*100)}"`:''} aria-label="progresso estimado da tarefa"><i style="--p:${(n||0).toFixed(3)}"></i></div>`+
    (pc?`<span class="mpt-pct">${pc}</span>`:'')+`<span class="tlprog-t">${esc(mpMinTx(p.feito)+' de trabalho · '+mpRestaTx(p))}</span></div>`;
}
function tlProgPaint(t){ const el=$id('tlProg'); if(!el || el.dataset.task!==t.id) return; const h=tlProgHtml(t); if(el.__html!==h){ el.__html=h; el.innerHTML=h; } }
async function tlProgBusca(){
  const el=$id('tlProg'); if(!el || !el.parentElement || !el.parentElement.offsetParent) return;
  if(Date.now()-MP.at>=12000) await mpLoad(false); // lê todos os projetos: aqui basta de vez em quando
  const t=((typeof state!=='undefined'&&state.tasks)||[]).find(x=>x.id===el.dataset.task); if(t) tlProgPaint(t);
}
// ── a faixa de agentes em cima do terminal da tarefa
function agFaixaSlot(t){ return `<div class="agfaixa" id="tlAgentes" data-task="${escA(t.id)}">${agFaixaHtml(t)}</div>`; }
function agFaixaHtml(t){ const d=MP.agDe[t.id]; if(!d || !d.ags.length) return ''; return mpRaceHtml('tl:'+t.id, d.ags, !!t.busy, { id:'mprctl' }); }
function agFaixaPaint(t){ const el=$id('tlAgentes'); if(!el || !el.isConnected || el.dataset.task!==t.id) return; const h=agFaixaHtml(t); if(el.__html===h) return;
  const foco=document.activeElement && el.contains(document.activeElement); el.__html=h; el.innerHTML=h; if(foco){ const n=el.querySelector('[data-mpracetg]'); if(n) n.focus(); } mpTick(); }
async function agFaixaBusca(){
  const el=$id('tlAgentes'); if(!el || !el.isConnected || !el.parentElement || !el.parentElement.offsetParent) return; /* vazia a faixa some (display:none): quem diz se o terminal está na tela é o pai */ const id=el.dataset.task, d=MP.agDe[id];
  if(d && (d.busy || Date.now()-d.at<2500)) return;
  MP.agDe[id]=Object.assign(d||{ ags:[] }, { busy:true });
  try{ const r=await invokeQuiet('painel_agentes', { taskId:id }); MP.agDe[id]={ ags:Array.isArray(r)?r:[], at:Date.now(), busy:false }; }
  catch(_){ MP.agDe[id]={ ags:(d&&d.ags)||[], at:Date.now(), busy:false }; }
  const t=((typeof state!=='undefined'&&state.tasks)||[]).find(x=>x.id===id); if(t) agFaixaPaint(t);
}
if(typeof window!=='undefined' && typeof document!=='undefined'){
  // abrir/fechar a faixa do terminal: um ouvinte só, no documento — a aba da tarefa repinta o próprio HTML e levaria o handler junto
  document.addEventListener('click', e=>{ const b=e.target && e.target.closest && e.target.closest('#tlAgentes [data-mpracetg]'); if(!b) return;
    MP.race[b.dataset.mpracetg]=b.getAttribute('aria-expanded')!=='true'; const el=$id('tlAgentes'), t=((typeof state!=='undefined'&&state.tasks)||[]).find(x=>x.id===el.dataset.task); if(t){ el.__html=null; agFaixaPaint(t); const n=el.querySelector('[data-mpracetg]'); if(n) n.focus(); } });
  MP.timer=setInterval(mpLaco, 4000); MP.tick=setInterval(mpTick, 1000);
  document.addEventListener('visibilitychange', ()=>{ if(!document.hidden){ mpLaco(); mpTick(); } });
}
