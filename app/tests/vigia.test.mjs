// VIGIA DE PRs: as regras puras da tela (selo, fila, comentário, pedido de tarefa, leitura do repositório colado).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const src = readFileSync(new URL('../src/js/88-vigia.js', import.meta.url), 'utf8');
const V = new Function(src.slice(src.indexOf('// @vigia-puro-inicio'), src.indexOf('// @vigia-puro-fim')) + '\nreturn { vgFrase, vgGithub, vgVeredito, vgLista, vgConta, vgSelo, vgFila, vgComentario, vgPedidoTarefa, vgSlug, VG_VAGAS, vgBusca, vgFiltra, vgCabem, vgRelatorio, vgRelNome, vgOrdena, vgAutoTx, vgProblema, vgAlerta, vgAlertas, vgAlertaTx, vgMudancasMd, vgFiltra, vgBusca, vgFeitosFiltra, vgFeitoTx, vgGrupos, vgProjNumeros };')();
const A = [
  { gravidade: 'critica', tipo: 'seguranca', titulo: 'SQL montado com texto do usuário', arquivo: 'src/pedidos.ts', linha: 42, explicacao: 'O filtro entra direto na consulta.', confirmado: true, prova: 'node .vigia-prova/sql.js → devolveu pedidos de outro cliente', correcao: 'Use parâmetros ($1).' },
  { gravidade: 'media', tipo: 'qualidade', titulo: 'Erro engolido no catch', arquivo: 'src/frete.ts', linha: 10, explicacao: 'O catch vazio esconde a falha.', confirmado: false, prova: '', correcao: 'Propague o erro.' },
  { gravidade: 'baixa', tipo: 'uso-indevido', titulo: 'Promise sem await', arquivo: 'src/log.ts', linha: 3, explicacao: 'x', confirmado: false, prova: '', correcao: '' },
];
const PR = { slug: 'minha-org/loja-web', number: 31, title: 'Filtro por cliente', resumo: 'O PR adiciona o filtro.', revisadoSha: 'abcdef1234567', achados: A, estado: 'pronto' };

test('contagem e selo de um PR', () => {
  assert.deepEqual(V.vgConta(A), { critica: 1, alta: 0, media: 1, baixa: 1, total: 3, provados: 1 });
  assert.deepEqual(V.vgSelo(PR), { tx: '3 achados · pior: crítica', tom: 'bad' });
  assert.deepEqual(V.vgSelo({ estado: 'pronto', achados: [] }), { tx: 'nada encontrado', tom: 'ok' });
  assert.deepEqual(V.vgSelo({ estado: 'pronto', achados: [A[1]] }), { tx: '1 achado · pior: média', tom: 'warn' });
  assert.equal(V.vgSelo({ estado: 'fila', desatualizado: true }).tx, 'commit novo — na fila');
  assert.equal(V.vgSelo({ estado: 'rascunho' }).tom, 'mute');
  assert.equal(V.vgSelo({ estado: 'erro' }).tom, 'bad');
});

test('fila: tudo o que espera revisão, do número maior pro menor — sem teto por dia', () => {
  const prs = [{ number: 1, estado: 'pronto' }, { number: 2, estado: 'fila', updatedAt: '2026-12-09T12:00:00Z' }, { number: 3, estado: 'fila', updatedAt: '2026-12-09T09:00:00Z' }, { number: 4, estado: 'rascunho' }, { number: 5, estado: 'erro' }];
  assert.deepEqual(V.vgFila(prs).map(p => p.number), [3, 2], 'erro e rascunho nunca entram; número maior primeiro');
  assert.deepEqual(V.vgFila([{ number: 551, estado: 'fila', updatedAt: '2026-01-01' }, { number: 1360, estado: 'fila', updatedAt: '2026-12-10' }, { number: 320, estado: 'fila', updatedAt: '2025-01-01' }, { number: 1359, estado: 'fila', updatedAt: '2026-12-09' }]).map(p => p.number), [1360, 1359, 551, 320], 'do PR mais novo pro mais antigo, pelo número');
  const muitos = Array.from({ length: 60 }, (_, k) => ({ number: k + 1, estado: 'fila', updatedAt: '2026-12-09T' + String(k % 24).padStart(2, '0') + ':00:00Z' }));
  assert.equal(V.vgFila(muitos).length, 60, 'os 60 entram: não existe mais limite por dia');
  assert.ok(!/VG_TETO_DIA|teto de \d+ revis/.test(src), 'o teto saiu do código');
});

