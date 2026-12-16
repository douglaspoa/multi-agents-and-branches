// Starfork — 88-vigia
// VIGIA DE PRs (09/12): a pessoa escolhe repositórios; o app confere os PRs abertos deles e um agente revisa cada PR novo
// (ou que recebeu commit) atrás de brecha de segurança, código mal escrito e função usada do jeito errado — até 4 ao
// mesmo tempo. PR mergeado ou fechado sai da lista; os achados viram relatório (um artefato) quando a pessoa pede. Onde a pessoa
// permite, ele RODA uma prova de cada suspeita. O motor é o vigia.rs; aqui ficam a aba, a fila e o relógio.
// Nada é comentado no GitHub sem o clique da pessoa (e a conferência do texto antes) — a não ser nos repositórios em
// que ela ligou o modo automático (comentar / comentar e aprovar), que o motor publica preso ao commit revisado.

// @vigia-puro-inicio
const VG_GRAV = { critica: 'crítica', alta: 'alta', media: 'média', baixa: 'baixa' };
const VG_TIPO = { seguranca: 'segurança', qualidade: 'qualidade', 'uso-indevido': 'uso indevido' };
const VG_AUTO = { '': 'só me avisar', comentar: 'comentar sozinho', aprovar: 'comentar e aprovar sozinho' };
const VG_AVAL = { arriscada: 'arriscada', 'sem-justificativa': 'sem explicação', 'faz-sentido': 'faz sentido' };
const VG_VAGAS = 4; /* revisões ao mesmo tempo (o motor tem as mesmas 4 vagas) */

/** Quantos achados de cada gravidade. Puro. */
function vgConta(achados) {
  const c = { critica: 0, alta: 0, media: 0, baixa: 0, total: 0, provados: 0 };
  for (const a of (achados || [])) {
    if (c[a.gravidade] !== undefined) c[a.gravidade]++;
    c.total++;
    if (a.confirmado) c.provados++;
  }
  return c;
}

/** O que há de problema num PR revisado: achados por peso + mudanças de regra que pedem olhar. Puro. */
function vgProblema(p) {
  const c = vgConta(p && p.achados), M = (p && p.mudancas) || [];
  const risco = M.filter(m => m.avaliacao === 'arriscada').length, semMotivo = M.filter(m => m.avaliacao === 'sem-justificativa').length;
  return { graves: c.critica + c.alta, critica: c.critica, alta: c.alta, media: c.media, risco, semMotivo, tem: c.critica + c.alta + c.media + risco + semMotivo > 0 };
}
/** O PR está em ALERTA: a revisão achou problema e a pessoa ainda não marcou que leu ESTA revisão. Puro.
 *  Commit novo revisado com problema alerta de novo (o "li" vale pro commit que foi lido). */
function vgAlerta(p) { return !!(p && !p.meu && p.revisadoSha && p.estado !== 'erro' && vgProblema(p).tem && p.lidoSha !== p.revisadoSha); }
/** Os PRs em alerta, do mais grave pro menos (críticos, altos, regras arriscadas…), e nos empates o mais novo. Puro. */
function vgAlertas(prs) {
  const peso = p => { const x = vgProblema(p); return x.critica * 1e6 + x.alta * 1e4 + x.risco * 1e3 + x.media * 10 + x.semMotivo; };
  return (prs || []).filter(vgAlerta).sort((a, b) => peso(b) - peso(a) || (+b.number || 0) - (+a.number || 0));
}
/** O resumo curto do alerta: as etiquetas ("2 críticas", "1 regra arriscada") e as 3 linhas mais graves. Puro. */
function vgAlertaTx(p) {
  const x = vgProblema(p), pl = (n, um, mais) => n + ' ' + (n === 1 ? um : mais), et = [];
  if (x.critica) et.push({ tx: pl(x.critica, 'crítica', 'críticas'), tom: 'bad' });
  if (x.alta) et.push({ tx: pl(x.alta, 'alta', 'altas'), tom: 'bad' });
  if (x.risco) et.push({ tx: pl(x.risco, 'regra mudou com risco', 'regras mudaram com risco'), tom: 'bad' });
  if (x.media) et.push({ tx: pl(x.media, 'média', 'médias'), tom: 'warn' });
  if (x.semMotivo) et.push({ tx: pl(x.semMotivo, 'regra mudou sem explicação', 'regras mudaram sem explicação'), tom: 'warn' });
  const ordem = { critica: 0, alta: 1, media: 3 }, L = [];
  (p.achados || []).forEach(a => { if (ordem[a.gravidade] !== undefined) L.push({ o: ordem[a.gravidade], tx: a.titulo, onde: a.arquivo ? a.arquivo + (a.linha ? ':' + a.linha : '') : '', tom: a.gravidade === 'media' ? 'warn' : 'bad' }); });
  (p.mudancas || []).forEach(m => { if (m.avaliacao !== 'faz-sentido') L.push({ o: m.avaliacao === 'arriscada' ? 2 : 4, tx: 'Regra: ' + m.titulo + (m.antes || m.depois ? ' (' + (m.antes || '?') + ' → ' + (m.depois || '?') + ')' : ''), onde: m.arquivo || '', tom: m.avaliacao === 'arriscada' ? 'bad' : 'warn' }); });
  L.sort((a, b) => a.o - b.o);
  return { etiquetas: et, linhas: L.slice(0, 3), mais: Math.max(0, L.length - 3) };
}
/** As mudanças de regra em Markdown (pro comentário e pro relatório). Puro. */
function vgMudancasMd(M, titulo) {
  const L = (M || []); if (!L.length) return [];
  const o = [titulo, ''];
  L.forEach(m => {
    o.push('- **' + m.titulo + '** — _' + (VG_AVAL[m.avaliacao] || m.avaliacao) + '_' + (m.arquivo ? ' · `' + m.arquivo + (m.linha ? ':' + m.linha : '') + '`' : ''));
    if (m.antes || m.depois) o.push('  - Antes: ' + (m.antes || '?') + ' → Depois: ' + (m.depois || '?'));
    o.push('  - O autor disse: ' + (m.motivo ? m.motivo : '_nada — a mudança não está explicada na descrição nem nos commits_'));
    if (m.porque) o.push('  - Avaliação: ' + m.porque);
  });
  o.push('');
  return o;
}
/** O selo de um PR na lista: { tx, tom }. Puro. */
function vgSelo(p) {
  const e = p && p.estado;
  if (e === 'revisando') return { tx: 'revisando…', tom: 'run' };
  if (e === 'fila') return { tx: p.desatualizado ? 'commit novo — na fila' : 'na fila', tom: 'wait' };
  if (e === 'rascunho') return { tx: 'rascunho — espera ficar pronto', tom: 'mute' };
  if (e === 'meu') return { tx: 'seu PR — não reviso sozinho', tom: 'mute' };
  if (e === 'antigo') return { tx: 'aberto há mais de 10 dias — não reviso sozinho', tom: 'mute' };
  if (e === 'erro') return { tx: 'não consegui revisar', tom: 'bad' };
  const c = vgConta(p && p.achados), x = vgProblema(p), nReg = x.risco + x.semMotivo;
  if (!c.total && nReg) return { tx: nReg + (nReg === 1 ? ' mudança de regra pra olhar' : ' mudanças de regra pra olhar'), tom: x.risco ? 'bad' : 'warn' };
  if (!c.total) return { tx: 'nada encontrado', tom: 'ok' };
  const pior = c.critica ? 'critica' : c.alta ? 'alta' : c.media ? 'media' : 'baixa';
  return { tx: c.total + (c.total === 1 ? ' achado' : ' achados') + ' · pior: ' + VG_GRAV[pior], tom: (pior === 'critica' || pior === 'alta') ? 'bad' : 'warn' };
}

/** Os PRs que o Vigia deve revisar agora: todos os que esperam, na ordem da lista — do número MAIOR (mais novo) pro menor. Puro.
 *  Sem teto por dia (10/12, pedido do dono): o limite é só o das vagas — até 4 revisões ao mesmo tempo. */
function vgFila(prs) {
  return vgOrdena((prs || []).filter(p => p && p.estado === 'fila' && !p.meu));
}

/** O comentário que vai pro PR (markdown), com os achados que a pessoa deixou marcados. Puro.
 *  Curto e direto (10/12): o veredito em 1–2 frases, depois cada ponto com UMA frase simples, onde fica e como corrigir.
 *  O caminho técnico e a prova ficam recolhidos ("Detalhe técnico"); os achados baixos, juntos e recolhidos no fim. */
function vgComentario(p, escolhidos) {
  const L = (p.achados || []).filter((a, i) => !escolhidos || escolhidos.includes(i));
  const M = (p.mudancas || []).filter(m => m.avaliacao !== 'faz-sentido');
  if (!L.length && !M.length) return '';
  const um = t => String(t || '').replace(/\s+/g, ' ').trim(), corta = (t, n) => { const x = um(t); return x.length > n ? x.slice(0, n - 1).replace(/\s+\S*$/, '') + '…' : x; };
  const onde = a => a.arquivo ? ' — `' + a.arquivo + (a.linha ? ':' + a.linha : '') + '`' : '';
  const fortes = L.filter(a => a.gravidade !== 'baixa'), baixos = L.filter(a => a.gravidade === 'baixa');
  const o = ['### Revisão do Vigia de PRs', ''];
  const partes = [];
  if (fortes.length) partes.push(fortes.length + (fortes.length === 1 ? ' problema pra corrigir' : ' problemas pra corrigir'));
  if (M.length) partes.push(M.length + (M.length === 1 ? ' mudança de regra pra explicar' : ' mudanças de regra pra explicar'));
  if (baixos.length) partes.push(baixos.length + (baixos.length === 1 ? ' detalhe pequeno' : ' detalhes pequenos'));
  o.push('**Em resumo:** ' + partes.join(' · ') + '.' + (p.veredito ? ' ' + corta(p.veredito, 320) : ''), '');
  if (M.length) {
    o.push('#### Regras que mudaram — pode explicar o motivo?', '');
    M.forEach(m => {
      o.push('- **' + um(m.titulo) + '**' + (m.antes || m.depois ? ': era _' + um(m.antes || '?') + '_, virou _' + um(m.depois || '?') + '_' : '') + (m.arquivo ? ' (`' + m.arquivo + (m.linha ? ':' + m.linha : '') + '`)' : '') + '.');
      o.push('  ' + (m.avaliacao === 'arriscada' ? 'Isso afrouxa uma proteção ou muda o resultado pra quem já usa. ' : '') + (m.motivo ? 'O motivo dado foi: ' + corta(m.motivo, 200) : 'Não achei o motivo na descrição nem nos commits.') + (m.porque ? ' ' + corta(m.porque, 240) : ''));
    });
    o.push('');
  }
  if (fortes.length) {
    o.push('#### O que corrigir', '');
    fortes.forEach((a, i) => {
      o.push('**' + (i + 1) + '. ' + um(a.titulo) + '** (' + (VG_GRAV[a.gravidade] || a.gravidade) + ')' + onde(a));
      const f = vgFrase(a).frase; if (f) o.push(f);
      if (a.correcao) o.push('', '**Como corrigir:** ' + String(a.correcao).trim());
      const det = [];
      if (a.explicacao && um(a.explicacao) !== f) det.push(String(a.explicacao).trim());
      if (a.prova) det.push((a.confirmado ? 'Prova que rodou:' : 'O que foi observado:') + '\n\n```\n' + String(a.prova).slice(0, 1800) + '\n```');
      else det.push('_Lido no código — não foi executado._');
      o.push('', '<details><summary>Detalhe técnico' + (a.confirmado ? ' e a prova' : '') + '</summary>', '', det.join('\n\n'), '', '</details>', '');
    });
  }
  if (baixos.length) {
    o.push('<details><summary>' + (baixos.length === 1 ? '1 detalhe pequeno (não impede o merge)' : baixos.length + ' detalhes pequenos (não impedem o merge)') + '</summary>', '');
    baixos.forEach(a => o.push('- **' + um(a.titulo) + '**' + onde(a) + (a.correcao ? ' — ' + corta(a.correcao, 200) : '')));
    o.push('', '</details>', '');
  }
  o.push('---', '_Revisão automática do commit `' + String(p.revisadoSha || p.headSha || '').slice(0, 9) + '`, feita por IA. Confira antes de agir: pode haver falso positivo._');
  return o.join('\n');
}

