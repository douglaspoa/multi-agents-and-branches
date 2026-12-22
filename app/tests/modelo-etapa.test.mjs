// Modelo certo por etapa — a parte da tela (89-zy-modelo-etapa.js) e a regra da organização (63-politica-org.js).
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const J = (f) => readFileSync(new URL('../src/js/' + f, import.meta.url), 'utf8');
const src = J('89-zy-modelo-etapa.js');
const puro = src.slice(src.indexOf('// @mod-puro-inicio'), src.indexOf('// @mod-puro-fim'));
const M = vm.runInNewContext(puro + '\n;({ MOD_ETAPAS, MOD_PAPEL, modPapelAtual, modDaTarefa, modEtapaNome, modFonte, modQuando, modAjustesHtml })');

test('modelo por etapa: o modelo mostrado é o do papel da etapa de agora', () => {
  const t = { stage: 'reviewer', model: 'modelo-tarefa', roles: [{ role: 'builder', model: 'modelo-a', modelBy: 'auto', modelWhy: 'melhor em código' }, { role: 'reviewer', model: 'modelo-b' }] };
  assert.deepEqual({ ...M.modDaTarefa(t) }, { model: 'modelo-b', auto: false, motivo: '', etapa: 'review' });
  assert.deepEqual({ ...M.modDaTarefa({ ...t, stage: 'builder' }) }, { model: 'modelo-a', auto: true, motivo: 'melhor em código', etapa: 'build' });
  assert.equal(M.modDaTarefa({ ...t, stage: 'outra' }).model, 'modelo-a', 'etapa sem papel: quem constrói');
  assert.equal(M.modDaTarefa({ stage: 'builder', model: 'modelo-tarefa', roles: [{ role: 'builder' }] }).model, 'modelo-tarefa', 'papel sem modelo: o da tarefa');
  assert.deepEqual({ ...M.modDaTarefa({ model: 'modelo-tarefa' }) }, { model: 'modelo-tarefa', auto: false, motivo: '', etapa: '' });
  assert.deepEqual({ ...M.modDaTarefa(null) }, { model: '', auto: false, motivo: '', etapa: '' });
});

test('modelo por etapa: as etapas da tela são as do motor e as da pesquisa', () => {
  const ts = readFileSync(new URL('../../src/model-choice.ts', import.meta.url), 'utf8');
  const rs = readFileSync(new URL('../src-tauri/src/modelos.rs', import.meta.url), 'utf8');
  const ids = M.MOD_ETAPAS.map((e) => e[0]);
  assert.match(ts, new RegExp('ETAPAS[^\\n]*=\\s*\\[' + ids.map((i) => `"${i}"`).join(',\\s*') + '\\]'));
  assert.ok(rs.includes('[' + ids.map((i) => `"${i}"`).join(', ') + ']'));
  for (const [papel, etapa] of Object.entries(M.MOD_PAPEL)) assert.match(ts, new RegExp(`${papel}:\\s*"${etapa}"`), papel);
});