test('comentário pro PR: só os achados marcados, prova só quando rodou, e o aviso de conferir', () => {
  const c = V.vgComentario(PR, [0, 1]);
  assert.match(c, /^### Revisão do Vigia de PRs/); assert.match(c, /\*\*Em resumo:\*\* 2 problemas pra corrigir\./); assert.match(c, /\*\*1\. SQL montado com texto do usuário\*\* \(crítica\) — `src\/pedidos\.ts:42`\nO filtro entra direto na consulta\.\n\n\*\*Como corrigir:\*\* Use parâmetros/, 'título, onde, UMA frase e a correção — nessa ordem, sem bloco técnico no meio');
  assert.match(c, /Prova que rodou[\s\S]*devolveu pedidos de outro cliente/); assert.match(c, /\*\*2\. Erro engolido no catch\*\* \(média\)/); assert.match(c, /<details><summary>Detalhe técnico e a prova<\/summary>/, 'o detalhe técnico vai recolhido');
  assert.match(c, /Lido no código — não foi executado/); assert.doesNotMatch(c, /Promise sem await/, 'o desmarcado não vai');
  assert.match(c, /commit `abcdef123`/); assert.match(c, /pode haver falso positivo/);
  assert.equal(V.vgComentario(PR, []), '', 'sem nada marcado não há comentário');
  const tudo = V.vgComentario(PR, null);
  assert.match(tudo, /2 problemas pra corrigir · 1 detalhe pequeno/); assert.match(tudo, /<summary>1 detalhe pequeno \(não impede o merge\)<\/summary>\n\n- \*\*Promise sem await\*\*/, 'achado baixo vai junto e recolhido no fim');
  const longo = V.vgComentario(Object.assign({}, PR, { veredito: 'x '.repeat(400), achados: [Object.assign({}, A[0], { emUmaFrase: 'Dá pra ler pedidos de outro cliente.', explicacao: 'p '.repeat(900) })] }), null);
  assert.match(longo, /\) — `src\/pedidos\.ts:42`\nDá pra ler pedidos de outro cliente\.\n/, 'a frase simples da IA vem antes de tudo');
  assert.ok(longo.split('<details>')[0].length < 900, 'o que aparece sem abrir nada é curto, por mais longa que seja a explicação: ' + longo.split('<details>')[0].length);
});

