import test from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { BROWSER_VIDEO_ARGS, browserVideoRule, isAv1, normalizeVideos, VIDEO_FILE, videosIn, videoWhyExists, WEB_VIDEO, WEB_VIDEO_GAP, webVideoGaps } from "./prova-video.ts";

const ok = (e: string) => !/sumiu/.test(e);

test("vídeo da prova: cobra quando a prova tem print de tela e nenhum vídeo", () => {
  const comPrint = [{ req: "A tela de pedidos lista os pedidos", status: "done", evidence: ["proof.png", "tests.md"] }];
  const g = webVideoGaps(comPrint, ok, false, false);
  assert.equal(g.length, 1);
  assert.ok(g[0].startsWith(WEB_VIDEO_GAP) && g[0].includes(VIDEO_FILE) && g[0].includes("proof-video.md"), "diz onde gravar e a saída quando não dá");
  assert.deepEqual(webVideoGaps(comPrint, ok, true, false), [], "tem vídeo na pasta");
  assert.deepEqual(webVideoGaps(comPrint, ok, false, true), [], "explicou por que não gravou");
  assert.deepEqual(webVideoGaps([{ req: "x", status: "done", evidence: ["proof.png", "fluxo.webm"] }], ok, false, false), [], "vídeo citado no evidence");
});

test("vídeo da prova: prova sem tela não é cobrada", () => {
  assert.deepEqual(webVideoGaps([{ req: "A API devolve 404", status: "done", evidence: ["tests.md"] }], ok, false, false), []);
  assert.deepEqual(webVideoGaps([{ req: "tela", status: "done", evidence: ["proof-sumiu.png"] }], ok, false, false), [], "print que não existe cai na regra geral, não aqui");
  assert.deepEqual(webVideoGaps([{ req: "tela", status: "blocked", evidence: ["proof.png"] }], ok, false, false), [], "só requisito provado conta");
  assert.deepEqual(webVideoGaps([], ok, false, false), []);
  assert.deepEqual(webVideoGaps(null as never, ok, false, false), []);
});

test("vídeo da prova: acha os vídeos da pasta e a explicação", () => {
  const d = mkdtempSync(join(tmpdir(), "sf-video-"));
  assert.deepEqual(videosIn(d), []);
  assert.equal(videoWhyExists(d), false);
  writeFileSync(join(d, "vazio.mp4"), "");
  writeFileSync(join(d, "proof.png"), "x");
  assert.deepEqual(videosIn(d), [], "arquivo vazio não conta");
  mkdirSync(join(d, "sub"));
  writeFileSync(join(d, "proof-video.mp4"), "....ftypisom....av01....");
  writeFileSync(join(d, "sub", "fluxo.webm"), "abc");
  assert.equal(videosIn(d).length, 2);
  writeFileSync(join(d, "proof-video.md"), "curto");
  assert.equal(videoWhyExists(d), false, "explicação precisa de texto");
  writeFileSync(join(d, "proof-video.md"), "O Chrome não abriu: erro ENOENT ao iniciar o navegador.");
  assert.equal(videoWhyExists(d), true);
  assert.equal(isAv1(join(d, "proof-video.mp4")), true);
  assert.equal(isAv1(join(d, "sub", "fluxo.webm")), false);
  assert.equal(isAv1(join(d, "nao-existe.mp4")), false);
});

test("vídeo da prova: sem ffmpeg, ou com conversão que falha, o arquivo fica como está", async () => {
  const d = mkdtempSync(join(tmpdir(), "sf-video-"));
  const f = join(d, "proof-video.mp4");
  writeFileSync(f, "....ftypisom....av01....");
  assert.equal(await normalizeVideos(d, ""), 0);
  assert.equal(await normalizeVideos(d, "/usr/bin/false"), 0);
  assert.equal(readFileSync(f, "utf8"), "....ftypisom....av01....");
  assert.deepEqual(videosIn(d), [f], "não sobra arquivo temporário");
});

test("vídeo da prova: a regra do navegador manda gravar com as ferramentas certas", () => {
  assert.deepEqual(BROWSER_VIDEO_ARGS, ["--caps", "devtools"]);
  const r = browserVideoRule("/w/.cardume/artifacts/proof-video.mp4");
  for (const s of ["mcp__playwright__browser_start_video", "mcp__playwright__browser_stop_video", "/w/.cardume/artifacts/proof-video.mp4", "proof-video.md", "OBRIGATÓRIO", "senha"]) assert.ok(r.includes(s), s);
  for (const s of ["browser_start_video", "recordVideo", VIDEO_FILE, "proof-video.md"]) assert.ok(WEB_VIDEO.includes(s), s);
});