/** O pedido pro Comando criar a tarefa de correção. Puro. */
function vgPedidoTarefa(p, escolhidos) {
  const L = (p.achados || []).filter((a, i) => !escolhidos || escolhidos.includes(i));
  const itens = L.map((a, i) => (i + 1) + ') [' + (VG_GRAV[a.gravidade] || a.gravidade) + '] ' + a.titulo + (a.arquivo ? ' — ' + a.arquivo + (a.linha ? ':' + a.linha : '') : '') + (a.correcao ? '. Correção sugerida: ' + String(a.correcao).replace(/\s+/g, ' ').slice(0, 300) : '')).join('\n');
  return 'Cria uma tarefa no projeto ' + String(p.slug || '').split('/').pop() + ' pra corrigir o que o Vigia achou no PR #' + p.number + ' (' + (p.title || '') + '), na branch desse PR:\n' + itens;
}

/** "dono/repo" a partir do que a pessoa colou (endereço do GitHub incluso). Puro. '' = não é um repositório. */
function vgSlug(tx) {
  const s = String(tx || '').trim().replace(/^https?:\/\/github\.com\//i, '').replace(/^git@github\.com:/i, '').replace(/\.git$/i, '').replace(/\/(pulls?|issues|tree|blob)(\/.*)?$/i, '').replace(/\/+$/, '');
  return /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}\/[A-Za-z0-9_][A-Za-z0-9._-]{0,99}$/.test(s) ? s : '';
}
/** Os PRs que batem com o que a pessoa digitou na busca. Puro.
 *  Aceita número (#31 ou 31), dono/repo#31, o endereço do PR, e palavras do título, autor, repositório, branch ou achados. */
