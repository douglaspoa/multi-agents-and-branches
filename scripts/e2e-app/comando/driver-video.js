// só o VÍDEO DA PROVA: E2E_DRIVER=scripts/e2e-app/comando/driver-video.js bash scripts/e2e-app/comando/e2e-comando.sh
// (o harness cobra as partes do Comando que este roteiro não roda: aqui valem as linhas "vídeo:")
(async()=>{ const R=l=>invokeQuiet('e2e_report',{ line:String(l) }).catch(()=>{}), sleep=ms=>new Promise(r=>setTimeout(r,ms));
const ok=(n,c,x)=>R((c?'OK   ':'FALHA ')+n+(x?' · '+String(x).slice(0,300):'')), until=async(f,ms)=>{ const t=Date.now(); while(Date.now()-t<ms){ try{ const v=f(); if(v) return v; }catch(_){ } await sleep(150); } return null; };
try{ await until(()=>(state.tasks||[]).length>=3, 60000); openWorkspace('t3'); await sleep(1500); await fwSetMode('previa'); await sleep(1500);
  const btn=()=>document.querySelector('[data-pvrec="nv:t3"]'); await ok('vídeo: o botão aparece na Prévia', !!await until(btn, 8000));
  await nvGo('t3','http://127.0.0.1:4191/animado.html','skiphealth'); const fr=await until(()=>nvSt('t3').frame, 15000); await sleep(2500); await ok('vídeo: a página abriu na Prévia', !!fr, nvSt('t3').err||'');
  await R('NOTA visível='+!!(btn()&&btn().offsetParent)+' gravador='+(typeof MediaRecorder)+' tipo='+pvTipo(t=>MediaRecorder.isTypeSupported(t)));
  btn().click(); await until(()=>PV.on&&PV.on.quadros>3, 12000); await sleep(2500); await ok('vídeo: gravando, o botão vira parar com o tempo', /parar 0:0\d/.test(btn().textContent), btn().textContent); await R('SHOT video-gravando'); await sleep(3500);
  const q=PV.on?PV.on.quadros:0, seg=PV.on?(Date.now()-PV.on.ini)/1000:0; btn().click(); await until(()=>!PV.on, 15000); await ok('vídeo: ritmo de quadros dá pra acompanhar', q/seg>=3, q+' quadros em '+seg.toFixed(1)+' s');
  await ok('vídeo: salvou e avisou', [...document.querySelectorAll('.toast')].some(t=>/vídeo salvo nas provas: browser-\d+\.(mp4|webm)/.test(t.textContent)), [...document.querySelectorAll('.toast')].map(t=>t.textContent).join(' | '));
  await loadArtifacts('t3', 'running'); const a=((artifactsCache.t3||{}).list||[]).find(x=>/^browser-\d+\.(mp4|webm)$/.test(x.name)); await ok('vídeo: entra na lista de provas', !!a, a&&a.name);
  if(a){ const h=document.createElement('div'); h.style.cssText='position:fixed;inset:60px;z-index:99999'; h.innerHTML=artVideoHtml('t3', a.name); document.body.appendChild(h); const v=h.querySelector('video'); v.muted=true;
    const m=await until(()=>v.readyState>=2||v.error, 10000); let toca=false; try{ await v.play(); await sleep(1500); toca=v.currentTime>.5; }catch(e){ await R('NOTA play '+e); } await ok('vídeo: toca dentro do app', !!m && !v.error && toca, v.videoWidth+'x'+v.videoHeight+' · '+v.duration+' s · em '+v.currentTime.toFixed(1)); await R('SHOT video-tocando'); await sleep(1200); h.remove(); }
  /* sair da Prévia no meio: para e salva o que já tem, sem travar */
  btn().click(); await until(()=>PV.on&&PV.on.quadros>6, 12000); await fwSetMode('conversa'); await ok('vídeo: sair da Prévia para e salva sozinho', !!await until(()=>!PV.on, 15000) && [...document.querySelectorAll('.toast')].some(t=>/saiu da tela — vídeo salvo/.test(t.textContent)), [...document.querySelectorAll('.toast')].map(t=>t.textContent).join(' | '));
}catch(e){ await R('ERRO '+String((e&&e.stack)||e).replace(/\s+/g,' ').slice(0,300)); } await R('FIM'); })();
