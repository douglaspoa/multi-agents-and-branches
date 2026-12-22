import test from 'node:test'; import assert from 'node:assert/strict'; import fs from 'node:fs';
const JS=fs.readFileSync(new URL('../src/js/58-prova-video.js', import.meta.url),'utf8');
const P=new Function(JS.slice(JS.indexOf('// @pv-puro-inicio'), JS.indexOf('// @pv-puro-fim'))+'return { PV_MAX_S, PV_BITS, pvTempo, pvTamanho, pvEncaixa, pvTipo };')();
test('vídeo da prova: tamanho par, encaixe, tempo e formato', () => {
  assert.deepEqual(P.pvTamanho(2560,1601), { w:1280, h:800 }); const t=P.pvTamanho(333,777); assert.ok(t.w%2===0 && t.h%2===0);
  assert.deepEqual(P.pvEncaixa(400,800,1280,800), { x:440, y:0, w:400, h:800 });
  assert.equal(P.pvTempo(75), '1:15'); assert.equal(P.pvTipo(x=>x==='video/webm'), 'video/webm'); assert.equal(P.pvTipo(()=>false), '');
  assert.ok(P.PV_MAX_S*P.PV_BITS/8 < 8*1024*1024, 'o vídeo mais longo cabe no limite das provas do PR');
});
test('vídeo da prova: botão na Prévia e no Navegador, script carregado', () => {
  const r=f=>fs.readFileSync(new URL('../src/'+f, import.meta.url),'utf8');
  assert.match(r('js/57-navegador.js'), /pvBtnHtml\('nv:'/); assert.match(r('js/58-canvas.js'), /pvBtnHtml\('cv:'/); assert.match(r('index.html'), /58-prova-video\.js/);
});
