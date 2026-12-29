#!/usr/bin/env bash
# Builds and deploys the exit contract on testnet, then records it in deployments/testnet-exit.json.
# usage: LEVER_SOURCE=<stellar identity name> scripts/deploy-exit.sh testnet
set -euo pipefail
network="${1:?network}"
[ "$network" = testnet ] || { echo "the exit has not had an outside audit: testnet only" >&2; exit 1; }
source="${LEVER_SOURCE:?set LEVER_SOURCE to a stellar CLI identity name}"
cfg=()
[ -n "${STELLAR_CONFIG_DIR:-}" ] && cfg=(--config-dir "$STELLAR_CONFIG_DIR")
stellar contract build --locked --quiet
wasm="${CARGO_TARGET_DIR:-target}/wasm32v1-none/release/lever_exit.wasm"
log=$(mktemp)
id=$(stellar "${cfg[@]}" contract deploy --wasm "$wasm" --source "$source" --network "$network" 2>"$log" | tail -1)
tx=$(grep -oE '/tx/[0-9a-f]{64}' "$log" | tail -1 | cut -c5-)
[ -n "$id" ] || { cat "$log" >&2; echo "deploy failed" >&2; exit 1; }
rm -f "$log"
cat > "deployments/$network-exit.json" <<JSON
{
  "network": "$network",
  "exit": "$id",
  "wasm_sha256": "$(sha256sum "$wasm" | cut -c1-64)",
  "deploy_tx": "${tx:-unknown}",
  "deployed_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
cat "deployments/$network-exit.json"
