#!/usr/bin/env bash
# Builds and deploys the registry, then records where it lives in deployments/<network>.json.
# usage: LEVER_SOURCE=<stellar identity name> scripts/deploy.sh testnet
# The identity's secret stays in the Stellar CLI's config; this script only uses its name.
set -euo pipefail
network="${1:?network: testnet or mainnet}"
source="${LEVER_SOURCE:?set LEVER_SOURCE to a stellar CLI identity name}"
cfg=()
[ -n "${STELLAR_CONFIG_DIR:-}" ] && cfg=(--config-dir "$STELLAR_CONFIG_DIR")

stellar contract build --locked --quiet
wasm=target/wasm32v1-none/release/lever_registry.wasm
wasm_hash=$(sha256sum "$wasm" | cut -c1-64)
log=$(mktemp)
id=$(stellar "${cfg[@]}" contract deploy --wasm "$wasm" --source "$source" --network "$network" 2>"$log" | tail -1)
tx=$(grep -oE '/tx/[0-9a-f]{64}' "$log" | tail -1 | cut -c5-)
rm -f "$log"
[ -n "$id" ] || { echo "deploy failed" >&2; exit 1; }
cat > "deployments/$network.json" <<JSON
{
  "network": "$network",
  "registry": "$id",
  "wasm_sha256": "$wasm_hash",
  "deploy_tx": "${tx:-unknown}",
  "deployed_by": "$(stellar "${cfg[@]}" keys address "$source")",
  "deployed_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
cat "deployments/$network.json"
