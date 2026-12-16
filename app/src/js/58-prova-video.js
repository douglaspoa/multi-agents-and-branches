// VÍDEO DA PROVA (16/12, pedido do dono: "gostaria de poder também gravar um vídeo da prova, fica bem mais fácil de
// visualizar os testes"). Grava SÓ a área da Prévia (ou do Navegador da aba): o app pede quadros do próprio conteúdo
// (prova_quadro), desenha num canvas e o gravador do WebKit monta o vídeo. Sem permissão de gravação de tela, sem
// programa a mais e sem pegar o resto do Mac. O arquivo cai em .cardume/artifacts e vale como prova, igual ao print.
// @pv-puro-inicio (testado em app/tests/prova-video.test.mjs)
const PV_FPS=8, PV_MAX_S=90, PV_BITS=680000, PV_LADO=1280; // 90 s nesse ritmo fica abaixo dos 8 MB que sobem pro PR
function pvTempo(s){ s=Math.max(0, Math.floor(+s||0)); return Math.floor(s/60)+':'+String(s%60).padStart(2,'0'); }
/** tamanho do vídeo: cabe em PV_LADO no lado maior e é sempre par (o codificador exige). */
function pvTamanho(w, h){ const k=Math.min(1, PV_LADO/Math.max(w, h, 1)), par=n=>Math.max(2, Math.round(n*k/2)*2); return { w:par(w), h:par(h) }; }
/** o quadro inteiro dentro do vídeo, centralizado (a prévia pode mudar de tamanho no meio). */
function pvEncaixa(iw, ih, W, H){ const k=Math.min(W/iw, H/ih), w=Math.round(iw*k), h=Math.round(ih*k); return { x:Math.round((W-w)/2), y:Math.round((H-h)/2), w, h }; }
function pvTipo(ok){ return ['video/mp4;codecs=avc1','video/mp4','video/webm;codecs=vp8','video/webm'].find(t=>{ try{ return ok(t); }catch(_){ return false; } })||''; }
// @pv-puro-fim
const PV={ on:null };
function pvGravando(chave){ return !!PV.on && (!chave || PV.on.chave===chave); }
function pvPinta(){
  document.querySelectorAll('[data-pvrec]').forEach(b=>{ const on=pvGravando(b.dataset.pvrec), s=on?Math.floor((Date.now()-PV.on.ini)/1000):0;
    const tx=on?(PV.on.fim?'salvando…':'parar '+pvTempo(s)):'gravar vídeo'; b.classList.toggle('gravando', on); b.setAttribute('aria-pressed', String(on)); b.setAttribute('aria-label', on?'parar e salvar o vídeo da prova':'gravar vídeo da prova');
    b.title=on?'para e salva o vídeo nas provas da tarefa':'grava a prévia em vídeo (até '+PV_MAX_S+' s) e salva nas provas da tarefa'; const sp=b.querySelector('span'); if(sp && sp.textContent!==tx) sp.textContent=tx; });
}
function pvBtnHtml(chave, cls){ return `<button type="button" class="${cls} pvrec" data-pvrec="${escA(chave)}" aria-pressed="false" aria-label="gravar vídeo da prova" title="grava a prévia em vídeo (até ${PV_MAX_S} s) e salva nas provas da tarefa"><i aria-hidden="true"></i><span>gravar vídeo</span></button>`; }
function pvImg(b64){ return new Promise((ok,no)=>{ const i=new Image(); i.onload=()=>ok(i); i.onerror=()=>no(new Error('quadro ilegível')); i.src='data:image/jpeg;base64,'+b64; }); }
function pvB64(blob){ return new Promise((ok,no)=>{ const r=new FileReader(); r.onload=()=>ok(String(r.result).split(',')[1]||''); r.onerror=()=>no(r.error); r.readAsDataURL(blob); }); }
/** o: { chave, taskId, alvo:()=>({rect}|{label}|null) } — alvo null = a prévia saiu da tela: para e salva o que já tem. */
async function pvComeca(o){
  if(PV.on){ toast('já tem um vídeo sendo gravado','info'); return false; }
  const g=PV.on={ chave:o.chave, taskId:o.taskId, ini:Date.now(), quadros:0, partes:[], fim:false };
  try{
    if(typeof MediaRecorder==='undefined' || !HTMLCanvasElement.prototype.captureStream) throw new Error('este sistema não grava vídeo — use o print');
    const tipo=pvTipo(t=>MediaRecorder.isTypeSupported(t)); if(!tipo) throw new Error('este sistema não grava vídeo — use o print');
    const a=o.alvo(); if(!a) throw new Error('a prévia não está visível');
    const im=await pvImg(await invoke('prova_quadro', a)), cv=document.createElement('canvas'), tam=pvTamanho(im.naturalWidth, im.naturalHeight); cv.width=tam.w; cv.height=tam.h;
    const cx=cv.getContext('2d'), desenha=(i)=>{ const r=pvEncaixa(i.naturalWidth, i.naturalHeight, tam.w, tam.h); if(r.x||r.y){ cx.fillStyle='black'; cx.fillRect(0,0,tam.w,tam.h); } cx.drawImage(i, r.x, r.y, r.w, r.h); g.quadros++; };
    const st=cv.captureStream(PV_FPS), rec=new MediaRecorder(st, { mimeType:tipo, videoBitsPerSecond:PV_BITS });
    rec.ondataavailable=(e)=>{ if(e.data && e.data.size) g.partes.push(e.data); };
    const parou=new Promise((ok,no)=>{ rec.onstop=ok; rec.onerror=(e)=>no((e&&e.error)||new Error('a gravação falhou')); }); parou.catch(()=>{ g.fim=true; });
    rec.start(1000); g.ini=Date.now(); desenha(im); pvPinta(); if(o.aoComecar) o.aoComecar();
    let falhas=0;
    while(!g.fim && Date.now()-g.ini<PV_MAX_S*1000){
      const t0=Date.now(), al=o.alvo(); if(!al){ g.motivo='a prévia saiu da tela'; break; }
      try{ desenha(await pvImg(await invoke('prova_quadro', al))); falhas=0; }catch(e){ if(++falhas>=5) throw e; }
      pvPinta(); await new Promise(r=>setTimeout(r, Math.max(10, 1000/PV_FPS-(Date.now()-t0))));
    }
    if(!g.fim && !g.motivo) g.motivo='chegou no limite de '+PV_MAX_S+' s';
    g.fim=true; pvPinta(); if(rec.state!=='inactive') rec.stop(); await parou; st.getTracks().forEach(t=>t.stop());
    const r=await invoke('prova_video_salva', { taskId:o.taskId, dados:await pvB64(new Blob(g.partes, { type:tipo })) });
    toast((g.motivo?g.motivo+' — ':'')+'vídeo salvo nas provas: '+r.name, 'ok'); if(typeof fwInvalidate==='function') fwInvalidate(o.taskId);
    return r;
  }catch(e){ showErr(e, 'Não consegui gravar o vídeo da prova'); return false; }
  finally{ PV.on=null; pvPinta(); if(o.aoFim) o.aoFim(); }
}
function pvPara(){ if(PV.on) PV.on.fim=true; pvPinta(); }
// Prévia da tarefa
function pvPrevia(taskId){
  if(pvGravando('nv:'+taskId)) return pvPara();
  const st=nvSt(taskId); if(!st.frame){ toast('abra a página primeiro','info'); return; }
  return pvComeca({ chave:'nv:'+taskId, taskId, alvo:()=>{ const f=st.frame; if(!f || !f.isConnected || !f.offsetParent) return null; const fr=f.getBoundingClientRect();
    const rect=nvShotRect({ left:Math.max(0,fr.left), top:Math.max(0,fr.top), right:Math.min(innerWidth,fr.right), bottom:Math.min(innerHeight,fr.bottom) }, { x:0, y:0, w:fr.width, h:fr.height }); return rect?{ rect }:null; },
    aoComecar:()=>{ try{ st.frame.focus(); }catch(_){ } } });
}
// Navegador / documento da aba (mesmos alvos do "anexar como prova")
function pvAba(tabId, taskId, btn){
  return pvComeca({ chave:'cv:'+tabId, taskId, alvo:()=>{ const b=btn.isConnected?btn:document.querySelector('[data-pvrec="cv:'+CSS.escape(tabId)+'"]'), pane=b&&b.closest('.cvpane'), body=pane&&pane.querySelector(':scope > .cvpb'); if(!body || !body.offsetParent) return null;
    const nat=NAT.views[tabId]; if(nat && nat.open) return { label:nat.label }; const r=body.getBoundingClientRect(), x=Math.max(0,Math.ceil(r.left)), y=Math.max(0,Math.ceil(r.top)), w=Math.floor(Math.min(innerWidth,r.right)-x), h=Math.floor(Math.min(innerHeight,r.bottom)-y); return w<8||h<8?null:{ rect:{ x, y, w, h } }; } });
}
document.addEventListener('click', async(e)=>{ const b=e.target.closest&&e.target.closest('[data-pvrec]'); if(!b) return; e.stopPropagation(); const k=b.dataset.pvrec;
  if(pvGravando(k)) return pvPara(); if(k.startsWith('nv:')) return pvPrevia(k.slice(3));
  const tabId=k.slice(3), map={}; TABS.forEach(t=>{ map[t.id]=t; }); const tid=cvProofTarget(tabId, SPL.ids, map)||await cvPickTask(b); if(tid) pvAba(tabId, tid, b); });
