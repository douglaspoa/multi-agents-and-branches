# ✦ Starfork — App desktop (Tauri v2, Mac-first)

Shell desktop do Starfork. **Fase 1, milestone 1: visor ao vivo.** É o `cardume watch`
virando UI de verdade — lê o `state.sqlite` do repo (a fonte de verdade que o núcleo
escreve) e renderiza, na **pele Terminal**, a lista de agentes, a atividade ao vivo, o
detalhe da tarefa (reivindicações, diff, log) e o barramento de coordenação.

- **Tauri v2** → no macOS usa o **WKWebView do sistema** (mesmo motor do Safari), binário
  pequeno, feel nativo. Multiplataforma de graça quando quisermos ligar Windows/Linux.
- **Backend Rust** (`src-tauri/src/lib.rs` + um módulo por assunto em `src-tauri/src/`) lê o SQLite via `rusqlite` (read-only) e expõe
  os comandos `set_repo`, `snapshot_stamp`, `snapshot` (entre outros).
- **Frontend** (`src/index.html`) é 100% offline (sem Google Fonts), poll de `snapshot_stamp()`
  a cada 1s; `snapshot()` inteiro só quando o carimbo muda (ou a cada 3s).

## Pré-requisitos (uma vez)

```bash
# Rust (se ainda não tiver)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# deps de node do app (traz a CLI do Tauri)
cd app && npm install
```

## Rodar

Primeiro gere dados com o núcleo (noutra aba), depois abra o app apontando pro mesmo repo:

```bash
# 1) gera o state.sqlite com o demo (na pasta do núcleo)
npm run demo

# 2) abre o app já conectado ao repo do demo
cd app
CARDUME_REPO="$(cd ../.cardume-demo/repo && pwd)" npm run dev
```

Sem a env var, o app abre e você cola o caminho do repo no campo do topo e clica
**conectar**. Rode `cardume new ...` ou `cardume demo` e veja a UI atualizar sozinha.

## Estrutura

