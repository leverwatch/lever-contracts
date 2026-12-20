#!/usr/bin/env bash
# Publishes the SHA-256 of a Lever report through the registry.
# usage: LEVER_SOURCE=<identity> scripts/anchor.sh <network> <subject> <report.json> <data_ledger> <uri>
set -euo pipefail
network="$1"; subject="$2"; file="$3"; data_ledger="$4"; uri="$5"
source="${LEVER_SOURCE:?set LEVER_SOURCE to a stellar CLI identity name}"
cfg=()
[ -n "${STELLAR_CONFIG_DIR:-}" ] && cfg=(--config-dir "$STELLAR_CONFIG_DIR")
registry=$(python3 -I -c "import json,sys;print(json.load(open(sys.argv[1]))['registry'])" "deployments/$network.json")
hash=$(sha256sum "$file" | cut -c1-64)
publisher=$(stellar "${cfg[@]}" keys address "$source")
log=$(mktemp)
stellar "${cfg[@]}" contract invoke --id "$registry" --source "$source" --network "$network" -- \
  publish --publisher "$publisher" --subject "$subject" --data_ledger "$data_ledger" --report_hash "$hash" --uri "$uri" 2>"$log" >/dev/null
tx=$(grep -oE '/tx/[0-9a-f]{64}' "$log" | tail -1 | cut -c5-)
rm -f "$log"
echo "$subject $hash $tx"
