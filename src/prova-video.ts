// VÍDEO DA PROVA NA WEB — o agente grava o fluxo que ele mesmo construiu, navegando na tela.
// Três peças: (1) o navegador do agente (Playwright MCP) sobe com a gravação ligada e a regra diz QUANDO gravar;
// (2) o portão da entrega cobra o vídeo quando a prova tem print de tela; (3) o arquivo vira H.264 quando a
// máquina tem ffmpeg, pra tocar em qualquer Mac e no navegador de quem abre o PR.
import { execFile } from "node:child_process";
import { closeSync, existsSync, openSync, readSync, readdirSync, renameSync, rmSync, statSync } from "node:fs";
import { delimiter, join } from "node:path";

export const VIDEO_RE = /\.(mp4|m4v|mov|webm)$/i;
export const IMAGE_RE = /\.(png|jpe?g|webp|gif)$/i;
/** Onde o vídeo fica (relativo à worktree) e onde o agente explica quando não deu pra gravar. */
export const VIDEO_FILE = ".cardume/artifacts/proof-video.mp4";
export const VIDEO_WHY = "proof-video.md";
export const WEB_VIDEO_GAP = "faltou o vídeo da prova";

/** Argumentos a mais do Playwright MCP: as ferramentas de vídeo (browser_start_video/browser_stop_video) vêm no grupo devtools. */
export const BROWSER_VIDEO_ARGS = ["--caps", "devtools"];

/** Regra pro agente que TEM o navegador (mcp__playwright__*): gravar é um passo do roteiro, não um pedido solto. */
export function browserVideoRule(videoPath: string): string {
  return " VÍDEO DA PROVA (OBRIGATÓRIO quando você prova na tela): com tudo funcionando, GRAVE você navegando pelo que construiu. " +
    `1) chame mcp__playwright__browser_start_video com filename "${videoPath}", size {"width":1280,"height":720} e cursor true; ` +
    "2) faça o fluxo principal do começo ao resultado, na ordem em que uma pessoa usaria (abrir a tela, clicar, preencher, ver o resultado), em até ~60 s; " +
    "3) chame mcp__playwright__browser_stop_video e confira que o arquivo existe e não está vazio; " +
    "4) cite o arquivo no evidence de cada requisito de tela, junto do print. " +
    "Grave só o fluxo que funciona, depois de pronto — não as tentativas. Nunca mostre senha ou chave no vídeo. " +
    `Se a gravação falhar, escreva o erro literal em .cardume/artifacts/${VIDEO_WHY} e siga com os prints — sem vídeo e sem esse arquivo a entrega volta pra você.`;
}

/** Texto pra QUALQUER IA no terminal (com ou sem o navegador do Starfork) e pro pedido de prova sob demanda. */
export const WEB_VIDEO =
  "Em app web, além do print, GRAVE UM VÍDEO CURTO de você navegando pelo fluxo principal (até ~60 s, devagar o bastante pra um humano acompanhar) em `" + VIDEO_FILE + "`: " +
  "se você tem as ferramentas mcp__playwright__browser_start_video e browser_stop_video, use-as (filename com esse caminho, size 1280x720, cursor true); " +
  "senão, com Playwright, use `recordVideo: { dir, size: { width: 1280, height: 720 } }` no newContext e `slowMo` de ~300 ms, feche o context e copie o arquivo pra esse caminho (ou .webm). " +
  "Cite o arquivo no evidence do requisito. Use só o que o projeto ou a máquina já tem; se não der pra gravar, escreva o motivo (o erro literal) em `.cardume/artifacts/" + VIDEO_WHY + "` e siga com o print. " +
  "Nunca mostre senha ou chave no vídeo.";

type Req = { req?: string; status?: string; evidence?: string[] };

/**
 * Lacuna do vídeo numa tarefa WEB: algum requisito "done" foi provado com PRINT de tela que existe, e não há
 * nenhum vídeo nos artefatos nem a explicação de por que não deu. Prova sem tela (só teste/texto) não é cobrada.
 */