```
app/
  package.json              scripts tauri (dev/build)
  src/                      frontend — sem bundler; o Tauri embute a pasta inteira (frontendDist=../src)
    index.html              SÓ markup (sidebar, quadro, overlays/abas) + links de css/ e js/
    css/                    fatias em ORDEM (a cascata depende da ordem — não reordenar)
      10-base.css           variáveis, tipografia, botões, modal/overlay, bolhas de chat
      20-abas-e-telas.css   motor de abas + design system das telas novas (.appscreen, .as-*, .nd*)
      30-refino-macos.css   override de refinamento macOS (raios, sombras, .btn, .in)
      40-sidebar-quadro.css sidebar, Central de execuções (fluxo/kanban/filtros)
      50-workspace-planner.css  tela da tarefa (3 colunas), planner, PR, artefatos
      60-grafo-times-nova-demanda.css  grafo, espaço Times, formulário da Nova demanda
      70-orquestrador.css · 80-ajustes-cards.css · 81-chat.css · 82-issues.css  orquestrador, cards da Central, composer dos chats, painel de issues
      83-responsivo.css     (R7) regras gerais de redimensionamento: título com prioridade, selos (épico/protegido/branch) encolhem com …, nada mais largo que a coluna
      84-memoria.css        aba Memória do projeto (lista, nota, editor, grafo)
      85-mesa.css           aba Mesa de personas (lista, rodadas, votos)
      86-carregamento.css   skeleton, barra de 2px da aba, loader da marca, vazio e erro padronizados (06-carregamento.js)
      87-nova-demanda.css   Nova demanda numa tela só: estado vazio do planner e controles no composer (32-planner.js)
    js/                     scripts clássicos, escopo global compartilhado, carregados em ORDEM
      00-util.js            $id(), bindClick(), lsGet/lsSet, syncChromeH, pathBase/pathDir, osKind, toast (com ação) e o catálogo de erros pt-BR humanErr/showErr — helpers usados por todos
      06-carregamento.js    carregamento único: skeletonHtml/brandLoaderHtml/emptyHtml/errorHtml, tabBusy (barra da aba) e loadInto (pinta, depois busca) — css/86-carregamento.css
      09-remote-id.js       identidade do projeto na nuvem: repoRemoteIds (remote novo + forma antiga do alias de ssh), remoteInQ/remoteSame/remotePick (ler pelas duas, gravar na nova)
      10-core.js            invoke, ícones (IC.* — SVG; nada de emoji como ícone), refresh() do snapshot, notificações, evNorm (eventos antigos com emoji no prefixo → formato novo)
      11-ambiente-updater.js  preflight (node/git/claude/gh) e updater
      12-chat-prefs-daily.js  chat do projeto, preferências do projeto, daily/relatório
      13-skills-projetos.js   skills por projeto + hub de projetos
      14-nova-demanda-inicio.js  tela "Que tipo de demanda é essa?"
      15-config-abas-onboarding.js  configurações, motor de abas, onboarding, atalhos
      20-workspace-tarefa.js  tela da tarefa (arquivos · código · chat), revisão, página do PR
      21-pull-request.js      abrir/preparar PR (gh)
      22-quadro-fluxo.js      filtros e cards da Central de execuções, resumo da tarefa
      23-kanban-artefatos-editor.js  kanban, artefatos, provas por requisito, editor de código
      24-perguntas-agente.js  modal de resposta ao agente
      25-grafo.js             grafo git por trilhos
      26-sidebar-projetos.js  sidebar por projeto
      27-entregas.js          card de demanda (Execução/Concluídas), aba Entrega (provas, docs, lightbox), relatório da entrega/período
      28-medidor-plano.js     medidor do plano no menu lateral (Claude/Codex/DeepSeek), minimizável — comando plan_usage
      29-ia-picker.js         "Com qual IA?" — motor + modelo com ícones e recomendação
      30-sua-ia.js            painel "Sua IA": estado/config/teste/padrão de cada motor (1º acesso + Configurações)
      30-anexos.js            anexos importados (chips, bloco [ANEXOS], composer: anexar/colar/arrastar)
      31-nova-demanda-form.js formulário por etapas, política do repo, épico, spec com IA
      32-planner.js           "Montar conversando" (chat + TASK.yaml ao vivo)
      33-previsao.js          previsão de tempo/tokens antes de rodar (P/M/G + histórico do repo) e chip previsto × real
      33-switcher-projetos, 34-orquestrador (briefing → plano em grafo → tarefas por fase + coordenação por prova).js troca de projeto
      39-i18n-auth.js         textos da conta por idioma (T) + tradução única dos erros do Supabase Auth (authErrPt); testes em js/__tests__ (node --test)
      40-nuvem-conta.js       Supabase: sessão (sbAuth/sbRefresh/sbLogout), org, times
      40-conta-escopo.js      projetos e chaves da nuvem POR CONTA (troca de sessão, migração dos donos)
      41-assinatura-chaves.js Stripe + chaves de modelo da conta
      42-nuvem-sync-mobile.js cartões compartilhados, túnel, pontes do celular, APNs
      43-espaco-times.js      espaço Times (visão geral, quadro, PRs, pessoas)
      44-onboarding.js        entrada e assinatura: criar conta, entrar, código de e-mail, senha, planos, pagamento, pronto
      53-teto-protecao.js     teto de custo por tarefa (pausa + pergunta sintética em "aguardando você") e modo protegido (selo + Preferências do projeto); fmtCost/fmtCostRange ficam no 00-util
  src-tauri/
    Cargo.toml              deps: tauri, rusqlite (bundled), serde
    tauri.conf.json         janela, frontendDist=../src, withGlobalTauri
    capabilities/default.json
    icons/icon.png
    build.rs
    src/lib.rs              a casca: estado do app, chats de IA, terminal, prévia e o registro de TODOS os comandos
    src/ajustes.rs             as preferências guardadas em ~/.constellation/settings.json e a política do time.
    src/ambiente_ia.rs         o que está instalado nesta máquina (claude, codex, gh…), o teste de conexão e a statusline.
    src/anexos.rs              o que a pessoa anexa nos chats e nas tarefas: importar, descrever (tipo, texto, miniatura) e
    src/apns.rs                o push de verdade pro iPhone, com o app fechado.
    src/artefatos.rs           os documentos e as provas que o agente produz, e tudo o que a tela lê deles.
    src/atualizacao.rs         achar versão nova, baixar, conferir assinatura e trocar o app instalado.
    src/catalogo.rs            a configuração de agentes e fluxos: ler, salvar, reverter e restaurar.
    src/chat_projeto.rs        a IA que responde perguntas lendo o código do projeto (só leitura).
    src/comando.rs             o assistente pessoal do Starfork, lado Rust (extraído do lib.rs em 09/12: primeiro corte do 
    src/entrega.rs             salvar os entregáveis de uma tarefa numa pasta escolhida pela pessoa.
    src/higiene.rs             quanto cada tarefa ocupa em disco e a limpeza das pastas (.cardume, worktrees).
    src/projetos.rs            a lista de projetos do app (seletor multi-projeto): abrir, trocar, clonar, visão geral.
    src/pull_requests.rs       tudo o que o app faz com PR no GitHub via gh: abrir, ler estado, checagens, comentários, int
    src/repo_remoto.rs         de qual repositório do GitHub esta pasta é, e a identidade que disso sai.
    src/revisao_arquivos.rs    abrir, editar e salvar os arquivos que a tarefa mexeu; diff por arquivo.
    src/sistema.rs             apagar uma tarefa, o log da janela (web_log) e os atalhos pros Ajustes do macOS.
    src/skills.rs              a biblioteca de habilidades: listar, ligar e desligar, criar e importar.
    src/snapshot.rs            a fotografia do estado do projeto que a tela lê a cada atualização.
    src/tarefas.rs             criar, iniciar, responder, retrabalhar, reordenar e marcar o estado de uma tarefa.
    src/tracker.rs             a conexão genérica com o tracker do time (Jira, Linear, GitHub…) por conector declarativo.
    src/verificacao.rs         o portão de checagens do projeto (testes, lint, tipos, build) e a leitura do selo do motor.
    (cada módulo acima faz `use super::*` e o lib.rs faz `use modulo::*`: um item `pub(crate)` vale em todo o app;
     comando novo entra no módulo do assunto e no `generate_handler!` do lib.rs, pelo nome simples)
    src/main.rs
```

