// Roteiro curto: fotografa o Meu trabalho como ele É (o "antes" do redesenho por projeto). Sem conferências.
(async()=>{
const R=(l)=>invokeQuiet('e2e_report',{ line:String(l) }).catch(()=>{});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
const until=async(fn,ms=30000,step=250)=>{ const t0=Date.now(); while(Date.now()-t0<ms){ try{ const v=await fn(); if(v) return v; }catch(_){ } await sleep(step); } return null; };
try{
  await until(()=>(state.tasks||[]).length>=8, 60000); await R('BOOT '+(state.tasks||[]).length+' tarefas');
  semIr('meu'); await sleep(2000); await R('SHOT antes-meu-trabalho'); await sleep(1200);
  for(const k of ['rodando','feita']){ const b=document.querySelector('[data-meutab="'+k+'"]'); if(b){ b.click(); await sleep(700); await R('SHOT antes-meu-'+k); await sleep(1200); } }
}catch(e){ await R('ERRO roteiro '+(e&&e.message)); }
await R('FIM');
})();
