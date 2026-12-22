// ARTEFATO PADRÃO DA TAREFA (21/12, pedido do dono): toda tarefa termina com um resumo de como foi feita e que
// problema resolve — fora os artefatos pedidos no caminho. Fica em .cardume/artifacts/ (aparece na etapa
// "Artefatos" da tarefa) e, quando o agente tem como publicar artefatos do Claude, vira também uma página lá,
// com o link na resposta final (o app acha o link e abre numa aba própria).
export const RESUMO_ARQUIVO = "como-foi-feito.md";
/** Linha que liga o arquivo à página publicada — a MESMA marca que o app procura (artefatos_claude.rs, MARCA_RESUMO). */
export const RESUMO_MARCA = "Artefato deste resumo";

/** Regra que entra no prompt de quem EXECUTA a tarefa (não do planejador nem de quem só revisa). */
export function resumoRule(role: string | undefined, kind: string | undefined): string {
  if (role === "planner" || kind === "review") return "";
  return (
    ` ARTEFATO PADRÃO (sempre, em toda tarefa): ao terminar, escreva/atualize ".cardume/artifacts/${RESUMO_ARQUIVO}" (crie a pasta se não existir), em Markdown, em linguagem simples, no máximo uma página, com estas seções nesta ordem:` +
    ` "## Que problema resolve" (o pedido, com as palavras de quem pediu), "## O que foi feito" (o resultado, sem jargão), "## Como foi feito" (as decisões e o porquê de cada uma), "## Onde mexeu" (os arquivos principais e o papel de cada um),` +
    ` "## Como ver funcionando" (passos ou comando, e o que foi de fato testado) e "## O que ficou de fora" (pendências e riscos; escreva "nada" se não houver). Só o que aconteceu de verdade — nada de inventar teste ou resultado.` +
    ` PUBLIQUE NO CLAUDE: se você tem a ferramenta de publicar artefatos do Claude (a tool "Artifact" do Claude Code, ou uma tool de publicar páginas em claude.ai/artifact), o resumo NÃO fica só no arquivo: monte uma página HTML com esse mesmo conteúdo (título = o nome da tarefa), publique como artefato PRIVADO e escreva na PRIMEIRA linha do ".cardume/artifacts/${RESUMO_ARQUIVO}" exatamente "${RESUMO_MARCA}: <link>" — é por essa linha que o app mostra a página na tarefa. Cole o link também na sua resposta final. Ao atualizar o resumo, republique a MESMA página (não crie outra). Se você não tem essa ferramenta, não procure outro jeito de publicar — o arquivo basta.` +
    ` Artefatos que a pessoa pedir no caminho são à parte: publique ou salve cada um e cole o link ou o nome do arquivo na resposta — entregável feito pra pessoa LER (relatório, respostas, comparação, plano) vai como página do Claude quando você tem a ferramenta, não só como .md.`
  );
}
