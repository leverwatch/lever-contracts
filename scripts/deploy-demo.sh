#!/usr/bin/env bash
# Deploys the demo protocol with LEVER_SOURCE's address as its admin and records it.
# usage: LEVER_SOURCE=<stellar identity name> scripts/deploy-demo.sh testnet
set -euo pipefail
network="${1:?network}"
[ "$network" = testnet ] || { echo "the demo protocol is for testnet only" >&2; exit 1; }
source="${LEVER_SOURCE:?set LEVER_SOURCE to a stellar CLI identity name}"
cfg=()
[ -n "${STELLAR_CONFIG_DIR:-}" ] && cfg=(--config-dir "$STELLAR_CONFIG_DIR")
stellar contract build --locked --quiet
wasm=target/wasm32v1-none/release/lever_demo_protocol.wasm
admin=$(stellar "${cfg[@]}" keys address "$source")
log=$(mktemp)
id=$(stellar "${cfg[@]}" contract deploy --wasm "$wasm" --source "$source" --network "$network" -- --admin "$admin" 2>"$log" | tail -1)
tx=$(grep -oE '/tx/[0-9a-f]{64}' "$log" | tail -1 | cut -c5-)
rm -f "$log"
[ -n "$id" ] || { echo "deploy failed" >&2; exit 1; }
cat > "deployments/$network-demo.json" <<JSON
{
  "network": "$network",
  "demo_protocol": "$id",
  "admin": "$admin",
  "wasm_sha256": "$(sha256sum "$wasm" | cut -c1-64)",
  "deploy_tx": "${tx:-unknown}",
  "deployed_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
cat "deployments/$network-demo.json"