function vgBusca(prs, q) {
  const tx = String(q || '').trim().toLowerCase(); if (!tx) return (prs || []).slice();
  const url = tx.match(/github\.com\/([^/\s]+\/[^/\s]+)\/pull\/(\d+)/), curto = tx.match(/^([a-z0-9._-]+\/[a-z0-9._-]+)#(\d+)$/), u = url || curto;
  if (u) return (prs || []).filter(p => String(p.slug).toLowerCase() === u[1] && String(p.number) === u[2]);
  const ts = tx.split(/\s+/).filter(Boolean);
  return (prs || []).filter(p => {
    const onde = [p.title, p.autor, p.slug, p.base, p.resumo].concat((p.achados || []).map(a => a.titulo + ' ' + (a.arquivo || '')), (p.mudancas || []).map(m => m.titulo + ' ' + (m.arquivo || ''))).join(' ').toLowerCase();
    return ts.every(t => { const n = t.match(/^#?(\d+)$/); return n ? (String(p.number) === n[1] || (t[0] !== '#' && onde.includes(t))) : onde.includes(t); });
  });
}
/** O filtro de estado da lista. Puro. */
function vgFiltra(prs, f) {
  if (f === 'alertas') return (prs || []).filter(vgAlerta);
  if (f === 'auto') return (prs || []).filter(p => p.autoFez === 'aprovou' || p.autoFez === 'comentou');
  if (f === 'regras') return (prs || []).filter(p => (p.mudancas || []).some(m => m.avaliacao !== 'faz-sentido'));
  if (f === 'achados') return (prs || []).filter(p => (p.achados || []).length);
  if (f === 'graves') return (prs || []).filter(p => { const c = vgConta(p.achados); return c.critica + c.alta > 0; });
  if (f === 'espera') return (prs || []).filter(p => ['fila', 'revisando', 'erro'].includes(p.estado));
  return (prs || []).slice();
}
/** O que o modo automático fez neste PR, em palavras ('' = nada a mostrar). Puro. */
function vgAutoTx(p) {
  if (!p || !p.autoFez || (p.autoSha && p.revisadoSha && p.autoSha !== p.revisadoSha)) return '';
  if (p.autoFez === 'aprovou') return 'aprovado pelo Vigia';
  if (p.autoFez === 'comentou') return 'comentado pelo Vigia';
  return p.autoMotivo && /próprio PR/.test(p.autoMotivo) ? 'não aprovado: é um PR seu' : '';
}
/** O histórico do que o Vigia fez sozinho, filtrado: f = todos|aprovou|comentou, q = texto (número, título, autor, repositório). Puro. */
function vgFeitosFiltra(L, f, q) {
  const ts = String(q || '').trim().toLowerCase().split(/\s+/).filter(Boolean);
  return (L || []).filter(x => (f !== 'aprovou' && f !== 'comentou') || x.fez === f).filter(x => { const onde = [x.title, x.autor, x.slug, '#' + x.number, x.number].join(' ').toLowerCase(); return ts.every(t => onde.includes(t)); });
}
/** O que havia no PR quando ele agiu, em palavras. Puro. */
function vgFeitoTx(x) {
  const pl = (n, um, mais) => n + ' ' + (n === 1 ? um : mais), o = [];
  if (x.graves) o.push(pl(x.graves, 'achado grave', 'achados graves')); if (x.medios) o.push(pl(x.medios, 'médio', 'médios')); if (x.baixos) o.push(pl(x.baixos, 'baixo', 'baixos')); if (x.regras) o.push(pl(x.regras, 'regra pra olhar', 'regras pra olhar'));
  return o.length ? o.join(' · ') : 'nada encontrado';
}
/** Os PRs separados por projeto (repositório). Puro. Primeiro o projeto com mais PRs em alerta; no empate, o do PR mais novo.
 *  Dentro de cada um a ordem recebida é mantida. → [{ slug, prs, alertas }] */
function vgGrupos(prs) {
  const G = {};
  (prs || []).forEach(p => { (G[p.slug] = G[p.slug] || { slug: p.slug, prs: [], alertas: 0, topo: 0 }).prs.push(p); if (vgAlerta(p)) G[p.slug].alertas++; G[p.slug].topo = Math.max(G[p.slug].topo, +p.number || 0); });
  return Object.values(G).sort((a, b) => b.alertas - a.alertas || b.topo - a.topo || String(a.slug).localeCompare(String(b.slug))).map(g => ({ slug: g.slug, prs: g.prs, alertas: g.alertas }));
}
/** Os números de um projeto pra coluna da esquerda. Puro. */
function vgProjNumeros(prs, slug) {
  const L = (prs || []).filter(p => !slug || p.slug === slug);
  return { abertos: L.length, alertas: L.filter(vgAlerta).length, espera: L.filter(p => p.estado === 'fila' || p.estado === 'revisando').length };
}
/** A ordem da lista: pelo número do PR, do maior (mais novo) pro menor; empate entre repositórios, pelo nome. Puro. */
function vgOrdena(prs) { return (prs || []).slice().sort((a, b) => (+b.number || 0) - (+a.number || 0) || String(a.slug || '').localeCompare(String(b.slug || ''))); }
/** Quantas revisões da espera podem começar agora. Puro. */
function vgCabem(nRodando, nEspera, vagas) { return Math.max(0, Math.min(nEspera, (vagas || VG_VAGAS) - nRodando)); }
/** O relatório dos problemas encontrados, em Markdown, de um ou vários PRs. Puro.
 *  `marcados` = { chave: [índices] } — o que a pessoa deixou marcado em cada PR (sem entrada = todos). */
function vgRelatorio(prs, marcados, quando) {
  const L = (prs || []).filter(Boolean), M = marcados || {};
  const de = p => (p.achados || []).filter((a, i) => !M[p.slug + '#' + p.number] || M[p.slug + '#' + p.number].includes(i));
  const rev = L.filter(p => p.revisadoEm || (p.achados || []).length), nao = L.filter(p => !rev.includes(p));
  const tot = { critica: 0, alta: 0, media: 0, baixa: 0, total: 0, provados: 0 };
  rev.forEach(p => { const c = vgConta(de(p)); Object.keys(tot).forEach(k => tot[k] += c[k]); });
  const ordem = { critica: 0, alta: 1, media: 2, baixa: 3 };
  const o = ['# Vigia de PRs — problemas encontrados', '', (quando ? 'Gerado em ' + quando + ' · ' : '') + rev.length + (rev.length === 1 ? ' PR revisado' : ' PRs revisados') + ' · ' + tot.total + (tot.total === 1 ? ' achado' : ' achados') + (tot.total ? ' (' + ['critica', 'alta', 'media', 'baixa'].filter(g => tot[g]).map(g => tot[g] + ' ' + VG_GRAV[g]).join(', ') + '; ' + tot.provados + ' com prova executada)' : ''), ''];
  if (rev.length > 1) {
    o.push('| PR | Título | Autor | Achados | Pior |', '|---|---|---|---|---|');
    rev.forEach(p => { const c = vgConta(de(p)), pior = c.critica ? 'critica' : c.alta ? 'alta' : c.media ? 'media' : c.baixa ? 'baixa' : ''; o.push('| ' + p.slug + ' #' + p.number + ' | ' + String(p.title || '').replace(/\|/g, '/') + ' | ' + (p.autor || '?') + ' | ' + c.total + ' | ' + (pior ? VG_GRAV[pior] : 'nada encontrado') + ' |'); });
    o.push('');
  }
  rev.forEach(p => {
    const A = de(p).slice().sort((a, b) => (ordem[a.gravidade] ?? 9) - (ordem[b.gravidade] ?? 9));
    o.push('## ' + p.slug + ' #' + p.number + ' — ' + (p.title || ''), '');
    o.push((p.url ? p.url + ' · ' : '') + 'por ' + (p.autor || '?') + ' → ' + (p.base || '?') + ' · commit `' + String(p.revisadoSha || p.headSha || '').slice(0, 9) + '` · ' + (p.rodou ? 'com provas executadas' : 'só leitura do código') + (p.desatualizado ? ' · **o PR recebeu commit novo depois desta revisão**' : ''), '');
    if (p.resumo) o.push(String(p.resumo).trim(), '');
    o.push(...vgMudancasMd(p.mudancas, '### Mudanças de regra'));
    const cb = p.cobertura;
    if (cb && (cb.alterados || (cb.conferido || []).length)) o.push('_Cobertura: leu ' + (cb.lidos || 0) + ' de ' + (cb.alterados || 0) + ' arquivos alterados' + ((cb.naoVistos || []).length ? ' · não viu: ' + cb.naoVistos.join('; ') : '') + ' · ' + (p.contraprova === 'feita' ? 'contraprova feita' + ((p.descartados || []).length ? ' (' + p.descartados.length + ' suspeita(s) descartada(s))' : '') : 'SEM contraprova') + '._', '');
    if (!A.length) { o.push('Nada encontrado neste PR.', ''); return; }
    A.forEach((a, i) => {
      o.push('### ' + (i + 1) + '. [' + (VG_GRAV[a.gravidade] || a.gravidade) + ' · ' + (VG_TIPO[a.tipo] || a.tipo) + '] ' + a.titulo, '');
      if (a.arquivo) o.push('`' + a.arquivo + (a.linha ? ':' + a.linha : '') + '` · ' + (a.confirmado ? 'provado (a prova rodou)' : 'suspeita (não foi executada)'), '');
      if (a.explicacao) o.push(String(a.explicacao).trim(), '');
      if (a.prova) o.push(a.confirmado ? 'Prova que rodou:' : 'O que foi observado:', '', '```', String(a.prova).slice(0, 4000), '```', '');
      if (a.correcao) o.push('**Como corrigir:** ' + String(a.correcao).trim(), '');
    });
  });
  if (nao.length) o.push('## Ainda não revisados', '', ...nao.map(p => '- ' + p.slug + ' #' + p.number + ' — ' + (p.title || '')), '');
  o.push('---', '_Revisão automática do Vigia de PRs (Starfork). Confira antes de agir: pode haver falso positivo._');
  return o.join('\n');
}
/** Nome do arquivo do relatório. Puro. */
function vgRelNome(prs, quando) {
  const L = prs || [], um = L.length === 1 ? L[0] : null;
  return ('vigia-' + (um ? String(um.slug).split('/').pop() + '-pr' + um.number : L.length + '-prs') + '-' + String(quando || '').replace(/[^0-9]/g, '').slice(0, 12)).replace(/[^A-Za-z0-9._-]/g, '-');
}
/** O que aconteceu com esta revisão NO GITHUB, em palavras — pra pessoa nunca ficar na dúvida se ele comentou. Puro.
 *  `auto` = o modo do projeto ('' | comentar | aprovar). → { tom, curto (etiqueta da lista), tx, quando, url, acao: '' | 'publicar' } */
function vgGithub(p, auto) {
  if (!p) return { tom: 'mute', curto: '', tx: '', acao: '' };
  const atual = !!p.autoFez && (!p.autoSha || !p.revisadoSha || p.autoSha === p.revisadoSha);
  if (atual && p.autoFez === 'aprovou') return { tom: 'ok', curto: 'aprovado no GitHub', tx: 'Aprovei este PR no GitHub, em seu nome.', quando: p.autoEm || 0, url: p.autoUrl || '', acao: '' };
  if (atual && p.autoFez === 'comentou') return { tom: 'ok', curto: 'comentado no GitHub', tx: 'Comentei esta revisão no PR, em seu nome.' + (p.autoMotivo ? ' Não aprovei: ' + p.autoMotivo + '.' : ''), quando: p.autoEm || 0, url: p.autoUrl || '', acao: '' };
  if (p.comentadoEm) return { tom: 'ok', curto: 'comentado no GitHub', tx: 'Você mandou o comentário desta revisão pro PR.', quando: p.comentadoEm, url: p.comentarioUrl || '', acao: '' };
  if (!p.revisadoSha || p.estado === 'erro') return { tom: 'mute', curto: '', tx: 'Nada foi publicado no GitHub: este PR ainda não tem revisão.', acao: '' };
  const pode = auto && !p.meu && !p.desatualizado && p.estado === 'pronto' ? 'publicar' : '';
  if (p.autoErro && (!p.autoErroSha || p.autoErroSha === p.revisadoSha)) return { tom: 'bad', curto: 'não publicado', tx: 'Tentei publicar esta revisão no GitHub e não consegui: ' + p.autoErro, acao: pode };
  if (p.desatualizado) return { tom: 'mute', curto: '', tx: 'Nada publicado sobre o commit atual: o PR recebeu commit novo depois desta revisão.' + (auto ? ' Publico quando revisar o commit novo.' : ''), acao: '' };
  if (atual && p.autoFez === 'nada') return { tom: 'mute', curto: 'sem comentário', tx: 'Não publiquei nada no GitHub' + (p.autoMotivo ? ': ' + p.autoMotivo + '.' : '.'), acao: '' };
  if (!auto) return { tom: 'mute', curto: '', tx: 'Nada foi publicado no GitHub. Neste projeto o Vigia está em "só me avisar".', acao: '' };
  if (p.meu) return { tom: 'mute', curto: '', tx: 'Nada foi publicado no GitHub: é um PR seu, e o Vigia não publica sozinho nos seus.', acao: '' };
  return { tom: 'warn', curto: 'não publicado', tx: 'Esta revisão NÃO foi publicada no GitHub, embora o projeto esteja em "' + (VG_AUTO[auto] || auto) + '". Ela terminou antes de você ligar o automático, ou a publicação não chegou a rodar.', acao: pode };
}
/** O veredito no topo da leitura: { tom, titulo }. Puro. */
function vgVeredito(p) {
  const e = p && p.estado, s = vgSelo(p);
  if (e !== 'pronto') return { tom: s.tom, titulo: e === 'revisando' ? 'Revisando agora' : e === 'fila' ? 'Na fila pra revisão' : e === 'erro' ? 'Não consegui revisar' : e === 'meu' ? 'É um PR seu' : e === 'antigo' ? 'Aberto há mais de 10 dias' : e === 'rascunho' ? 'Ainda é rascunho' : 'Sem revisão' };
  const x = vgProblema(p), c = vgConta(p.achados);
  if (x.graves || x.risco) return { tom: 'bad', titulo: 'Tem problema grave' };
  if (x.tem) return { tom: 'warn', titulo: 'Tem pontos pra olhar antes de aprovar' };
  return { tom: 'ok', titulo: c.total ? 'Está bom — só detalhes pequenos' : 'Está bom' };
}
/** A lista da esquerda: primeiro os PRs em alerta (do mais grave pro menos), depois os outros na ordem recebida. Puro. */
function vgLista(prs) {
  const A = vgAlertas(prs), ks = new Set(A.map(p => p.slug + '#' + p.number));
  return { alertas: A, resto: (prs || []).filter(p => !ks.has(p.slug + '#' + p.number)) };
}
/** A frase de relance de um achado: a que a IA escreveu pra isso ou, nas revisões antigas, a primeira frase da explicação (sem crases de código). Puro. */
function vgFrase(a) {
  const limpa = t => String(t || '').replace(/`/g, '').replace(/\s+/g, ' ').trim();
  if (a && a.emUmaFrase) return { frase: limpa(a.emUmaFrase) };
  const tx = limpa(a && a.explicacao); if (!tx) return { frase: '' };
  const m = tx.match(/^(.{30,}?[.!?])\s+(?=[A-ZÀ-Ý])/), um = m ? m[1] : tx;
  return { frase: um.length > 220 ? um.slice(0, 217).replace(/\s+\S*$/, '') + '…' : um };
}
// @vigia-puro-fim

const VG = { cfg: null, prs: [], erros: [], quando: 0, varrendo: false, rodando: {}, espera: [], sel: {}, busca: '', filtro: 'todos', rel: null, aberto: {}, marcados: {}, rascunho: {}, sug: [], carregado: false, msg: '', proj: '', ver: '', noPainel: '', achAberto: {}, feitos: null, feitosF: 'todos', feitosQ: '' };
const VG_IC = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><path d="M8 1.8 2.6 3.9v3.6c0 3.2 2.2 5.6 5.4 6.7 3.2-1.1 5.4-3.5 5.4-6.7V3.9z"/><path d="m5.8 8 1.6 1.6 2.9-3.1" stroke-linecap="round" stroke-linejoin="round"/></svg>';

function vgAtiva() { const t = (typeof tabById === 'function') ? tabById(activeTab) : null; return !!(t && t.kind === 'vigia'); }
function vgChave(p) { return p.slug + '#' + p.number; }
function vgHoje() { return new Date().toISOString().slice(0, 10); }
function vgFeitosHoje() { try { const v = JSON.parse(lsGet('vigiaDia') || '{}'); return v.dia === vgHoje() ? (+v.n || 0) : 0; } catch (_) { return 0; } }
function vgContaUma() { lsSet('vigiaDia', JSON.stringify({ dia: vgHoje(), n: vgFeitosHoje() + 1 })); }
function vgErro(e) { return String((e && e.message) || e || '').slice(0, 260); }
function vgPr(k) { return VG.prs.find(x => vgChave(x) === k) || null; }
function vgNRodando() { return Object.keys(VG.rodando).length; }
function vgTrabalhando() { return VG.varrendo || vgNRodando() > 0 || VG.espera.length > 0; }
/** O estado que a tela mostra: quem está numa vaga está "revisando"; quem espera a vez, "fila". */
function vgVisto(p) { const k = vgChave(p); return VG.rodando[k] ? Object.assign({}, p, { estado: 'revisando' }) : (VG.espera.some(e => e.k === k) ? Object.assign({}, p, { estado: 'fila', naVez: true }) : p); }
/** Os PRs que a lista mostra agora (busca + filtro), do número maior pro menor. */
/* os PRs do projeto escolhido na coluna da esquerda ('' = todos os projetos) */
function vgDoProj() { if (VG.proj && !((VG.cfg && VG.cfg.repos) || []).some(r => r.slug === VG.proj)) VG.proj = ''; return VG.proj ? VG.prs.filter(p => p.slug === VG.proj) : VG.prs; }
function vgVisiveis() { return vgOrdena(vgFiltra(vgBusca(vgDoProj().map(vgVisto), VG.busca), VG.filtro)); }
function vgSelecionados() { return VG.prs.filter(p => VG.sel[vgChave(p)]); }

async function vgCarrega() {
  try { VG.cfg = await invokeQuiet('vigia_config'); } catch (e) { VG.cfg = { repos: [], cadaMin: 10, ligado: true }; }
  try { VG.prs = await invokeQuiet('vigia_listar') || []; } catch (_) { VG.prs = []; }
  VG.carregado = true;
  try {
    const paths = ((typeof projects !== 'undefined' && projects) || []).map(x => x.path).filter(Boolean);
    VG.sug = paths.length ? (await invokeQuiet('vigia_slugs', { paths }) || []) : [];
  } catch (_) { VG.sug = []; }
  vgPaint();
}
async function vgSalva() {
  try { VG.cfg = await invoke('vigia_config_salvar', { config: VG.cfg }); } catch (e) { showErr(e, 'Não consegui guardar a configuração do Vigia'); }
  vgPaint();
}

/** Confere os PRs dos repositórios ligados, tira os que foram mergeados/fechados e põe na espera o que precisa de revisão.
 *  `manual` = a pessoa clicou. Não espera as revisões acabarem: elas seguem nas vagas, e a próxima conferência pode rodar no meio. */
async function vgConferir(manual) {
  if (VG.varrendo) { if (manual) toast('o Vigia já está conferindo', 'info'); return; }
  if (!VG.cfg) await vgCarrega();
  if (!VG.cfg || !(VG.cfg.repos || []).some(r => r.ativo !== false)) { if (manual) toast('Escolha pelo menos um repositório pra vigiar.', 'info'); return; }
  if (!manual && VG.cfg.ligado === false) return;
  VG.varrendo = true; VG.msg = 'conferindo os PRs abertos…'; vgPaint();
  try {
    const r = await invokeQuiet('vigia_varrer');
    VG.prs = (r && r.prs) || []; VG.erros = (r && r.erros) || []; VG.quando = Date.now();
    vgSairam((r && r.sairam) || []);
    const cand = VG.prs.filter(p => p.estado === 'fila' && !VG.rodando[vgChave(p)] && !VG.espera.some(e => e.k === vgChave(p)));
    VG.msg = '';
    vgEnfileira(vgFila(cand).map(vgChave), false);
  } catch (e) {
    VG.msg = 'Não consegui conferir os PRs: ' + vgErro(e);
  }
  VG.varrendo = false; vgPaint();
}
/** PRs que deixaram de estar abertos: saem da seleção, da espera e da tela, e a pessoa fica sabendo. */
function vgSairam(L) {
  if (!L.length) return;
  for (const x of L) { const k = x.slug + '#' + x.number; delete VG.sel[k]; delete VG.aberto[k]; if (VG.ver === k) VG.ver = ''; delete VG.marcados[k]; delete VG.rascunho[k]; VG.espera = VG.espera.filter(e => e.k !== k); if (VG.rodando[k]) invoke('vigia_parar', { chave: k }).catch(() => {}); }
  const m = L.filter(x => x.como === 'mergeado').length, f = L.length - m, um = L.length === 1 ? L[0] : null;
  toast('Vigia — ' + (um ? um.slug.split('/').pop() + ' #' + um.number + ' foi ' + um.como : [m ? nPl(m, 'PR mergeado', 'PRs mergeados') : '', f ? nPl(f, 'PR fechado', 'PRs fechados') : ''].filter(Boolean).join(' e ')) + ' — ' + (L.length === 1 ? 'saiu' : 'saíram') + ' da lista.', 'info');
}

// @vigia-fila-inicio
/** Modo automático: revisão terminada num repositório em que a pessoa ligou → comenta e/ou aprova o PR sozinho.
 *  A regra (o que aprova, o que só comenta) e as travas (commit certo, uma vez só) são do motor: vigia_publicar. */
async function vgAuto(novo) {
  const cfg = ((VG.cfg && VG.cfg.repos) || []).find(r => r.slug === novo.slug);
  if (!cfg || !cfg.auto || novo.meu || novo.estado !== 'pronto' || novo.desatualizado || !novo.revisadoSha) return;
  const k = vgChave(novo), i = VG.prs.findIndex(x => vgChave(x) === k);
  try {
    const r = await invoke('vigia_publicar', { slug: novo.slug, number: novo.number, corpo: vgComentario(novo, null), sha: novo.revisadoSha });
    if (i >= 0) VG.prs[i] = r;
    if (VG.feitos) VG.feitos.L = [];
    const nome = novo.slug.split('/').pop() + ' #' + novo.number;
    if (r.autoFez === 'aprovou') toast('Vigia — ' + nome + ' aprovado no GitHub (nada grave encontrado)', 'ok');
    else if (r.autoFez === 'comentou') toast('Vigia — ' + nome + ': comentei os achados no PR', 'info');
  } catch (e) { if (i >= 0) { VG.prs[i].autoErro = vgErro(e); VG.prs[i].autoErroSha = novo.revisadoSha; } }
}
/** "Publicar agora": a pessoa manda publicar uma revisão que ficou sem ir pro GitHub (a mesma regra e as mesmas travas do automático). */
async function vgPublicar(k) {
  const p = vgPr(k); if (!p || !p.revisadoSha) return;
  const cfg = ((VG.cfg && VG.cfg.repos) || []).find(r => r.slug === p.slug) || {};
  if (!(await askYes('Publicar esta revisão no PR #' + p.number + ' de ' + p.slug + ', em seu nome?\n\n' + (cfg.auto === 'aprovar' ? 'Sem achado médio, alto ou crítico ele APROVA o PR; com achado, só comenta.' : 'Ele comenta os achados no PR. Sem achado, não escreve nada.') + ' Quem acompanha o PR é avisado pelo GitHub.'))) return;
  try {
    const r = await invoke('vigia_publicar', { slug: p.slug, number: p.number, corpo: vgComentario(p, null), sha: p.revisadoSha });
    const i = VG.prs.findIndex(x => vgChave(x) === k); if (i >= 0) VG.prs[i] = r;
    if (VG.feitos) VG.feitos.L = [];
    toast(r.autoFez === 'aprovou' ? 'PR #' + p.number + ' aprovado no GitHub' : r.autoFez === 'comentou' ? 'Comentei no PR #' + p.number : 'Nada publicado' + (r.autoMotivo ? ': ' + r.autoMotivo : ''), r.autoFez === 'nada' ? 'info' : 'ok');
  } catch (e) { const q = vgPr(k); if (q) { q.autoErro = vgErro(e); q.autoErroSha = p.revisadoSha; } showErr(e, 'Não consegui publicar no PR #' + p.number); }
  vgPaint();
}
/** Põe PRs na espera e começa os que couberem nas vagas (até 4 ao mesmo tempo). */
function vgEnfileira(chaves, manual) {
  let n = 0;
  for (const k of (chaves || [])) { if (!vgPr(k) || VG.rodando[k] || VG.espera.some(e => e.k === k)) continue; VG.espera.push({ k, manual: !!manual }); n++; }
  /* a espera inteira fica em ordem: primeiro o que a pessoa pediu, depois o automático — e, em cada parte, do PR de número MAIOR pro menor
     (um PR novo que chega numa conferência passa na frente dos antigos que ainda esperam) */
  const num = e => { const p = vgPr(e.k); return p ? (+p.number || 0) : 0; };
  VG.espera.sort((a, b) => (b.manual ? 1 : 0) - (a.manual ? 1 : 0) || num(b) - num(a) || String(a.k).localeCompare(String(b.k)));
  vgBomba(); return n;
}
function vgBomba() {
  let cabem = vgCabem(vgNRodando(), VG.espera.length, VG_VAGAS);
  while (cabem-- > 0) { const e = VG.espera.shift(), p = e && vgPr(e.k); if (p) vgRoda(p, e.manual); }
  vgPaint();
}
async function vgRoda(p, manual) {
  const k = vgChave(p), usadas = Object.values(VG.rodando).map(x => x.vaga);
  let vaga = 0; while (usadas.includes(vaga)) vaga++;
  VG.rodando[k] = { vaga, manual: !!manual, agora: 'baixando o PR numa pasta isolada…' }; vgPaint();
  try {
    const novo = await invoke('vigia_revisar', { slug: p.slug, number: p.number, model: null, vaga });
    if (!manual) vgContaUma();
    const i = VG.prs.findIndex(x => vgChave(x) === k); if (i >= 0) VG.prs[i] = novo;
    const c = vgConta(novo.achados), pb = vgProblema(novo), nReg = pb.risco + pb.semMotivo;
    if (novo.estado === 'pronto' && (c.total || nReg)) {
      const grave = c.critica + c.alta + pb.risco;
      const tx = p.slug.split('/').pop() + ' #' + p.number + (novo.autor ? ' (' + novo.autor + ')' : '') + ': ' + [c.total ? c.total + (c.total === 1 ? ' achado' : ' achados') + (c.critica + c.alta ? ' (' + (c.critica + c.alta) + (c.critica + c.alta === 1 ? ' grave' : ' graves') + ')' : '') : '', nReg ? nReg + (nReg === 1 ? ' mudança de regra pra olhar' : ' mudanças de regra pra olhar') : ''].filter(Boolean).join(' · ');
      if (grave && typeof pushNotif === 'function') pushNotif('Vigia de PRs', tx);
      toast('Vigia — ' + tx, grave ? 'warn' : 'info');
      VG.aberto[k] = VG.aberto[k] !== false && !!grave;
    } else if (manual && novo.estado === 'pronto') toast('Vigia — nada encontrado no #' + p.number, 'ok');
    await vgAuto(novo);
  } catch (e) {
    const m = vgErro(e), q = vgPr(k);
    if (/VIGIA_FECHADO/.test(m)) { VG.prs = VG.prs.filter(x => vgChave(x) !== k); delete VG.sel[k]; }
    else if (/VIGIA_CHEIO/.test(m)) { VG.espera.unshift({ k, manual: !!manual }); }
    else if (q && /VIGIA_STOPPED/.test(m)) { q.estado = 'fila'; }
    else if (q) { q.estado = 'erro'; q.erro = m; if (manual) showErr(e, 'O Vigia não conseguiu revisar o PR #' + p.number); }
  }
  delete VG.rodando[k];
  // vaga cheia no motor (outra janela do app, por exemplo): espera um pouco antes de tentar de novo, pra não girar em falso
  if (VG.espera.length && VG.espera[0].k === k) setTimeout(vgBomba, 4000); else vgBomba();
}
function vgRevisarAgora(k) {
  if (VG.rodando[k]) return toast('esse PR já está sendo revisado', 'info');
  if (!vgEnfileira([k], true) && VG.espera.some(e => e.k === k)) return toast('esse PR já está na espera', 'info');
  if (VG.espera.some(e => e.k === k)) toast('As ' + VG_VAGAS + ' vagas estão ocupadas — este PR entra assim que uma liberar.', 'info');
}
function vgRevisarMarcados() {
  const L = vgSelecionados(); if (!L.length) return toast('Marque os PRs que quer revisar.', 'info');
  const n = vgEnfileira(L.map(vgChave), true);
  toast(n ? ('Vigia — ' + nPl(n, 'PR na revisão', 'PRs na revisão') + (n > VG_VAGAS ? ', ' + VG_VAGAS + ' por vez' : '')) : 'Esses PRs já estão sendo revisados.', 'info');
}
function vgParar() { VG.espera = []; invoke('vigia_parar', { chave: null }).catch(() => {}); vgPaint(); }
// @vigia-fila-fim

// ---------------------------------------------------------------- relatório (o artefato com os problemas encontrados)
function vgAgoraTx() { const d = new Date(), z = n => String(n).padStart(2, '0'); return d.getFullYear() + '-' + z(d.getMonth() + 1) + '-' + z(d.getDate()) + ' ' + z(d.getHours()) + ':' + z(d.getMinutes()); }
function vgRelAbrir(chaves) {
  let L = (chaves ? chaves.map(vgPr).filter(Boolean) : vgSelecionados());
  if (!L.length) L = vgVisiveis().map(p => vgPr(vgChave(p))).filter(p => p && (p.revisadoEm || (p.achados || []).length));
  if (!L.some(p => p.revisadoEm || (p.achados || []).length)) return toast('Nenhum desses PRs foi revisado ainda — revise primeiro.', 'info');
  const quando = vgAgoraTx();
  VG.rel = { md: vgRelatorio(L, VG.marcados, quando), nome: vgRelNome(L, quando), n: L.length, salvo: null };
  vgPaint(); const pg = $id('vigiaPage'); if (pg) pg.scrollTop = 0;
}
/** A página do relatório pra abrir fora do app: o mesmo texto, já formatado, sem depender de nada. */
function vgRelPagina(md) {
  return '<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Vigia de PRs — problemas encontrados</title><style>:root{color-scheme:light dark}body{font:15px/1.55 system-ui,sans-serif;max-width:860px;margin:0 auto;padding:32px 20px 80px}h1{font-size:24px}h2{font-size:18px;margin-top:36px;padding-top:18px;border-top:1px solid}h3{font-size:15px;margin-top:22px}pre{padding:10px 12px;border:1px solid;border-radius:6px;overflow-x:auto;white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px}code{font-family:ui-monospace,monospace;font-size:.92em}table{border-collapse:collapse;width:100%}td,th{border:1px solid;padding:5px 9px;text-align:left;font-size:13px}</style></head><body>' + mdToHtml(md) + '</body></html>';
}
async function vgRelSalvar() {
  const r = VG.rel; if (!r) return;
  try { r.salvo = await invoke('vigia_relatorio_salvar', { nome: r.nome, md: r.md, html: vgRelPagina(r.md) }); toast('Relatório guardado em ' + r.salvo.pasta, 'ok'); }
  catch (e) { showErr(e, 'Não consegui guardar o relatório'); }
  vgPaint();
}
function vgRelHtml() {
  const r = VG.rel;
  return `<div class="vgpg vgrel">
    <header class="vgh">
      <div><button type="button" class="btn sm quiet" id="vgRelVolta">← voltar pros PRs</button><h1>Problemas encontrados</h1><p>${nPl(r.n, 'PR', 'PRs')} neste relatório. Em cada PR entram só os achados que você deixou marcados.</p></div>
      <div class="vgh-a">
        <button type="button" class="btn sm" id="vgRelCopia">copiar</button>
        <button type="button" class="btn sm primary" id="vgRelSalva">${r.salvo ? 'guardar de novo' : 'Guardar como arquivo'}</button>
        ${r.salvo ? '<button type="button" class="btn sm" id="vgRelPasta">mostrar na pasta</button>' : ''}
      </div>
    </header>
    ${r.salvo ? `<p class="vgnota">Guardado em <span class="mono">${esc(r.salvo.md)}</span>${r.salvo.html ? ' e na versão em página (.html), na mesma pasta.' : '.'}</p>` : ''}
    <article class="mdview vgrel-d" id="vgRelDoc">${mdToHtml(r.md)}</article>
  </div>`;
}

async function vgAdicionar(tx) {
  const slug = vgSlug(tx);
  if (!slug) return toast('Escreva como dono/repositório (ex.: minha-org/loja-web) ou cole o endereço do GitHub.', 'warn');
  if ((VG.cfg.repos || []).some(r => r.slug.toLowerCase() === slug.toLowerCase())) return toast('Esse repositório já está na lista.', 'info');
  VG.msg = 'conferindo ' + slug + '…'; vgPaint();
  try {
    const r = await invoke('vigia_repo_conferir', { slug });
    VG.cfg.repos = (VG.cfg.repos || []).concat([{ slug: r.slug, ativo: true, rodar: false, conta: r.conta || '' }]);
    VG.msg = ''; await vgSalva();
    toast(r.slug + ' entrou no Vigia. Por padrão ele só LÊ o código; ligue "rodar provas" se quiser que ele teste.', 'ok');
    vgConferir(true);
  } catch (e) { VG.msg = ''; vgPaint(); showErr(e, 'Não consegui adicionar ' + slug); }
}

// ---------------------------------------------------------------- tela
function vgRepoHtml(r, i) {
  const n = vgProjNumeros(VG.prs, r.slug), on = VG.proj === r.slug, nome = String(r.slug).split('/')[1];
  const modo = r.ativo === false ? 'parado' : r.auto === 'aprovar' ? 'aprova sozinho' : r.auto === 'comentar' ? 'comenta sozinho' : 'só avisa';
  return `<div class="vgrepo${r.ativo === false ? ' off' : ''}${on ? ' on' : ''}">
    <button type="button" class="vgrepo-n" data-vgproj="${escA(r.slug)}" aria-pressed="${on}" title="Mostrar só os PRs de ${escA(r.slug)}${r.conta ? ' (conta ' + escA(r.conta) + ')' : ''} e os ajustes dele">
      <span class="vgrepo-t"><b>${esc(nome || r.slug)}</b></span>
      ${n.alertas ? `<span class="sbcnt vgrepo-a" title="${n.alertas === 1 ? '1 PR com problema, ainda não lido' : n.alertas + ' PRs com problema, ainda não lidos'}">${n.alertas}</span>` : ''}
      <span class="vgrepo-c">${n.abertos ? nPl(n.abertos, 'PR aberto', 'PRs abertos') : 'nenhum PR aberto'}${n.espera ? ' · ' + n.espera + ' na fila' : ''} · <span class="vgrepo-m${r.auto ? ' on' : ''}">${modo}</span></span>
    </button>
    <details class="vgcfg"${on || VG.cfgAberto === r.slug ? ' open' : ''} data-vgcfg="${escA(r.slug)}"><summary>ajustes de ${esc(nome || r.slug)}${r.rodar ? ' · roda provas' : ''}</summary>
      <label class="vgtg" title="Conferir os PRs deste repositório"><input type="checkbox" data-vgativo="${i}"${r.ativo === false ? '' : ' checked'}> vigiar</label>
      <label class="vgtg" title="Deixa o Vigia EXECUTAR código do PR numa pasta isolada pra provar cada suspeita. Ligue só em repositórios em que você confia em quem abre PR."><input type="checkbox" data-vgrodar="${i}"${r.rodar ? ' checked' : ''}> rodar provas</label>
      <label class="vgtg vgtg-s" title="O que o Vigia faz no GitHub, em seu nome, quando termina de revisar um PR deste repositório">ao terminar <select class="in" data-vgauto="${i}">${Object.keys(VG_AUTO).map(k => `<option value="${k}"${(r.auto || '') === k ? ' selected' : ''}>${VG_AUTO[k]}</option>`).join('')}</select></label>
      <button type="button" class="btn sm quiet" data-vgtira="${i}" title="Tirar da lista">tirar da lista</button>
    </details>
  </div>`;
}
function vgAchadoHtml(a, i, k) {
  const marc = VG.marcados[k], on = !marc || marc.includes(i), id = k + ':' + i, f = vgFrase(a), onde = a.arquivo ? a.arquivo + (a.linha ? ':' + a.linha : '') : '';
  /* fechado: só o que dá pra ler de relance (peso, título, uma frase). O caminho no código, a prova e a correção abrem com um clique. */
  return `<li class="vgach g-${esc(a.gravidade)}">
    <details data-vgach="${escA(id)}"${VG.achAberto[id] ? ' open' : ''}>
      <summary><input type="checkbox" data-vgmarca="${escA(k)}" data-i="${i}"${on ? ' checked' : ''} aria-label="incluir este achado no comentário e na tarefa" title="incluir no comentário e na tarefa">
        <span class="vgach-c"><span class="vgach-m"><span class="vgg">${esc(VG_GRAV[a.gravidade] || a.gravidade)}</span> · ${esc(VG_TIPO[a.tipo] || a.tipo)} · <span class="vgprova ${a.confirmado ? 'ok' : ''}" title="${a.confirmado ? 'O Vigia rodou uma prova e reproduziu o problema' : 'Suspeita lida no código — não foi executada'}">${a.confirmado ? 'provado' : 'suspeita'}</span></span>
        <b>${esc(a.titulo)}</b>${f.frase ? `<span class="vgach-f">${esc(f.frase)}</span>` : ''}</span></summary>
      <div class="vgach-b">
        ${onde ? `<div class="vgarq mono">${esc(onde)}${a.confianca ? ' · confiança ' + esc(VG_GRAV[a.confianca] ? VG_GRAV[a.confianca].toLowerCase() : a.confianca) : ''}${a.soPrimeira ? ' · a contraprova não confirmou nem descartou este' : ''}</div>` : ''}
        ${a.explicacao ? `<div class="vgtx"><span class="cmdhint">O caminho no código</span>${mdToHtml(a.explicacao)}</div>` : ''}
        ${a.prova ? `<div class="vgtx"><span class="cmdhint">${a.confirmado ? 'A prova que rodou' : 'O que ele observou'}</span><pre>${esc(a.prova)}</pre></div>` : ''}
        ${a.correcao ? `<div class="vgfix"><span class="cmdhint">Como corrigir</span>${mdToHtml(a.correcao)}</div>` : ''}
      </div>
    </details>
  </li>`;
}
/** "O que ele fez sozinho": os PRs que o Vigia aprovou ou comentou no automático — inclusive os que já foram mergeados. */
async function vgFeitosAbrir() {
  VG.feitos = VG.feitos || { L: [] }; VG.feitos.aberto = true; vgPaint();
  try { VG.feitos.L = await invoke('vigia_feitos') || []; } catch (e) { showErr(e, 'Não consegui ler o histórico do Vigia'); }
  vgPaint();
}
function vgFeitosHtml() {
  const T = (VG.feitos && VG.feitos.L) || [], L = vgFeitosFiltra(T, VG.feitosF, VG.feitosQ), nA = T.filter(x => x.fez === 'aprovou').length, nC = T.filter(x => x.fez === 'comentou').length;
  const quando = ms => { try { return new Date(ms).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' }); } catch (_) { return ''; } };
  return `<div class="vgpg vgrel">
    <header class="vgh"><div><button type="button" class="btn sm quiet" id="vgFeitosVolta">← voltar pros PRs</button><h1>O que o Vigia fez sozinho</h1><p>Os PRs que ele aprovou ou comentou no GitHub, em seu nome, no modo automático. Ficam aqui mesmo depois de mergeados. ${T.length ? nA + (nA === 1 ? ' aprovação' : ' aprovações') + ' · ' + nC + (nC === 1 ? ' comentário' : ' comentários') : ''}</p></div></header>
    ${T.length ? `<div class="vgbar">
      <input class="in vgbar-q" id="vgFeitosQ" type="search" value="${escA(VG.feitosQ)}" placeholder="pesquisar: número, título, autor, repositório…" autocomplete="off" spellcheck="false" aria-label="pesquisar no histórico">
      <select class="in vgbar-f" id="vgFeitosF" aria-label="mostrar">${[['todos', 'tudo'], ['aprovou', 'só o que aprovou'], ['comentou', 'só o que comentou']].map(o => `<option value="${o[0]}"${VG.feitosF === o[0] ? ' selected' : ''}>${o[1]}</option>`).join('')}</select>
    </div>` : ''}
    ${L.length ? `<div class="vgft-w"><table class="vgft"><thead><tr><th>Quando</th><th>O que fez</th><th>PR</th><th>Autor</th><th>O que havia</th><th></th></tr></thead><tbody>${L.map(x => `<tr>
      <td class="nw">${esc(quando(x.em))}</td>
      <td><span class="vgselo t-${x.fez === 'aprovou' ? 'ok' : 'warn'}">${x.fez === 'aprovou' ? 'aprovou' : 'comentou'}</span></td>
      <td><b>${esc(x.title || '')}</b><small>${esc(x.slug)} <span class="mono">#${x.number}</span> → ${esc(x.base || '')} · commit <span class="mono">${esc(String(x.sha || '').slice(0, 9))}</span></small></td>
      <td><strong>${esc(x.autor || '?')}</strong></td>
      <td>${esc(vgFeitoTx(x))}</td>
      <td class="nw">${x.revisaoUrl || x.url ? `<button type="button" class="btn sm quiet" data-vglink="${escA(x.revisaoUrl || x.url)}">ver no GitHub ↗</button>` : ''}</td>
    </tr>`).join('')}</tbody></table></div>` : `<p class="cmdhint">${T.length ? 'Nada no histórico bate com a pesquisa.' : 'Ele ainda não aprovou nem comentou nenhum PR sozinho. Isso só acontece nos repositórios em que você escolher "comentar sozinho" ou "comentar e aprovar sozinho".'}</p>`}
  </div>`;
}
function vgMudancaHtml(m) {
  return `<li class="vgmud a-${esc(m.avaliacao)}">
    <div class="vgach-h"><span class="vgg">${esc(VG_AVAL[m.avaliacao] || m.avaliacao)}</span><b>${esc(m.titulo)}</b></div>
    ${m.arquivo ? `<div class="vgarq mono">${esc(m.arquivo)}${m.linha ? ':' + m.linha : ''}</div>` : ''}
    ${m.antes || m.depois ? `<div class="vgad"><span><small>antes</small>${esc(m.antes || '?')}</span><i aria-hidden="true">→</i><span><small>depois</small>${esc(m.depois || '?')}</span></div>` : ''}
    <div class="vgtx"><span class="cmdhint">O que o autor disse</span><p>${m.motivo ? esc(m.motivo) : '<em>Nada — a mudança não está explicada na descrição do PR nem nos commits.</em>'}</p></div>
    ${m.porque ? `<div class="vgtx"><span class="cmdhint">Faz sentido?</span>${mdToHtml(m.porque)}</div>` : ''}
  </li>`;
}
/** Uma linha da lista da esquerda: título, quem abriu, o selo da revisão e o que foi publicado no GitHub. */
function vgPrHtml(p) {
  const k = vgChave(p), s = vgSelo(p), rod = VG.rodando[k], alerta = vgAlerta(p), on = VG.noPainel === k;
  const cfg = (VG.cfg.repos || []).find(r => r.slug === p.slug) || {}, gh = vgGithub(p, cfg.auto || '');
  return `<article class="vgpr${on ? ' on' : ''}${VG.sel[k] ? ' vgmarc' : ''}${alerta ? ' vgalerta' : ''}" data-vgk="${escA(k)}">
    <div class="vgpr-l"><input type="checkbox" class="vgpr-c" data-vgsel="${escA(k)}"${VG.sel[k] ? ' checked' : ''} aria-label="marcar o PR #${p.number} de ${escA(p.slug)}">
    <button type="button" class="vgpr-h" data-vgabre="${escA(k)}" aria-current="${on}">
      <span class="vgpr-t"><b>${esc(p.title || '')}</b><small><span class="vgnum mono">#${p.number}</span> · <strong>${esc(p.autor || '?')}</strong>${VG.proj ? '' : ' · ' + esc(String(p.slug).split('/').pop())}</small></span>
      <span class="vgpr-s"><span class="vgselo t-${s.tom}">${rod ? '<span class="pltyping"><i></i><i></i><i></i></span> revisando' : esc(p.naVez ? 'esperando uma vaga' : s.tx)}</span>${gh.curto ? `<small class="vggh t-${gh.tom}">${esc(gh.curto)}</small>` : ''}</span>
    </button></div></article>`;
}
/** A leitura da direita: o que o PR faz, por que está bom (ou o que precisa de atenção) e o que foi dito no GitHub. */
function vgDocHtml(p) {
  if (!p) return `<article class="vgdoc vgdoc-0"><h1>Escolha um PR na lista</h1><p>A explicação dele aparece aqui: o que o PR faz, por que está bom — ou o que precisa de atenção — e o que o Vigia publicou no GitHub.</p></article>`;
  const k = vgChave(p), c = vgConta(p.achados), rod = VG.rodando[k], rev = !!rod, cfg = (VG.cfg.repos || []).find(r => r.slug === p.slug) || {};
  const M = p.mudancas || [], cb = p.cobertura, alerta = vgAlerta(p), x = vgProblema(p), lido = !alerta && x.tem && !!p.lidoSha && p.lidoSha === p.revisadoSha;
  const v = vgVeredito(p), s = vgSelo(p), gh = vgGithub(p, cfg.auto || ''), ha = t => (t && typeof cmdHa === 'function') ? cmdHa(t) : '';
  const pronto = p.estado === 'pronto' && !!p.revisadoEm, bom = pronto && !x.tem, faz = p.oQueFaz || p.resumo || '';
  const conf = (cb && cb.conferido) || [], desc = p.descartados || [];
  return `<article class="vgdoc" data-vgdoc="${escA(k)}">
    <p class="vgdoc-e"><span>${esc(p.slug)} <span class="mono">#${p.number}</span></span><span><strong>${esc(p.autor || 'autor desconhecido')}</strong> → ${esc(p.base || '')}</span>${cfg.rodar ? '' : '<span>só leitura do código</span>'}<button type="button" class="btn sm quiet" data-vglink="${escA(p.url || '')}">abrir no GitHub ↗</button></p>
    <h1>${esc(p.title || '')}</h1>
    <div class="vgver t-${v.tom}"><b>${rev ? '<span class="pltyping"><i></i><i></i><i></i></span> ' : ''}${esc(v.titulo)}</b><span>${rev ? esc(rod.agora || 'revisando…') : esc(p.naVez ? 'esperando uma vaga' : s.tx)}${p.revisadoEm ? ' · revisado ' + esc(ha(p.revisadoEm)) : ''}</span></div>
    <div class="vggit t-${gh.tom}" data-vggit><div><span class="cmdhint">No GitHub</span><p>${esc(gh.tx)}${gh.quando ? ' <small>' + esc(ha(gh.quando)) + '</small>' : ''}</p></div>${gh.url ? `<button type="button" class="btn sm" data-vglink="${escA(gh.url)}">ver o que foi publicado ↗</button>` : ''}${gh.acao ? `<button type="button" class="btn sm primary" data-vgpublica="${escA(k)}">Publicar agora</button>` : ''}</div>
    ${alerta ? `<p class="vgnota bad vgnota-a"><span>Este PR está em alerta: tem problema e você ainda não marcou como lido.</span><button type="button" class="btn sm" data-vglido="${escA(k)}">Li — tirar o alerta</button></p>` : lido ? `<p class="vgnota vgnota-a"><span>Você marcou esta revisão como lida${p.lidoEm ? ' ' + esc(ha(p.lidoEm)) : ''}.</span><button type="button" class="btn sm quiet" data-vgnaolido="${escA(k)}">devolver o alerta</button></p>` : ''}
    ${p.desatualizado && pronto ? '<p class="vgnota">O PR recebeu commit novo depois desta revisão — o que está abaixo é do commit anterior.</p>' : ''}
    ${pronto && p.reaproveitado && p.reaproveitado.number ? `<p class="vgnota">${Number(p.reaproveitado.number) === Number(p.number) ? 'O conteúdo é o mesmo de um commit que o Vigia já revisou neste PR' : 'O conteúdo é o mesmo do PR #' + esc(String(p.reaproveitado.number)) + (p.reaproveitado.base ? ' (para ' + esc(String(p.reaproveitado.base)) + ')' : '')} — o parecer é o mesmo, sem revisar de novo. “Revisar de novo” faz uma leitura nova.</p>` : ''}
    ${p.estado === 'erro' ? `<p class="vgnota bad">${esc(p.erro || 'A revisão falhou.')}</p>` : ''}
    ${faz ? `<section class="vgdoc-s"><h2>O que este PR faz</h2><div class="vgdoc-t">${mdToHtml(faz)}</div></section>` : (p.corpo ? `<section class="vgdoc-s"><h2>O que o autor escreveu <small>ainda sem revisão do Vigia</small></h2><div class="vgdoc-t vgdoc-autor">${mdToHtml(String(p.corpo).slice(0, 3000))}</div></section>` : '')}
    ${bom ? `<section class="vgdoc-s"><h2>Por que está bom</h2><div class="vgdoc-t">${p.veredito ? mdToHtml(p.veredito) : '<p>Ele não achou brecha de segurança, código mal escrito nem função usada do jeito errado no que este PR mudou.</p>'}${conf.length ? `<p class="vgdoc-l">O que ele conferiu:</p><ul class="vgok">${conf.map(t => `<li>${esc(t)}</li>`).join('')}</ul>` : ''}</div></section>` : ''}
    ${pronto && !bom ? `<section class="vgdoc-s"><h2>O que precisa de atenção</h2>${p.veredito ? `<div class="vgdoc-t">${mdToHtml(p.veredito)}</div>` : ''}</section>` : ''}
    ${M.length ? `<section class="vgdoc-s"><h2>Mudanças de regra <small>${M.length} · como era, como ficou, o que o autor disse e se faz sentido</small></h2><ul class="vgachs">${M.map(vgMudancaHtml).join('')}</ul></section>` : ''}
    ${c.total ? `<section class="vgdoc-s"><h2>${bom ? 'Detalhes que ele anotou' : 'Brechas e código'} <small>${c.total === 1 ? '1 achado' : c.total + ' achados'}${c.provados ? ' · ' + c.provados + ' com prova' : ''}</small>${c.total > 1 ? `<button type="button" class="btn sm quiet" data-vgachtodos="${escA(k)}">${p.achados.every((_, i) => VG.achAberto[k + ':' + i]) ? 'fechar todos' : 'abrir todos'}</button>` : ''}</h2><ul class="vgachs">${p.achados.map((a, i) => vgAchadoHtml(a, i, k)).join('')}</ul></section>` : ''}
    ${pronto && p.contraprova !== undefined ? `<details class="vgdet vgcob"${bom ? '' : ' open'}><summary>Como foi conferido: ${cb && cb.alterados ? 'leu ' + (cb.lidos || 0) + ' de ' + cb.alterados + ' arquivos' : 'cobertura não informada'} · ${p.contraprova === 'feita' ? 'contraprova feita' + (desc.length ? ', ' + desc.length + (desc.length === 1 ? ' suspeita descartada' : ' suspeitas descartadas') : '') : '<b>sem contraprova</b>'}</summary>
        ${p.contraprova === 'feita' ? '' : '<p class="vgnota bad">A segunda passada (contraprova) não fechou — o que está aqui é só da primeira. Vale revisar de novo.</p>'}
        ${cb && (cb.naoVistos || []).length ? `<p class="vgnota bad">Não viu: ${cb.naoVistos.map(esc).join('; ')}</p>` : ''}
        ${!bom && conf.length ? `<span class="cmdhint">O que ele conferiu</span><ul class="vgcl">${conf.map(t => `<li>${esc(t)}</li>`).join('')}</ul>` : ''}
        ${desc.length ? `<span class="cmdhint">Suspeitas que a contraprova derrubou</span><ul class="vgcl">${desc.map(d => `<li><b>${esc(d.titulo)}</b>${d.motivo ? ' — ' + esc(d.motivo) : ''}</li>`).join('')}</ul>` : ''}
      </details>` : (pronto ? '<p class="cmdhint">Revisão feita antes do método novo (sem contraprova nem análise das mudanças de regra). "Revisar de novo" refaz com ele.</p>' : '')}
    ${VG.rascunho[k] !== undefined ? `<div class="vgcom"><span class="cmdhint">Este é o texto que vai pro PR, em seu nome. Confira e edite antes de enviar.</span><textarea class="in" data-vgtexto="${escA(k)}" rows="12">${esc(VG.rascunho[k])}</textarea>
        <div class="vgacts"><button type="button" class="btn sm primary" data-vgenvia="${escA(k)}">Comentar no PR</button><button type="button" class="btn sm quiet" data-vgcancela="${escA(k)}">cancelar</button></div></div>`
      : `<footer class="vgacts vgdoc-f">
        ${rev ? `<button type="button" class="btn sm" data-vgpara1="${escA(k)}">parar esta revisão</button>` : `<button type="button" class="btn sm${p.estado === 'fila' || p.estado === 'erro' ? ' primary' : ''}" data-vgrevisa="${escA(k)}"${p.naVez ? ' disabled' : ''}>${p.naVez ? 'esperando uma vaga…' : p.revisadoEm ? 'Revisar de novo' : 'Revisar agora'}</button>`}
        ${c.total || M.some(m => m.avaliacao !== 'faz-sentido') ? `<button type="button" class="btn sm" data-vgcomenta="${escA(k)}">Comentar no PR…</button><button type="button" class="btn sm" data-vgtarefa="${escA(k)}">Criar tarefa pra corrigir</button><button type="button" class="btn sm" data-vgrel1="${escA(k)}">Gerar relatório</button><button type="button" class="btn sm quiet" data-vgcopia="${escA(k)}">copiar</button>` : ''}
        ${p.revisadoEm ? `<span class="vgdoc-m">commit <span class="mono">${esc(String(p.revisadoSha || '').slice(0, 9))}</span> · ${p.rodou ? 'rodando provas' : 'só leitura'}${p.ms ? ' · ' + Math.round(p.ms / 1000) + ' s' : ''}</span>` : ''}
      </footer>`}
  </article>`;
}
function vgHtml() {
  if (!VG.carregado) return `<div class="vgpg"><p class="cmdhint">carregando…</p></div>`;
  if (VG.rel) return vgRelHtml();
  if (VG.feitos && VG.feitos.aberto) return vgFeitosHtml();
  const R = VG.cfg.repos || [], falta = VG.sug.filter(s => !R.some(r => r.slug.toLowerCase() === s.toLowerCase())).slice(0, 8);
  const prs = vgVisiveis(), total = vgDoProj().length, nSel = vgSelecionados().length, nRod = vgNRodando(), nEsp = VG.espera.length;
  const todosVis = prs.length > 0 && prs.every(p => VG.sel[vgChave(p)]), comRev = VG.prs.filter(p => p.revisadoEm || (p.achados || []).length).length;
  const L = vgLista(prs);
  /* o PR da leitura: o que a pessoa clicou; sem clique, o primeiro em alerta — ou o mais novo da lista */
  const escolhido = (VG.ver && vgPr(VG.ver)) ? vgVisto(vgPr(VG.ver)) : (L.alertas[0] || L.resto[0] || null);
  VG.noPainel = escolhido ? vgChave(escolhido) : '';
  return `<div class="vgpg">
    <header class="vgh">
      <div><h1>Vigia de PRs</h1><p>Um agente revisa os PRs abertos dos seus projetos atrás de brecha de segurança, código mal escrito e regra que mudou sem explicação. Nada é comentado no GitHub sem o seu clique — a não ser nos projetos em que você ligar "comentar" ou "aprovar sozinho".</p></div>
      <div class="vgh-a">
        <label class="vgtg" title="Desligado, ele só confere quando você clica"><input type="checkbox" id="vgLigado"${VG.cfg.ligado === false ? '' : ' checked'}> conferir sozinho a cada <select class="in" id="vgCada">${[5, 10, 15, 30, 60].map(m => `<option value="${m}"${+VG.cfg.cadaMin === m ? ' selected' : ''}>${m} min</option>`).join('')}</select></label>
        <button type="button" class="btn sm quiet" id="vgFeitos" title="Os PRs que ele aprovou ou comentou sozinho, no modo automático">O que ele fez sozinho</button>
        ${nRod || nEsp ? `<button type="button" class="btn sm" id="vgPara">${(typeof IC !== 'undefined' && IC.stop) || ''} parar as revisões</button>` : ''}
        <button type="button" class="btn sm${nRod || nEsp ? '' : ' primary'}" id="vgAgora"${VG.varrendo ? ' disabled' : ''}>${VG.varrendo ? 'conferindo…' : 'Conferir agora'}</button>
      </div>
    </header>
    ${VG.msg ? `<p class="vgnota">${esc(VG.msg)}</p>` : ''}
    ${(VG.erros || []).map(e => `<p class="vgnota bad">${esc(e)}</p>`).join('')}
    <div class="vgcols">
    <aside class="vgside" aria-label="projetos e pull requests">
      <section class="vgsec vgprojs"><h2>Projetos <small>${R.length ? R.length + ' na lista' : ''}</small></h2>
      ${R.length > 1 ? (() => { const n = vgProjNumeros(VG.prs, ''); return `<div class="vgrepo vgrepo-todos${VG.proj ? '' : ' on'}"><button type="button" class="vgrepo-n" data-vgproj="" aria-pressed="${!VG.proj}"><span class="vgrepo-t"><b>Todos os projetos</b></span>${n.alertas ? `<span class="sbcnt vgrepo-a">${n.alertas}</span>` : ''}<span class="vgrepo-c">${n.abertos ? nPl(n.abertos, 'PR aberto', 'PRs abertos') : 'nenhum PR aberto'}</span></button></div>`; })() : ''}
      ${R.length ? R.map(vgRepoHtml).join('') : '<p class="cmdhint">Nenhum repositório ainda. Adicione o primeiro abaixo.</p>'}
      <details class="vgmais"${R.length ? '' : ' open'}><summary>+ adicionar projeto</summary>
        <form class="vgadd" id="vgAdd"><input class="in" id="vgNovo" placeholder="dono/repositório ou o endereço do GitHub" autocomplete="off" spellcheck="false" aria-label="repositório pra vigiar"><button class="btn sm" type="submit">adicionar</button></form>
        ${falta.length ? `<div class="vgsug"><span class="cmdhint">Dos seus projetos:</span>${falta.map(s => `<button type="button" class="cmdchip" data-vgsug="${escA(s)}">+ ${esc(s)}</button>`).join('')}</div>` : ''}
        <p class="cmdhint">"Rodar provas" deixa o agente executar código do PR numa pasta isolada pra confirmar cada suspeita. Sem isso ele só lê, e tudo sai como suspeita.</p>
      </details></section>
      <section class="vgsec vglst"><h2 id="vgListaT">${VG.proj ? 'PRs de ' + esc(VG.proj.split('/').pop()) : 'Últimos PRs'} <small>${total ? total + (total === 1 ? ' aberto' : ' abertos') + (prs.length !== total ? ' · mostrando ' + prs.length : '') : ''}${nRod || nEsp ? ' · revisando ' + nRod + ' de ' + VG_VAGAS + (nEsp ? ', ' + nEsp + ' na espera' : '') : ''}</small></h2>
      ${total ? `<div class="vgbar">
        <input class="in vgbar-q" id="vgBusca" type="search" value="${escA(VG.busca)}" placeholder="pesquisar: número, título, autor, arquivo…" autocomplete="off" spellcheck="false" aria-label="pesquisar pull requests">
        <select class="in vgbar-f" id="vgFiltro" aria-label="mostrar">${[['todos', 'todos'], ['alertas', 'em alerta (não lidos)'], ['graves', 'com achado grave'], ['regras', 'com mudança de regra pra olhar'], ['auto', 'aprovados ou comentados pelo Vigia'], ['achados', 'com achados'], ['espera', 'esperando revisão']].map(o => `<option value="${o[0]}"${VG.filtro === o[0] ? ' selected' : ''}>${o[1]}</option>`).join('')}</select>
        <label class="vgtg vgbar-t" title="Marcar todos os PRs que estão aparecendo"><input type="checkbox" id="vgTodos"${todosVis ? ' checked' : ''}${prs.length ? '' : ' disabled'}> todos</label>
        <button type="button" class="btn sm${nSel ? ' primary' : ''}" id="vgRevMarc"${nSel ? '' : ' disabled'} title="Revisa os PRs marcados, até ${VG_VAGAS} ao mesmo tempo">Revisar marcados${nSel ? ' (' + nSel + ')' : ''}</button>
        <button type="button" class="btn sm" id="vgRelGera"${nSel || comRev ? '' : ' disabled'} title="Um documento com os problemas encontrados nos PRs marcados (ou em todos os já revisados, se nenhum estiver marcado)">Gerar relatório${nSel ? ' (' + nSel + ')' : ''}</button>
      </div>` : ''}
      ${L.alertas.length ? `<div class="vglg vgal" id="vgAlertas" aria-label="PRs com problema que você ainda não leu"><h3 class="vglg-h">Precisam do seu olhar <small>${L.alertas.length}</small>${L.alertas.length > 1 ? '<button type="button" class="btn sm quiet" id="vgLidoTodos">marcar como lidos</button>' : ''}</h3>${L.alertas.map(vgPrHtml).join('')}</div>` : ''}
      ${L.resto.length ? `<div class="vglg">${L.alertas.length ? '<h3 class="vglg-h">Os outros</h3>' : ''}${L.resto.map(vgPrHtml).join('')}</div>` : ''}
      ${prs.length ? '' : `<p class="cmdhint">${total ? 'Nenhum PR bate com a pesquisa. ' + (VG.busca ? 'Só aparecem os PRs ABERTOS dos repositórios da lista.' : '') : R.length ? (VG.quando ? 'Nenhum PR aberto nos repositórios da lista.' : 'Clique em "Conferir agora" pra buscar os PRs abertos.') : 'Os PRs aparecem aqui depois que você adicionar um repositório.'}</p>`}
      ${VG.quando ? `<p class="cmdhint">Última conferência ${typeof cmdHa === 'function' ? cmdHa(VG.quando) : ''}.</p>` : ''}
      </section>
    </aside>
    <div class="vgmain">${vgDocHtml(escolhido)}</div>
    </div>
  </div>`;
}
function vgPaint() {
  vgSelinho(); /* o contador do menu vale com a aba fechada também */
  const pg = $id('vigiaPage'); if (!pg || !vgAtiva()) return;
  const h = vgHtml(); if (VG.html === h) return;
  const foco = document.activeElement, fid = foco && foco.id, fk = foco && foco.dataset && foco.dataset.vgtexto, val = foco && foco.value, pos = foco && foco.selectionStart, sc = pg.scrollTop, ld = pg.querySelector('.vgside'), sl = ld ? ld.scrollTop : 0;
  VG.html = h; pg.innerHTML = h; pg.scrollTop = sc; { const l2 = pg.querySelector('.vgside'); if (l2) l2.scrollTop = sl; }
  const volta = fk ? pg.querySelector('[data-vgtexto="' + CSS.escape(fk) + '"]') : (fid ? $id(fid) : null);
  if (volta && (fid === 'vgNovo' || fid === 'vgBusca' || fid === 'vgFeitosQ' || fk)) { if (val !== undefined && fid === 'vgNovo') volta.value = val; try { volta.focus({ preventScroll: true }); if (pos != null) volta.setSelectionRange(pos, pos); } catch (_) { } }
}
function vgEscolhidos(k) { const p = VG.prs.find(x => vgChave(x) === k), m = VG.marcados[k]; return m || (p ? (p.achados || []).map((_, i) => i) : []); }

async function vgClick(e) {
  const b = e.target.closest('[data-vgabre],[data-vgachtodos],[data-vgpublica],[data-vgrevisa],[data-vgpara1],[data-vgrel1],[data-vgcomenta],[data-vgenvia],[data-vgcancela],[data-vgtarefa],[data-vgcopia],[data-vglink],[data-vgtira],[data-vgsug],[data-vgproj],[data-vgver],[data-vglido],[data-vgnaolido],#vgLidoTodos,#vgFeitos,#vgFeitosVolta,#vgAgora,#vgPara,#vgRevMarc,#vgRelGera,#vgRelVolta,#vgRelCopia,#vgRelSalva,#vgRelPasta');
  if (!b) return;
  const d = b.dataset;
  if (d.vgproj !== undefined) { VG.proj = VG.proj === d.vgproj ? '' : d.vgproj; VG.ver = ''; return vgPaint(); }
  if (b.id === 'vgFeitos') return vgFeitosAbrir();
  if (b.id === 'vgFeitosVolta') { VG.feitos.aberto = false; return vgPaint(); }
  if (b.id === 'vgRevMarc') return vgRevisarMarcados();
  if (b.id === 'vgRelGera') return vgRelAbrir(null);
  if (b.id === 'vgRelVolta') { VG.rel = null; return vgPaint(); }
  if (b.id === 'vgRelCopia') { try { await navigator.clipboard.writeText(VG.rel.md); toast('relatório copiado', 'ok'); } catch (_) { toast('não consegui copiar', 'warn'); } return; }
  if (b.id === 'vgRelSalva') return vgRelSalvar();
  if (b.id === 'vgRelPasta') { if (VG.rel && VG.rel.salvo) invoke('open_folder', { path: VG.rel.salvo.pasta }).catch(err => showErr(err, 'Não consegui abrir a pasta')); return; }
  if (d.vgpara1) { invoke('vigia_parar', { chave: d.vgpara1 }).catch(() => {}); return; }
  if (d.vgrel1) return vgRelAbrir([d.vgrel1]);
  if (b.id === 'vgAgora') return vgConferir(true);
  if (b.id === 'vgPara') return vgParar();
  if (d.vgabre) { VG.ver = d.vgabre; vgPaint(); const pg = $id('vigiaPage'); if (pg) pg.scrollTop = 0; return; }
  if (d.vgpublica) return vgPublicar(d.vgpublica);
  if (d.vgachtodos) { const q = vgPr(d.vgachtodos), L = (q && q.achados) || [], abre = !L.every((_, i) => VG.achAberto[d.vgachtodos + ':' + i]); L.forEach((_, i) => { if (abre) VG.achAberto[d.vgachtodos + ':' + i] = true; else delete VG.achAberto[d.vgachtodos + ':' + i]; }); return vgPaint(); }
  if (d.vgsug) return vgAdicionar(d.vgsug);
  if (d.vglink !== undefined) { if (d.vglink && typeof openExternal === 'function') openExternal(d.vglink); else if (d.vglink) invoke('open_url', { url: d.vglink }).catch(() => {}); return; }
  if (d.vgtira !== undefined) {
    const r = VG.cfg.repos[+d.vgtira]; if (!r) return;
    if (!(await askYes('Tirar ' + r.slug + ' do Vigia? Os achados guardados deixam de aparecer.'))) return;
    VG.cfg.repos.splice(+d.vgtira, 1); VG.espera = VG.espera.filter(x => !x.k.startsWith(r.slug + '#')); Object.keys(VG.sel).forEach(k => { if (k.startsWith(r.slug + '#')) delete VG.sel[k]; }); VG.prs = VG.prs.filter(p => p.slug !== r.slug); return vgSalva();
  }
  if (d.vgrevisa) return vgRevisarAgora(d.vgrevisa);
  if (d.vgver) { VG.ver = d.vgver; if (!vgVisiveis().some(x => vgChave(x) === d.vgver)) { VG.busca = ''; VG.filtro = 'todos'; } vgPaint(); const pg = $id('vigiaPage'); if (pg) pg.scrollTop = 0; return; }
  if (d.vglido || d.vgnaolido) return vgLido([d.vglido || d.vgnaolido], !!d.vglido);
  if (b.id === 'vgLidoTodos') { const A = vgAlertas(VG.prs); if (!(await askYes('Marcar os ' + A.length + ' PRs em alerta como lidos? Eles saem desta área; os achados continuam em cada PR.'))) return; return vgLido(A.map(vgChave), true); }
  const k = d.vgcomenta || d.vgenvia || d.vgcancela || d.vgtarefa || d.vgcopia, p = VG.prs.find(x => vgChave(x) === k); if (!p) return;
  const esc2 = vgEscolhidos(k);
  if (d.vgcancela) { delete VG.rascunho[k]; return vgPaint(); }
  if ((d.vgcomenta || d.vgtarefa || d.vgcopia) && !esc2.length) return toast('Marque pelo menos um achado.', 'info');
  if (d.vgcomenta) { VG.rascunho[k] = vgComentario(p, esc2); return vgPaint(); }
  if (d.vgcopia) { try { await navigator.clipboard.writeText(vgComentario(p, esc2)); toast('achados copiados', 'ok'); } catch (_) { toast('não consegui copiar', 'warn'); } return; }
  if (d.vgtarefa) {
    const tx = vgPedidoTarefa(p, esc2);
    if (typeof openComando === 'function') openComando(); else openTab('comando');
    setTimeout(() => { const q = $id('cmdQ'); if (q) { q.value = tx; if (typeof cmdGrow === 'function') cmdGrow(); q.focus(); } }, 250);
    return;
  }
  if (d.vgenvia) {
    const ta = document.querySelector('[data-vgtexto="' + CSS.escape(k) + '"]'), corpo = ta ? ta.value.trim() : '';
    if (corpo.length < 10) return toast('O comentário está vazio.', 'warn');
    if (!(await askYes('Comentar no PR #' + p.number + ' de ' + p.slug + ', em seu nome? Quem acompanha o PR é avisado pelo GitHub.'))) return;
    b.disabled = true;
    try {
      const url = await invoke('vigia_comentar', { slug: p.slug, number: p.number, corpo });
      delete VG.rascunho[k]; p.comentadoEm = Date.now(); toast('Comentado no PR #' + p.number, 'ok', url ? { label: 'ver', fn: () => invoke('open_url', { url }).catch(() => {}) } : undefined);
    } catch (err) { showErr(err, 'Não consegui comentar no PR'); }
    return vgPaint();
  }
}
/** "Li" / "devolver o alerta": grava no registro do PR (vale pro commit revisado) e atualiza a tela e o contador do menu. */
async function vgLido(chaves, lido) {
  for (const k of chaves) {
    const p = vgPr(k); if (!p) continue;
    try { const r = await invoke('vigia_lido', { slug: p.slug, number: p.number, lido }); const i = VG.prs.findIndex(x => vgChave(x) === k); if (i >= 0) VG.prs[i] = r; }
    catch (e) { showErr(e, 'Não consegui ' + (lido ? 'tirar' : 'devolver') + ' o alerta'); break; }
  }
  if (lido && chaves.length === 1) toast('Alerta tirado. Se o PR mudar e der problema de novo, ele volta.', 'ok', { label: 'desfazer', fn: () => vgLido(chaves, false) });
  vgPaint();
}
/** O contador de alertas no botão do Vigia no menu (visível de qualquer tela). */
function vgSelinho() {
  const c = $id('vigiaCnt'); if (!c) return;
  const n = vgAlertas(VG.prs).length;
  c.hidden = !n; c.textContent = n > 99 ? '99+' : String(n); c.title = n === 1 ? '1 PR com problema, ainda não lido' : n + ' PRs com problema, ainda não lidos';
}
function vgChange(e) {
  const t = e.target, d = t.dataset || {};
  if (t.id === 'vgLigado') { VG.cfg.ligado = t.checked; return vgSalva(); }
  if (t.id === 'vgFiltro') { VG.filtro = t.value; return vgPaint(); }
  if (t.id === 'vgFeitosF') { VG.feitosF = t.value; return vgPaint(); }
  if (t.id === 'vgTodos') { vgVisiveis().forEach(p => { if (t.checked) VG.sel[vgChave(p)] = true; else delete VG.sel[vgChave(p)]; }); return vgPaint(); }
  if (d.vgsel) { if (t.checked) VG.sel[d.vgsel] = true; else delete VG.sel[d.vgsel]; return vgPaint(); }
  if (t.id === 'vgCada') { VG.cfg.cadaMin = +t.value || 10; return vgSalva(); }
  if (d.vgativo !== undefined) { VG.cfg.repos[+d.vgativo].ativo = t.checked; return vgSalva(); }
  if (d.vgauto !== undefined) {
    const r = VG.cfg.repos[+d.vgauto], quer = t.value, antes = r.auto || '';
    if (!quer) { r.auto = ''; return vgSalva(); }
    t.value = antes;
    const aprova = quer === 'aprovar';
    askYes('Deixar o Vigia ' + (aprova ? 'COMENTAR e APROVAR' : 'COMENTAR') + ' sozinho os PRs de ' + r.slug + ', em seu nome?\n\n' +
      (aprova ? '• Sem achado (ou só achado baixo): ele APROVA o PR — e essa aprovação conta nas regras de merge do repositório.\n• Com achado crítico, alto ou médio: ele comenta os achados e NÃO aprova.\n' : '• Com achado: ele comenta os achados no PR. Sem achado, não escreve nada.\n') +
      '• Vale só pro commit que ele revisou, uma vez por commit. PR seu o GitHub não deixa aprovar.\n\nÉ uma IA: pode deixar passar um problema, e um PR mal-intencionado pode tentar enganá-la. Quem acompanha o PR é avisado pelo GitHub a cada comentário.').then(ok => { if (ok) { r.auto = quer; vgSalva(); } else vgPaint(); });
    return;
  }
  if (d.vgrodar !== undefined) {
    const r = VG.cfg.repos[+d.vgrodar];
    if (!t.checked) { r.rodar = false; return vgSalva(); }
    t.checked = false;
    askYes('Deixar o Vigia EXECUTAR código dos PRs de ' + r.slug + ' nesta máquina?\n\nEle roda numa pasta isolada, sem rede pelas ferramentas dele e sem os seus tokens do GitHub. Mesmo assim, é código de quem abriu o PR rodando no seu Mac — ligue só onde você confia em quem abre PR.').then(ok => { if (ok) { r.rodar = true; vgSalva(); } });
    return;
  }
  if (d.vgmarca) {
    const k = d.vgmarca, p = VG.prs.find(x => vgChave(x) === k); if (!p) return;
    const m = new Set(vgEscolhidos(k)); if (t.checked) m.add(+d.i); else m.delete(+d.i);
    VG.marcados[k] = [...m].sort((a, b) => a - b);
  }
}
function vgMount() {
  const pg = $id('vigiaPage'); if (!pg || VG.montado) return; VG.montado = true;
  pg.addEventListener('click', vgClick);
  pg.addEventListener('change', vgChange);
  /* "ajustes" de um projeto aberto à mão continua aberto quando a tela é redesenhada */
  pg.addEventListener('toggle', e => { const ac = e.target.dataset && e.target.dataset.vgach; if (ac) { if (e.target.open) VG.achAberto[ac] = true; else delete VG.achAberto[ac]; return; } const k = e.target.dataset && e.target.dataset.vgcfg; if (k === undefined) return; if (e.target.open) VG.cfgAberto = k; else if (VG.cfgAberto === k) VG.cfgAberto = ''; }, true);
  pg.addEventListener('input', e => { const k = e.target.dataset && e.target.dataset.vgtexto; if (k) VG.rascunho[k] = e.target.value; if (e.target.id === 'vgFeitosQ') { VG.feitosQ = e.target.value; vgPaint(); } if (e.target.id === 'vgBusca') { VG.busca = e.target.value; vgPaint(); } });
  pg.addEventListener('submit', e => { if (e.target.id === 'vgAdd') { e.preventDefault(); const i = $id('vgNovo'), v = i.value; i.value = ''; vgAdicionar(v); } });
}

// ---------------------------------------------------------------- aba, lateral e relógio
if (typeof VIEW_META !== 'undefined') { VIEW_META.vigia = { title: 'Vigia de PRs', icon: VG_IC }; VIEW_OVERLAY.vigia = 'vigiaOverlay'; }
if (typeof SEM_NAV !== 'undefined') SEM_NAV.vigia = 'vigiaBtn';
if (typeof viewOpen === 'function' && !viewOpen.__vigia) {
  const vo = viewOpen;
  viewOpen = function (kind) {
    if (kind === 'vigia') { vgMount(); VG.html = ''; if (typeof ovShow === 'function') ovShow('vigiaOverlay'); if (!VG.carregado) vgCarrega(); else { vgPaint(); if (VG.quando && Date.now() - VG.quando > 120000 && VG.cfg && VG.cfg.ligado !== false) vgConferir(false); } return; }
    return vo.apply(this, arguments);
  };
  viewOpen.__vigia = true;
}
function openVigia() { openTab('vigia'); }
bindClick('vigiaBtn', openVigia);
/* cada vaga manda o próprio andamento: a linha vai pro PR que está nela */
try { for (let v = 0; v < VG_VAGAS; v++) window.__TAURI__.event.listen('vigia-activity-' + v, ev => { const l = String((ev && ev.payload && ev.payload.line) || ''), x = Object.values(VG.rodando).find(r => r.vaga === v); if (l && l !== '__MCP_FALHOU__' && x) { x.agora = l.slice(0, 70); vgPaint(); } }); } catch (_) { }
// o relógio: confere sozinho no intervalo escolhido, mesmo com a aba fechada (o tickLoop nunca sobrepõe duas rodadas)
if (typeof tickLoop === 'function') tickLoop('vigiaTick', async () => { if (!VG.cfg) await vgCarrega(); if (VG.cfg && VG.cfg.ligado !== false) await vgConferir(false); }, () => Math.max(3, +((VG.cfg && VG.cfg.cadaMin) || 10)) * 60000, 45000, { local: true });