Regras do front: os arquivos de `js/` são scripts clássicos (não módulos) — `function`
e `let/const` de topo são globais compartilhados, e a ordem de carga importa: um
arquivo só pode EXECUTAR na carga (fora de função) o que já foi definido nos anteriores.
Helpers genéricos vão em `00-util.js`. Pra ver o app no browser sem compilar, veja o
shim do `__TAURI__` descrito na memória do projeto.

## O que já funciona / o que falta

**Funciona:** o app lê o mesmo `state.sqlite` do núcleo e mostra agentes, atividade ao
vivo, claims, diff, log e as colisões do barramento — atualizando em tempo real.

**Próximos passos:**
- **Grafo GitKraken de verdade** (parsear `git log --all` por lanes) — hoje o centro é um
  feed de atividade; o grafo com curvas por branch é o próximo item visual.
- **Ações** (criar tarefa, merge, pausar) chamando o núcleo como **sidecar Node** ou
  reimplementando no Rust.
- Trocar o poll por **push** (o Rust observa o arquivo e emite evento pro webview).
- **Empacotar** (`npm run build`) com ícones `.icns` completos e assinatura.
      35-ref-tarefa.js        "/" na descrição da Nova demanda/planner referencia tarefa JÁ FEITA (busca, projeto) → contexto + docs no spec
      36-comecar.js           "Começar sem portões": tela sem projeto = "O que você quer fazer?" → cria ~/Documents/Starfork/<nome> (git, sem GitHub) e abre o planner com o pedido enviado; apaga itens da sidebar sem projeto
      37-memoria.js           aba "Memória do projeto": cérebro de notas .md ligadas por [[links]] (lista/busca, nota com backlinks, editor, grafo, time⇄local, Obsidian) + sync com brain_notes; Rust em src-tauri/src/memoria.rs, motor em src/memory.ts; testes em app/tests/memoria.test.mjs