test('pedido de tarefa pro Comando diz o projeto, o PR e cada correção', () => {
  const t = V.vgPedidoTarefa(PR, [0]);
  assert.match(t, /no projeto loja-web/); assert.match(t, /PR #31 \(Filtro por cliente\)/); assert.match(t, /1\) \[crítica\] SQL montado.*src\/pedidos\.ts:42.*Use parâmetros/);
});

test('repositório colado: dono/repo ou o endereço do GitHub — e mais nada', () => {
  assert.equal(V.vgSlug('minha-org/loja-web'), 'minha-org/loja-web');
  assert.equal(V.vgSlug(' https://github.com/minha-org/loja-web/pull/31 '), 'minha-org/loja-web');
  assert.equal(V.vgSlug('git@github.com:minha-org/loja-web.git'), 'minha-org/loja-web');
  for (const ruim of ['', 'loja-web', 'a/b/c', '../etc', 'a/b;rm -rf', 'https://gitlab.com/a/b', 'a b/c']) assert.equal(V.vgSlug(ruim), '', ruim);
});

const LISTA = [PR,
  { slug: 'minha-org/loja-web', number: 12, title: 'Ajuste no rodapé', autor: 'bruno', base: 'main', estado: 'pronto', revisadoEm: 1, revisadoSha: '1112223334', achados: [], resumo: 'Só troca texto.' },
  { slug: 'minha-org/loja-web', number: 14, title: 'Carrinho novo', autor: 'ana', base: 'develop', estado: 'fila' },
  { slug: 'minha-org/loja-api', number: 312, title: 'Paginação dos pedidos', autor: 'caio', base: 'main', estado: 'erro', erro: 'x' }];

test('pesquisa: por número, por repositório#número, pelo endereço, por palavra do título/autor/arquivo', () => {
  const n = (q) => V.vgBusca(LISTA, q).map(p => p.number);
  assert.deepEqual(n(''), [31, 12, 14, 312]);
  assert.deepEqual(n('#31'), [31], 'com # é o número exato');
  assert.deepEqual(n('12'), [12], 'número solto: exato (312 não entra só por conter 12)');
  assert.deepEqual(n('minha-org/loja-web#14'), [14]);
  assert.deepEqual(n('https://github.com/Minha-Org/loja-api/pull/312/files'), [312]);
  assert.deepEqual(n('carrinho'), [14]); assert.deepEqual(n('ANA'), [14]); assert.deepEqual(n('BRUNO rodapé'), [12]); assert.deepEqual(n('loja-web ana'), [14], 'todas as palavras têm que bater');
  assert.deepEqual(n('pedidos.ts'), [31], 'acha pelo arquivo de um achado'); assert.deepEqual(n('develop'), [14]);
  assert.deepEqual(n('não existe'), []);
});

test('filtro de estado e quantas revisões cabem nas 4 vagas', () => {
  const n = (f) => V.vgFiltra(LISTA, f).map(p => p.number);
  assert.deepEqual(n('todos'), [31, 12, 14, 312]); assert.deepEqual(n('achados'), [31]); assert.deepEqual(n('graves'), [31]); assert.deepEqual(n('espera'), [14, 312]);
  assert.equal(V.VG_VAGAS, 4);
  assert.equal(V.vgCabem(0, 7), 4); assert.equal(V.vgCabem(3, 7), 1); assert.equal(V.vgCabem(4, 7), 0); assert.equal(V.vgCabem(1, 2), 2); assert.equal(V.vgCabem(9, 2), 0);
});

test('relatório: resumo, tabela dos PRs, achados do mais grave pro menos, só o que ficou marcado', () => {
  const md = V.vgRelatorio(LISTA, { 'minha-org/loja-web#31': [0, 1] }, '2026-12-09 15:30');
  assert.match(md, /^# Vigia de PRs — problemas encontrados/);
  assert.match(md, /Gerado em 2026-12-09 15:30 · 2 PRs revisados · 2 achados \(1 crítica, 1 média; 1 com prova executada\)/);
  assert.match(md, /\| minha-org\/loja-web #31 \| Filtro por cliente \| \? \| 2 \| crítica \|/); assert.match(md, /\| minha-org\/loja-web #12 \| Ajuste no rodapé \| bruno \| 0 \| nada encontrado \|/);
  assert.ok(md.indexOf('### 1. [crítica · segurança] SQL montado') < md.indexOf('### 2. [média · qualidade] Erro engolido'));
  assert.doesNotMatch(md, /Promise sem await/, 'o achado desmarcado fica de fora');
  assert.match(md, /`src\/pedidos\.ts:42` · provado \(a prova rodou\)/); assert.match(md, /suspeita \(não foi executada\)/); assert.match(md, /\*\*Como corrigir:\*\*/);
  assert.match(md, /Nada encontrado neste PR\./);
  assert.match(md, /## Ainda não revisados\n\n- minha-org\/loja-web #14 — Carrinho novo\n- minha-org\/loja-api #312/);
  assert.match(md, /pode haver falso positivo/);
  const um = V.vgRelatorio([PR], {}, ''); assert.doesNotMatch(um, /\| PR \| Título/, 'um PR só: sem tabela'); assert.match(um, /Promise sem await/, 'sem marcação: entram todos');
  assert.equal(V.vgRelNome([PR], '2026-12-09 15:30'), 'vigia-loja-web-pr31-202612091530'); assert.equal(V.vgRelNome(LISTA, '2026-12-09 15:30'), 'vigia-4-prs-202612091530');
});

// A fila de verdade (o trecho da tela), com um motor falso que só termina quando o teste manda.
function fila(prs, cfg) {
  const pend = {}, log = [];
  const stubs = `const VG={ prs:PRS, rodando:{}, espera:[], sel:{}, aberto:{}, cfg:{ repos:CFG } }; const VG_VAGAS=4; let pico=0;
    const vgChave=p=>p.slug+'#'+p.number, vgPr=k=>VG.prs.find(x=>vgChave(x)===k)||null, vgNRodando=()=>Object.keys(VG.rodando).length, vgSelecionados=()=>VG.prs.filter(p=>VG.sel[vgChave(p)]);
    const vgErro=e=>String((e&&e.message)||e||''), vgContaUma=()=>{ LOG.push('conta'); }, vgPaint=()=>{ pico=Math.max(pico, vgNRodando()); }, toast=(t)=>LOG.push('toast:'+t), showErr=()=>{}, pushNotif=()=>{}, nPl=(n,a,b)=>n+' '+(n===1?a:b);
    const invoke=(cmd,a)=>{ if(cmd==='vigia_parar'){ LOG.push('parar:'+a.chave); return Promise.resolve(true); } if(cmd==='vigia_publicar'){ LOG.push('publica:'+a.slug+'#'+a.number+'@'+a.sha); return Promise.resolve(Object.assign({}, VG.prs.find(x=>x.number===a.number), { autoFez:'aprovou', autoSha:a.sha })); } LOG.push('revisa:'+a.slug+'#'+a.number+'@'+a.vaga); return new Promise((ok,no)=>{ PEND[a.slug+'#'+a.number]={ ok, no, vaga:a.vaga }; }); };`;
  const puro = src.slice(src.indexOf('// @vigia-puro-inicio'), src.indexOf('// @vigia-puro-fim')), tela = src.slice(src.indexOf('// @vigia-fila-inicio'), src.indexOf('// @vigia-fila-fim'));
  const F = new Function('PRS', 'CFG', 'PEND', 'LOG', 'setTimeout', puro.replace('const VG_VAGAS = 4;', '') + stubs + tela + '\nreturn { VG, vgEnfileira, vgRevisarMarcados, vgRevisarAgora, vgParar, pico:()=>pico };')(prs, cfg || [], pend, log, (f) => { f(); });
  return { ...F, pend, log };
}
const tique = () => new Promise(r => setImmediate(r));
const SEIS = () => [1, 2, 3, 4, 5, 6].map(n => ({ slug: 'o/r', number: n, title: 'PR ' + n, estado: 'fila' }));

test('fila: 6 PRs marcados → 4 começam, cada um numa vaga; quando um termina, o próximo entra; nunca mais de 4', async () => {
  const prs = SEIS(), f = fila(prs); prs.forEach(p => { f.VG.sel['o/r#' + p.number] = true; });
  f.vgRevisarMarcados(); await tique();
  assert.deepEqual(Object.keys(f.pend).sort(), ['o/r#3', 'o/r#4', 'o/r#5', 'o/r#6'], 'os de número maior primeiro'); assert.deepEqual(Object.values(f.pend).map(x => x.vaga).sort(), [0, 1, 2, 3], 'uma vaga pra cada');
  assert.equal(f.VG.espera.length, 2);
  f.pend['o/r#5'].ok({ slug: 'o/r', number: 5, estado: 'pronto', achados: [] }); await tique();
  assert.ok(f.pend['o/r#2'], 'o próximo (#2) entrou quando o #5 acabou'); assert.equal(f.pend['o/r#2'].vaga, 1, 'na vaga que ficou livre'); assert.equal(f.VG.prs[4].estado, 'pronto');
  f.pend['o/r#6'].no(new Error('caiu a rede')); await tique();
  assert.equal(f.VG.prs[5].estado, 'erro'); assert.match(f.VG.prs[5].erro, /caiu a rede/); assert.ok(f.pend['o/r#1'], 'erro de um não trava a fila');
  for (const k of ['o/r#4', 'o/r#3', 'o/r#2', 'o/r#1']) f.pend[k].ok({ slug: 'o/r', number: +k.split('#')[1], estado: 'pronto', achados: [] });
  await tique(); await tique();
  assert.deepEqual(f.VG.rodando, {}); assert.equal(f.VG.espera.length, 0); assert.equal(f.pico(), 4, 'o máximo ao mesmo tempo foi 4');
  assert.ok(!f.log.includes('conta'), 'revisão pedida pela pessoa não entra na conta das automáticas do dia');
});

test('fila: o mesmo PR não entra duas vezes; parar esvazia a espera; PR mergeado no meio some; a automática entra na conta do dia', async () => {
  const prs = SEIS(), f = fila(prs);
  assert.equal(f.vgEnfileira(['o/r#1', 'o/r#1', 'o/r#99'], false), 1, 'repetido e inexistente ficam de fora'); await tique();
  assert.equal(f.vgEnfileira(['o/r#1'], true), 0, 'já está rodando');
  f.vgEnfileira(['o/r#2', 'o/r#3', 'o/r#4', 'o/r#5', 'o/r#6'], false); await tique();
  assert.equal(f.VG.espera.length, 2); f.vgParar(); assert.equal(f.VG.espera.length, 0); assert.ok(f.log.includes('parar:null'));
  f.pend['o/r#1'].ok({ slug: 'o/r', number: 1, estado: 'pronto', achados: [] }); await tique(); assert.ok(f.log.includes('conta'));
  f.pend['o/r#6'].no('VIGIA_STOPPED'); await tique(); assert.equal(f.VG.prs.find(p => p.number === 6).estado, 'fila', 'parado volta pra fila, sem erro');
  f.pend['o/r#5'].no('VIGIA_FECHADO'); await tique(); assert.ok(!f.VG.prs.some(p => p.number === 5), 'mergeado durante a revisão sai da lista');
  f.pend['o/r#4'].no('VIGIA_CHEIO'); await tique(); assert.ok(f.log.filter(l => l.startsWith('revisa:o/r#4')).length >= 2, 'motor sem vaga: tenta de novo, não vira erro');
});

test('ordem da lista: pelo número do PR, do maior pro menor', () => {
  assert.deepEqual(V.vgOrdena(LISTA).map(p => p.number), [312, 31, 14, 12]);
  assert.deepEqual(V.vgOrdena([{ slug: 'b/x', number: 7 }, { slug: 'a/x', number: 7 }, { slug: 'a/x', number: 70 }]).map(p => p.slug + '#' + p.number), ['a/x#70', 'a/x#7', 'b/x#7']);
});

test('automático: o que aparece no cartão', () => {
  assert.equal(V.vgAutoTx({ autoFez: 'aprovou', autoSha: 'a', revisadoSha: 'a' }), 'aprovado pelo Vigia');
  assert.equal(V.vgAutoTx({ autoFez: 'comentou', autoSha: 'a', revisadoSha: 'a' }), 'comentado pelo Vigia');
  assert.equal(V.vgAutoTx({ autoFez: 'aprovou', autoSha: 'a', revisadoSha: 'b' }), '', 'aprovação de um commit antigo não aparece como se valesse pro novo');
  assert.equal(V.vgAutoTx({ autoFez: 'nada', autoMotivo: 'o GitHub não deixa aprovar o próprio PR' }), 'não aprovado: é um PR seu');
  assert.equal(V.vgAutoTx({ autoFez: 'nada', autoMotivo: 'nada encontrado — sem comentário' }), ''); assert.equal(V.vgAutoTx({}), '');
});

test('automático: só publica onde a pessoa ligou, só de revisão limpa do commit atual, e o resultado vai pro cartão', async () => {
  const prs = SEIS(), f = fila(prs, [{ slug: 'o/r', auto: 'aprovar' }]);
  f.vgEnfileira(['o/r#1', 'o/r#2', 'o/r#3'], false); await tique();
  f.pend['o/r#1'].ok({ slug: 'o/r', number: 1, estado: 'pronto', achados: [], revisadoSha: 'aaa1' });
  f.pend['o/r#2'].ok({ slug: 'o/r', number: 2, estado: 'erro', erro: 'sem json', revisadoSha: 'aaa2' });
  f.pend['o/r#3'].ok({ slug: 'o/r', number: 3, estado: 'fila', desatualizado: true, achados: [], revisadoSha: 'aaa3' });
  await tique(); await tique();
  assert.deepEqual(f.log.filter(l => l.startsWith('publica:')), ['publica:o/r#1@aaa1'], 'erro e commit velho não publicam');
  assert.equal(f.VG.prs[0].autoFez, 'aprovou');
  const g = fila(SEIS(), [{ slug: 'o/r', auto: '' }]);
  g.vgEnfileira(['o/r#1'], false); await tique(); g.pend['o/r#1'].ok({ slug: 'o/r', number: 1, estado: 'pronto', achados: [], revisadoSha: 'aaa1' }); await tique(); await tique();
  assert.equal(g.log.filter(l => l.startsWith('publica:')).length, 0, 'desligado: nada vai pro GitHub');
});

const MUD = (av, extra) => Object.assign({ titulo: 'Teto de exportação', arquivo: 'app/config.py', linha: 4, antes: '1.000 linhas', depois: '100.000 linhas', motivo: '', avaliacao: av, porque: 'Ninguém explicou.' }, extra || {});
const PRA = (n, o) => Object.assign({ slug: 'minha-org/loja-api', number: n, title: 'PR ' + n, autor: 'ana', base: 'main', estado: 'pronto', revisadoSha: 'sha' + n, achados: [], mudancas: [] }, o || {});

test('alerta: PR com problema fica em alerta até a pessoa ler ESTA revisão; commit novo com problema alerta de novo', () => {
  assert.equal(V.vgAlerta(PRA(1)), false, 'PR limpo não alerta');
  assert.equal(V.vgAlerta(PRA(1, { achados: [{ gravidade: 'baixa', titulo: 'nome' }] })), false, 'só achado baixo não alerta');
  assert.equal(V.vgAlerta(PRA(1, { mudancas: [MUD('faz-sentido')] })), false, 'mudança explicada e coerente não alerta');
  for (const o of [{ achados: [{ gravidade: 'media', titulo: 'x' }] }, { achados: [{ gravidade: 'critica', titulo: 'x' }] }, { mudancas: [MUD('arriscada')] }, { mudancas: [MUD('sem-justificativa')] }]) assert.equal(V.vgAlerta(PRA(1, o)), true, JSON.stringify(o).slice(0, 60));
  const p = PRA(2, { achados: [{ gravidade: 'alta', titulo: 'IDOR' }] });
  assert.equal(V.vgAlerta(Object.assign({}, p, { lidoSha: 'sha2' })), false, 'lido: sai do alerta');
  assert.equal(V.vgAlerta(Object.assign({}, p, { lidoSha: 'sha2', revisadoSha: 'outro' })), true, 'revisão de commit novo com problema: volta');
  assert.equal(V.vgAlerta(PRA(3, { revisadoSha: '', achados: [{ gravidade: 'alta', titulo: 'x' }] })), false, 'sem revisão não há alerta');
  assert.equal(V.vgAlerta(Object.assign({}, p, { estado: 'fila', desatualizado: true })), true, 'esperando a revisão do commit novo, o alerta do anterior continua');
});

test('alertas: o mais grave primeiro; o resumo diz quantos de cada e mostra as 3 linhas piores, com as regras', () => {
  const L = [
    PRA(10, { achados: [{ gravidade: 'media', titulo: 'm' }] }),
    PRA(11, { achados: [{ gravidade: 'critica', titulo: 'SQL injection', arquivo: 'a.py', linha: 3 }, { gravidade: 'alta', titulo: 'IDOR' }, { gravidade: 'media', titulo: 'erro engolido' }, { gravidade: 'baixa', titulo: 'nome' }], mudancas: [MUD('arriscada', { titulo: 'Membro pode apagar' }), MUD('sem-justificativa')] }),
    PRA(12, { mudancas: [MUD('arriscada')] }), PRA(13), PRA(14, { achados: [{ gravidade: 'alta', titulo: 'a' }], lidoSha: 'sha14' }),
  ];
  assert.deepEqual(V.vgAlertas(L).map(p => p.number), [11, 12, 10]);
  const t = V.vgAlertaTx(L[1]);
  assert.deepEqual(t.etiquetas.map(e => e.tx), ['1 crítica', '1 alta', '1 regra mudou com risco', '1 média', '1 regra mudou sem explicação']);
  assert.deepEqual(t.linhas.map(l => l.tx), ['SQL injection', 'IDOR', 'Regra: Membro pode apagar (1.000 linhas → 100.000 linhas)']);
  assert.equal(t.linhas[0].onde, 'a.py:3'); assert.equal(t.mais, 2);
  assert.equal(V.vgSelo(L[2]).tx, '1 mudança de regra pra olhar'); assert.equal(V.vgSelo(L[2]).tom, 'bad');
  assert.deepEqual(V.vgFiltra(L, 'alertas').map(p => p.number), [10, 11, 12]); assert.deepEqual(V.vgFiltra(L, 'regras').map(p => p.number), [11, 12]);
  assert.deepEqual(V.vgBusca(L, 'membro apagar').map(p => p.number), [11], 'a pesquisa acha pela mudança de regra');
});

test('mudança de regra: vai pro comentário e pro relatório com antes → depois, o que o autor disse e a avaliação', () => {
  const p = PRA(20, { resumo: 'Sobe o teto.', mudancas: [MUD('sem-justificativa'), MUD('faz-sentido', { titulo: 'Sessão 30 → 60 min', motivo: 'Chamado SUP-412', antes: '30 min', depois: '60 min', porque: 'Coerente.' })], cobertura: { alterados: 4, lidos: 4, naoVistos: [], conferido: ['rotas'] }, contraprova: 'feita', descartados: [{ titulo: 'x', motivo: 'y' }], revisadoEm: 1 });
  const c = V.vgComentario(p, null);
  assert.match(c, /Regras que mudaram — pode explicar o motivo\?/); assert.match(c, /1 mudança de regra pra explicar/); assert.match(c, /\*\*Teto de exportação\*\*: era _1\.000 linhas_, virou _100\.000 linhas_/); assert.match(c, /Não achei o motivo na descrição nem nos commits/); assert.doesNotMatch(c, /não encontrei|nada encontrado/i, 'comentário de regra nunca diz que não achou nada');
  assert.ok(!/Sessão 30/.test(c), 'a mudança que faz sentido não vai pro comentário no PR');
  assert.equal(V.vgComentario(PRA(21, { mudancas: [MUD('faz-sentido')] }), null), '', 'nada a dizer → sem comentário');
  const r = V.vgRelatorio([p], {}, '09/12/2026 10:00');
  assert.match(r, /### Mudanças de regra/); assert.match(r, /Sessão 30 → 60 min.*faz sentido/); assert.match(r, /O autor disse: Chamado SUP-412/);
  assert.match(r, /leu 4 de 4 arquivos alterados.*contraprova feita \(1 suspeita\(s\) descartada\(s\)\)/);
});

test('o que ele fez sozinho: filtra por ação e pesquisa por número, autor, título e repositório', () => {
  const H = [{ fez: 'aprovou', slug: 'minha-org/loja-api', number: 320, title: 'Anexos dos pedidos', autor: 'caio', graves: 0, medios: 0, baixos: 1, regras: 0 }, { fez: 'comentou', slug: 'minha-org/loja-web', number: 141, title: 'Ajuste no rodapé', autor: 'bruno', graves: 1, medios: 2, baixos: 0, regras: 1 }, { fez: 'aprovou', slug: 'minha-org/loja-web', number: 150, title: 'Cupom', autor: 'ana', graves: 0, medios: 0, baixos: 0, regras: 0 }];
  assert.deepEqual(V.vgFeitosFiltra(H, 'aprovou', '').map(x => x.number), [320, 150]); assert.deepEqual(V.vgFeitosFiltra(H, 'comentou', '').map(x => x.number), [141]);
  assert.deepEqual(V.vgFeitosFiltra(H, 'todos', 'loja-web ana').map(x => x.number), [150]); assert.deepEqual(V.vgFeitosFiltra(H, 'todos', '#141').map(x => x.number), [141]); assert.equal(V.vgFeitosFiltra(H, 'aprovou', 'bruno').length, 0);
  assert.equal(V.vgFeitoTx(H[2]), 'nada encontrado'); assert.equal(V.vgFeitoTx(H[1]), '1 achado grave · 2 médios · 1 regra pra olhar'); assert.equal(V.vgFeitoTx(H[0]), '1 baixo');
  assert.deepEqual(V.vgFiltra([{ number: 1, autoFez: 'aprovou' }, { number: 2, autoFez: 'nada' }, { number: 3 }], 'auto').map(p => p.number), [1]);
});

test('projetos: os PRs se separam por repositório — o que tem alerta primeiro, depois o do PR mais novo; e os números de cada um', () => {
  const L = [
    { slug: 'o/web', number: 15, estado: 'fila' }, { slug: 'o/web', number: 14, estado: 'pronto', revisadoSha: 'a', achados: [] },
    { slug: 'o/api', number: 9, estado: 'pronto', revisadoSha: 'b', achados: [{ gravidade: 'alta', titulo: 'x' }] }, { slug: 'o/api', number: 8, estado: 'revisando' },
    { slug: 'o/doc', number: 40, estado: 'rascunho' }];
  const G = V.vgGrupos(L);
  assert.deepEqual(G.map(g => g.slug), ['o/api', 'o/doc', 'o/web'], 'api tem alerta; depois doc (#40) e web (#15)');
  assert.deepEqual(G[0].prs.map(p => p.number), [9, 8], 'a ordem de dentro é a recebida'); assert.equal(G[0].alertas, 1);
  assert.deepEqual(V.vgProjNumeros(L, 'o/api'), { abertos: 2, alertas: 1, espera: 1 }); assert.deepEqual(V.vgProjNumeros(L, ''), { abertos: 5, alertas: 1, espera: 2 });
  assert.deepEqual(V.vgGrupos([]), []);
});

test('fila: a ordem é do PR de número maior pro menor — o que chega depois e é mais novo passa na frente; o pedido da pessoa vem antes do automático', async () => {
  const prs = [320, 497, 522, 551, 1359, 1360, 1400, 1401].map(n => ({ slug: 'o/r', number: n, estado: 'fila' })), f = fila(prs);
  const inicio = () => f.log.filter(l => l.startsWith('revisa:')).map(l => +l.split('#')[1].split('@')[0]);
  f.vgEnfileira(['o/r#320', 'o/r#497', 'o/r#522', 'o/r#551', 'o/r#1359', 'o/r#1360'], false); await tique();
  assert.deepEqual(inicio(), [1360, 1359, 551, 522], 'os 4 de número maior começam primeiro, mesmo vindo no fim da lista');
  assert.deepEqual(f.VG.espera.map(e => e.k), ['o/r#497', 'o/r#320']);
  f.vgEnfileira(['o/r#1400'], false); assert.deepEqual(f.VG.espera.map(e => e.k), ['o/r#1400', 'o/r#497', 'o/r#320'], 'PR novo que chegou passa na frente dos antigos');
  f.vgEnfileira(['o/r#1401'], true); f.VG.espera.length && assert.equal(f.VG.espera[0].k, 'o/r#1401');
  f.vgEnfileira(['o/r#320'], true); assert.deepEqual(f.VG.espera.map(e => e.k).slice(0, 2), ['o/r#1401', 'o/r#1400'], 'já na espera não entra de novo nem muda de lugar');
  f.pend['o/r#1360'].ok({ slug: 'o/r', number: 1360, estado: 'pronto', achados: [] }); await tique(); await tique();
  assert.equal(inicio()[4], 1401, 'vaga livre: entra o próximo da ordem');
});

test('PR meu: não entra na fila automática, não vira alerta, e o Vigia não comenta nem aprova sozinho nele', async () => {
  const meu = { slug: 'o/r', number: 7, estado: 'meu', meu: true, autor: 'dev-fulano' };
  assert.deepEqual(V.vgSelo(meu), { tx: 'seu PR — não reviso sozinho', tom: 'mute' });
  assert.deepEqual(V.vgFila([meu, { slug: 'o/r', number: 6, estado: 'fila', meu: true }, { slug: 'o/r', number: 5, estado: 'fila' }]).map(p => p.number), [5]);
  const revisado = { slug: 'o/r', number: 8, estado: 'pronto', meu: true, revisadoSha: 'abc', achados: [{ gravidade: 'critica', titulo: 'x' }] };
  assert.equal(V.vgAlerta(revisado), false, 'revisão que eu pedi no meu PR não acende alerta');
  assert.equal(V.vgAlerta({ ...revisado, meu: false }), true);
  const f = fila([{ slug: 'o/r', number: 8, estado: 'meu', meu: true }], { repos: [{ slug: 'o/r', auto: 'aprovar' }] });
  f.vgEnfileira(['o/r#8'], true); await tique();
  f.pend['o/r#8'].ok({ ...revisado, achados: [] }); await tique(); await tique();
  assert.ok(!f.log.some(l => l.startsWith('publica')), 'nada é publicado no meu próprio PR: ' + f.log.join(' | '));
});

test('PR aberto há mais de 10 dias: fica de fora da fila automática, com o motivo escrito', () => {
  const velho = { slug: 'o/r', number: 3, estado: 'antigo' };
  assert.deepEqual(V.vgSelo(velho), { tx: 'aberto há mais de 10 dias — não reviso sozinho', tom: 'mute' });
  assert.deepEqual(V.vgFila([velho, { slug: 'o/r', number: 9, estado: 'fila' }]).map(p => p.number), [9]);
});

test('o que foi publicado no GitHub fica dito em palavras — inclusive quando NÃO foi publicado', () => {
  const rev = { slug: 'o/r', number: 7, estado: 'pronto', revisadoSha: 'aaa1111', achados: A };
  const g = (extra, auto) => V.vgGithub(Object.assign({}, rev, extra), auto);
  assert.equal(g({ autoFez: 'comentou', autoSha: 'aaa1111', autoUrl: 'https://example.com/r/1' }, 'comentar').curto, 'comentado no GitHub');
  assert.equal(g({ autoFez: 'comentou', autoSha: 'aaa1111', autoUrl: 'https://example.com/r/1' }, 'comentar').url, 'https://example.com/r/1');
  assert.equal(g({ autoFez: 'aprovou', autoSha: 'aaa1111' }, 'aprovar').curto, 'aprovado no GitHub');
  assert.equal(g({ comentadoEm: 5 }, '').curto, 'comentado no GitHub', 'comentário mandado à mão também conta');
  // ligou o automático, a revisão existe e nada foi publicado: é o caso que ficava invisível
  const nao = g({}, 'comentar');
  assert.equal(nao.curto, 'não publicado'); assert.equal(nao.tom, 'warn'); assert.equal(nao.acao, 'publicar'); assert.match(nao.tx, /NÃO foi publicada/);
  // publicação de um commit antigo não vale pro commit de agora
  assert.equal(g({ autoFez: 'comentou', autoSha: 'velho99' }, 'comentar').curto, 'não publicado');
  const erro = g({ autoErro: 'o GitHub recusou: 403', autoErroSha: 'aaa1111' }, 'aprovar');
  assert.equal(erro.tom, 'bad'); assert.match(erro.tx, /403/); assert.equal(erro.acao, 'publicar');
  assert.equal(g({ autoErro: 'falha antiga', autoErroSha: 'velho99' }, 'aprovar').tom, 'warn', 'erro de outro commit não aparece como erro de agora');
  assert.match(g({ autoFez: 'nada', autoSha: 'aaa1111', autoMotivo: 'nada encontrado — sem comentário' }, 'comentar').tx, /nada encontrado/);
  assert.match(g({}, '').tx, /só me avisar/); assert.equal(g({}, '').acao, '');
  assert.equal(g({ meu: true }, 'aprovar').acao, '', 'PR seu não oferece publicar');
  assert.equal(g({ desatualizado: true }, 'aprovar').acao, '');
  assert.match(V.vgGithub({ slug: 'o/r', number: 8, estado: 'fila' }, 'aprovar').tx, /ainda não tem revisão/);
});
test('veredito da leitura e a lista com os alertas primeiro', () => {
  assert.deepEqual(V.vgVeredito(PR), { tom: 'bad', titulo: 'Tem problema grave' });
  assert.equal(V.vgVeredito({ estado: 'pronto', achados: [A[1]] }).tom, 'warn');
  assert.deepEqual(V.vgVeredito({ estado: 'pronto', achados: [] }), { tom: 'ok', titulo: 'Está bom' });
  assert.equal(V.vgVeredito({ estado: 'pronto', achados: [A[2]] }).titulo, 'Está bom — só detalhes pequenos');
  assert.equal(V.vgVeredito({ estado: 'fila' }).titulo, 'Na fila pra revisão');
  const ok = { slug: 'o/r', number: 50, estado: 'pronto', revisadoSha: 's', achados: [] }, fila = { slug: 'o/r', number: 40, estado: 'fila' };
  const L = V.vgLista([ok, fila, Object.assign({}, PR)]);
  assert.deepEqual(L.alertas.map(p => p.number), [31]); assert.deepEqual(L.resto.map(p => p.number), [50, 40]);
});

test('achado de relance: a frase da IA ou, em revisão antiga, a primeira frase da explicação — sem crases nem corte no nome do arquivo', () => {
  assert.equal(V.vgFrase({ emUmaFrase: 'Qualquer usuário cria integração em `outra` empresa.', explicacao: 'x' }).frase, 'Qualquer usuário cria integração em outra empresa.');
  assert.equal(V.vgFrase({ explicacao: 'A rota lê `companyId` do corpo em handler.ts e faz INSERT sem checar. Qualquer usuário autenticado cria integração.' }).frase, 'A rota lê companyId do corpo em handler.ts e faz INSERT sem checar.');
  assert.equal(V.vgFrase({ explicacao: 'curta' }).frase, 'curta');
  assert.ok(V.vgFrase({ explicacao: 'palavra '.repeat(80) }).frase.length <= 220);
  assert.equal(V.vgFrase({}).frase, '');
});
