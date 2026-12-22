#!/bin/bash
# e2e do MEU TRABALHO POR PROJETO + AGENTES AO VIVO no APP de verdade (build de TESTE isolada: identificador e HOME
# próprios, IA falsa, janela sem foco, fotografada SÓ ela). Três projetos fictícios, com tarefas em todos os estados,
# previsão salva, histórico de entregas e uma sessão de terminal que disparou cinco sub-agentes (três já terminaram).
#   scripts/e2e-app/painel/e2e-painel.sh        (E2E_DRIVER=<arquivo> troca o roteiro; E2E_DIR troca a pasta)
set -euo pipefail
W="$(cd "$(dirname "$0")/../../.." && pwd)"; H="$W/scripts/e2e-app"; HP="$H/painel"
E="${E2E_DIR:-/tmp/sfe2e-painel}"; NODE="$(command -v node)"
rm -rf "$E"; mkdir -p "$E/engine" "$E/shots" "$E/home/.constellation" "$E/home/.claude" "$E/home/.cardume"
( cd "$W" && npx -y esbuild src/cli.ts --bundle --platform=node --format=esm --outfile="$E/engine/cli.mjs" --log-level=error )
swiftc -O "$H/winid.swift" -o "$E/winid"
# o MESMO TAURI_CONFIG do e2e do Comando: trocar a string recompila o app inteiro
export TAURI_CONFIG='{"identifier":"dev.starfork.teste-comando","productName":"StarforkTeste","app":{"windows":[{"label":"main","title":"Starfork TESTE","width":1280,"height":820,"minWidth":920,"minHeight":600,"titleBarStyle":"Overlay","backgroundThrottling":"disabled","dragDropEnabled":false,"focus":false}]}}'
( cd "$W/app/src-tauri" && CARGO_TARGET_DIR="${E2E_TARGET:-$W/app/src-tauri/target-e2e}" cargo build --release --features e2e )
APP="${E2E_TARGET:-$W/app/src-tauri/target-e2e}/release/cardume-app"
printf '[user]\n\tname = Teste\n\temail = teste@example.invalid\n[commit]\n\tgpgsign = false\n[init]\n\tdefaultBranch = main\n' > "$E/home/.gitconfig"
echo '{"costCap":50}' > "$E/home/.constellation/settings.json"; echo '{}' > "$E/home/.claude.json"
cp "$H/comando/fake-claude.mjs" "$E/fake-claude.mjs"; chmod +x "$E/fake-claude.mjs"
export HOME="$E/home" CARDUME_CLAUDE="$E/fake-claude.mjs" CARDUME_NOTIFY=0 STUB_LOG="$E/stub.log" STARFORK_BOOT_SECS=5
unset CLAUDECODE CLAUDE_CODE_ENTRYPOINT ANTHROPIC_API_KEY
T=(--roles builder --agents Vega --engine claude --approve auto --no-tests --auto-pr no --no-start)
nova(){ "$NODE" --disable-warning=ExperimentalWarning "$E/engine/cli.mjs" new --id "$2" --title "$3" "${T[@]}" --repo "$E/$1" >/dev/null; }
for r in loja-api loja-web painel-admin; do git init -q "$E/$r"; ( cd "$E/$r" && echo "# $r" > README.md && git add -A && git commit -qm base ); done
nova loja-api frete "Frete grátis acima de R\$ 200"
nova loja-api csv "Exportar pedidos em CSV"
nova loja-api rastreio "Tela de rastreio da entrega"
nova loja-api cupom "Cupom de primeira compra"
nova loja-api boleto "Segunda via do boleto"
nova loja-api estoque "Baixa de estoque na confirmação"
nova loja-api webhook "Webhook da transportadora"
nova loja-api nota "Nota fiscal por e-mail"
nova loja-web carrinho "Carrinho lento com 30 itens"
nova loja-web login "Login social com Google"
nova loja-web busca "Busca com sugestão"
nova loja-web vitrine "Vitrine por categoria"
nova loja-web rodape "Rodapé novo"
nova painel-admin relatorio "Relatório mensal por região"
nova painel-admin permissoes "Revisão das permissões de acesso"
nova painel-admin grafico "Gráfico de vendas por dia"
# tarefa aberta precisa ter trabalho na branch: sem diferença pra main o app confere e marca como integrada sozinho
avanca(){ local wt; wt="$(git -C "$E/$1" worktree list --porcelain | sed -n "s/^worktree \\(.*\\/$2\\)\$/\\1/p" | head -1)"; [ -n "$wt" ] && ( cd "$wt" && mkdir -p src && echo "// $2" > "src/$2.ts" && git add src && git commit -qm "trabalho em $2" ) || true; }
avanca loja-api frete; avanca loja-api csv; avanca loja-api rastreio; avanca loja-web carrinho; avanca loja-web login; avanca painel-admin permissoes
printf '{"v":2,"pending":false,"items":[{"path":"%s","owner":null},{"path":"%s","owner":null},{"path":"%s","owner":null}]}' "$E/loja-api" "$E/loja-web" "$E/painel-admin" > "$E/home/.cardume/projects.json"
# um processo de verdade pra fazer o papel do terminal e do motor vivos (o painel confere se o pid existe)
sleep 900 & VIVO=$!
"$NODE" --disable-warning=ExperimentalWarning "$HP/semear.mjs" "$E" "$VIVO"
: > "$E/report.txt"; : > "$E/stub.log"
CARDUME_REPO="$E/loja-api" CARDUME_CLI="$E/engine/cli.mjs" CARDUME_NODE="$NODE" STARFORK_E2E_SCRIPT="${E2E_DRIVER:-$HP/driver.js}" STARFORK_E2E_REPORT="$E/report.txt" "$APP" > "$E/app.log" 2>&1 &
APID=$!; seen=0; t0=$(date +%s)
while :; do
  n=$(wc -l < "$E/report.txt")
  if [ "$n" -gt "$seen" ]; then
    sed -n "$((seen+1)),${n}p" "$E/report.txt" | while IFS= read -r l; do echo "$l"; case "$l" in
      "SHOT "*) w=$("$E/winid" $APID); [ -n "$w" ] && screencapture -x -o -l "$w" "$E/shots/${l#SHOT }.png";;
      "TERMINA "*) "$NODE" --disable-warning=ExperimentalWarning "$HP/semear.mjs" "$E" "$VIVO" termina "${l#TERMINA }";;
    esac; done
    seen=$n
  fi
  grep -q '^FIM' "$E/report.txt" && break
  [ $(( $(date +%s) - t0 )) -gt "${E2E_MAX:-600}" ] && { echo "TEMPO ESGOTADO"; break; }
  kill -0 $APID 2>/dev/null || { echo "APP SAIU"; break; }
  sleep 0.5
done
kill $APID 2>/dev/null; sleep 2; kill -9 $APID 2>/dev/null || true; kill $VIVO 2>/dev/null || true
pkill -f "$E/engine/cli.mjs" 2>/dev/null || true
echo "prints em $E/shots · relatório em $E/report.txt"
grep -q '^FALHA\|^ERRO' "$E/report.txt" && exit 1; grep -q '^FIM' "$E/report.txt"