export function webVideoGaps(list: Req[], mediaOk: (e: string) => boolean, hasVideo: boolean, hasWhy: boolean): string[] {
  if (hasVideo || hasWhy) return [];
  const done = (Array.isArray(list) ? list : []).filter((r) => r && r.status === "done");
  const ev = (r: Req) => (Array.isArray(r.evidence) ? r.evidence : []).map(String);
  if (done.some((r) => ev(r).some((e) => VIDEO_RE.test(e) && mediaOk(e)))) return [];
  if (!done.some((r) => ev(r).some((e) => IMAGE_RE.test(e) && mediaOk(e)))) return [];
  return [`${WEB_VIDEO_GAP}: a prova tem print da tela, mas nenhum vídeo de você navegando pelo fluxo — grave em ${VIDEO_FILE} e cite no evidence (se não der pra gravar, escreva o motivo em .cardume/artifacts/${VIDEO_WHY})`];
}

/** Vídeos (não vazios) na pasta de artefatos — a raiz e um nível de subpasta. */
export function videosIn(artDir: string): string[] {
  const out: string[] = [];
  const walk = (dir: string, depth: number) => {
    let names: string[] = [];
    try { names = readdirSync(dir); } catch { return; }
    for (const n of names) {
      if (n.startsWith("_") || n === "node_modules") continue;
      const p = join(dir, n);
      let st;
      try { st = statSync(p); } catch { continue; }
      if (st.isDirectory()) { if (depth < 1) walk(p, depth + 1); }
      else if (st.isFile() && st.size > 0 && VIDEO_RE.test(n)) out.push(p);
    }
  };
  walk(artDir, 0);
  return out;
}
/** O agente explicou por que não gravou? (arquivo com texto de verdade) */
export function videoWhyExists(artDir: string): boolean {
  try { return statSync(join(artDir, VIDEO_WHY)).size > 10; } catch { return false; }
}

/** O MP4 é AV1 (o que o Chrome do Playwright grava)? Lê só as pontas do arquivo atrás da marca `av01`. */
export function isAv1(file: string): boolean {
  if (!/\.(mp4|m4v)$/i.test(file)) return false;
  let fd = -1;
  try {
    const size = statSync(file).size;
    fd = openSync(file, "r");
    const chunk = 256 * 1024;
    const has = (pos: number) => { const b = Buffer.alloc(Math.min(chunk, size)); const n = readSync(fd, b, 0, b.length, Math.max(0, pos)); return b.subarray(0, n).includes("av01"); };
    return has(0) || (size > chunk && has(size - chunk));
  } catch { return false; } finally { if (fd >= 0) try { closeSync(fd); } catch { /* já fechou */ } }
}
/** ffmpeg que a máquina JÁ tem (o app aberto pelo Finder não herda o PATH do Homebrew). "" = não tem. */
export function ffmpegBin(env: NodeJS.ProcessEnv = process.env): string {
  const dirs = [...String(env.PATH ?? "").split(delimiter).filter(Boolean), "/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];
  for (const d of dirs) { const p = join(d, process.platform === "win32" ? "ffmpeg.exe" : "ffmpeg"); if (existsSync(p)) return p; }
  return "";
}
/**
 * Troca os MP4 em AV1 por H.264 (toca em qualquer Mac e navegador). Melhor esforço: sem ffmpeg, ou se a conversão
 * falhar, o arquivo original fica como está. Devolve quantos converteu.
 */
export async function normalizeVideos(artDir: string, bin: string = ffmpegBin()): Promise<number> {
  if (!bin) return 0;
  let n = 0;
  for (const f of videosIn(artDir)) {
    if (!isAv1(f)) continue;
    const tmp = f.replace(/\.(mp4|m4v)$/i, ".h264-tmp.mp4");
    const ok = await new Promise<boolean>((res) => {
      execFile(bin, ["-v", "error", "-y", "-i", f, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-movflags", "+faststart", "-an", tmp], { timeout: 120_000 }, (err) => res(!err));
    });
    try {
      if (ok && statSync(tmp).size > 0) { renameSync(tmp, f); n++; } else rmSync(tmp, { force: true });
    } catch { try { rmSync(tmp, { force: true }); } catch { /* nada */ } }
  }
  return n;
}
