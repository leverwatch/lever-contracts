#!/usr/bin/env bash
# Declares a powers manifest for a contract on the registry, signed by LEVER_SOURCE.
# usage: LEVER_SOURCE=<identity> scripts/declare.sh <network> <contract-id> <manifest.json> <uri>
set -euo pipefail
network="$1"; contract="$2"; file="$3"; uri="$4"
source="${LEVER_SOURCE:?set LEVER_SOURCE to a stellar CLI identity name}"
cfg=()
[ -n "${STELLAR_CONFIG_DIR:-}" ] && cfg=(--config-dir "$STELLAR_CONFIG_DIR")
registry=$(python3 -I -c "import json,sys;print(json.load(open(sys.argv[1]))['registry'])" "deployments/$network.json")
hash=$(sha256sum "$file" | cut -c1-64)
signer=$(stellar "${cfg[@]}" keys address "$source")
log=$(mktemp)
stellar "${cfg[@]}" contract invoke --id "$registry" --source "$source" --network "$network" -- \
  declare_manifest --signer "$signer" --contract "$contract" --manifest_hash "$hash" --uri "$uri" 2>"$log" >/dev/null
tx=$(grep -oE '/tx/[0-9a-f]{64}' "$log" | tail -1 | cut -c5-)
rm -f "$log"
echo "$contract $signer $hash $tx"