test('modelo por etapa: bloco de Ajustes — tabela, medição, chave e estados', () => {
  const base = { agora: 10 * 3600e3, minAmostras: 8, auto: true, autoOrg: true, pesquisaDiaria: true, placar: [], tabela: null, pesquisa: null };
  const vazio = M.modAjustesHtml(base);
  assert.match(vazio, /Ainda não houve pesquisa — até lá, nada é trocado\./);
  assert.equal((vazio.match(/o seu padrão/g) || []).length, 7, 'sem tabela, toda etapa fica no padrão da pessoa');
  assert.match(vazio, /id="modAuto" checked>/); assert.match(vazio, /id="modPesq" checked>/); assert.match(vazio, /id="modAgora">pesquisar agora/);
  const cheio = M.modAjustesHtml({ ...base, nome: (x) => x.toUpperCase(), placar: [{ etapa: 'build', model: 'modelo-a', n: 10, bons: 9 }],
    tabela: { porEtapa: { build: { model: 'modelo-a', motivo: 'aprovou <mais>', fonte: 'medido' } }, modelos: [{ id: 'modelo-novo', novo: true, ok: false, nota: 'saiu ontem' }, { id: 'modelo-a' }], resumo: 'mudou pouco' },
    pesquisa: { em: 8 * 3600e3, ok: true, custoUsd: 0.4 } });
  assert.match(cheio, /<th scope="row">Construir<\/th><td><b>MODELO-A<\/b><\/td><td>aprovou &lt;mais&gt; <span class="dim">\(medido nas suas tarefas\)<\/span><\/td><td class="modmed">MODELO-A: 9 de 10<\/td>/);
  assert.match(cheio, /Modelos novos nesta pesquisa: <b>MODELO-NOVO<\/b> \(não consegui confirmar na sua conta\) — saiu ontem\./);
  assert.match(M.modAjustesHtml({ ...base, nome: (x) => ({ 'modelo-a': 'Alfa', 'modelo-ab': 'Beta' }[x] || x), placar: [{ etapa: 'build', model: 'modelo-ab', n: 1, bons: 1 }], tabela: { porEtapa: { build: { model: 'modelo-a', motivo: '90% contra 50% do modelo-ab', fonte: 'medido' } } } }), /90% contra 50% do Beta/, 'id no motivo vira nome (o mais longo primeiro)');
  assert.match(cheio, /Última pesquisa há 2 h · custou US\$ 0,40/); assert.match(cheio, /mudou pouco/);
  const org = M.modAjustesHtml({ ...base, autoOrg: false });
  assert.match(org, /Desligado pela sua organização\./); assert.match(org, /id="modAuto" disabled>/);
  assert.match(M.modAjustesHtml({ ...base, auto: false }), /id="modAuto">/);
  assert.match(M.modAjustesHtml({ ...base, pesquisa: { em: 9 * 3600e3, ok: false, erro: 'sem <rede>' } }), /não terminou: sem &lt;rede&gt;/);
  const rod = M.modAjustesHtml({ ...base, rodando: true });
  assert.match(rod, /id="modAgora" disabled>pesquisando…/); assert.match(rod, /Pesquisando agora…/);
  assert.equal(M.modQuando(100, 0), 'nunca'); assert.equal(M.modQuando(3 * 86400e3, 0.5 * 86400e3), 'há 2 d');
});

test('modelo por etapa: regra da organização entra no formulário e no que é salvo', () => {
  const s = J('63-politica-org.js');
  const p = s.slice(s.indexOf('// @regras-puro-inicio'), s.indexOf('// @regras-puro-fim'));
  const pol = s.slice(s.indexOf('const ORG_POL_DEFAULT'), s.indexOf('function orgPolActive'));
  const R = vm.runInNewContext(pol + p + '\n;({ orgRulesFlat, orgRulesPatch })', { ajPolicyNext: (a, b) => ({ ...a, ...b }) });
  assert.equal(R.orgRulesFlat({}, '').modeloAuto, true, 'sem a chave = ligado');
  assert.equal(R.orgRulesFlat({ modeloAuto: false }, '').modeloAuto, false);
  assert.equal(R.orgRulesPatch(R.orgRulesFlat({ modeloAuto: false }, '')).modeloAuto, false);
  assert.equal(R.orgRulesPatch(R.orgRulesFlat({}, '')).modeloAuto, true);
  assert.match(s, /ck\('modeloAuto','Trocar de modelo sozinho por etapa'/);
  assert.equal((s.match(/modEspelhaOrg\(/g) || []).length, 2, 'ao ler da nuvem e ao salvar');
  assert.match(src, /function modOrgFora\(\)/, 'sair da conta/da organização devolve a troca');
});

test('modelo por etapa: ligado na tela — barra do terminal, pílula, Ajustes, script e estilo', () => {
  assert.match(J('60-terminal-layout.js'), /typeof modRotulo==='function'\)\?modRotulo\(t\)/);
  assert.match(J('20-workspace-tarefa.js'), /label:\(typeof modRotulo==='function'\)\?modRotulo\(t\)/);
  assert.match(J('67-ajustes.js'), /id="ajModelosHost"/);
  const html = readFileSync(new URL('../src/index.html', import.meta.url), 'utf8');
  assert.ok(html.indexOf('js/89-zy-modelo-etapa.js') > html.indexOf('js/67-ajustes.js'));
  assert.match(html, /css\/99-modelo-etapa\.css/);
  assert.ok(!src.includes('✦') && !/\bconfirm\(/.test(src));
  assert.match(J('27-entregas.js'), /opus\|sonnet\|haiku\|fable\|mythos/);
});
