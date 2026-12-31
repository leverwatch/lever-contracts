// Checks Lever's run on Stellar mainnet against the network. Reads only: no key, nothing sent.
// usage: node mainnet-check.mjs [record.json]
import { readFileSync } from "node:fs";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";
import { exitTools } from "./exit-run.mjs";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const r = JSON.parse(readFileSync(process.argv[2] || new URL("../deployments/mainnet.json", import.meta.url), "utf8"));
const main = r.network === "mainnet";
const HORIZON = main ? "https://horizon.stellar.org" : "https://horizon-testnet.stellar.org";
const t = exitTools(S, r.exit, main ? { net: S.Networks.PUBLIC, rpc: "https://mainnet.sorobanrpc.com" } : {});
let wrong = 0;
const say = (ok, what) => {
  wrong += ok ? 0 : 1;
  console.log(`${ok ? "ok   " : "WRONG"} ${what}`);
};
async function get(path) {
  for (let i = 1; ; i++) {
    try {
      const a = await fetch(HORIZON + path, { signal: AbortSignal.timeout(15_000) });
      if (a.ok || a.status === 404 || i === 5) return await a.json();
    } catch (e) {
      if (i === 5) throw e;
    }
    await new Promise((next) => setTimeout(next, 1000 * i));
  }
}

for (const name of ["exit", "guard"]) {
  const { running } = await t.waitingCode(r[name]);
  say(running === r[`${name}_wasm_sha256`], `${name} ${r[name]} runs ${running.slice(0, 8)}, the code tested on testnet`);
}
const steps = [
  ["guarded_swap_tx", "a real swap through the guard", "owner"],
  ["deposit_tx", "money put into the Aquarius pool", "owner"],
  ["order_left_tx", "the exit order left on chain", "owner"],
  ["alarm_tx", "the watcher's alarm about Aquarius's scheduled code", "watcher"],
  ["exit_tx", "the order sent by someone else, and the money back with its owner", "sender"],
  ["refused_swap_tx", "a swap approved before the upgrade, sent after it: refused by the guard", "sender"],
];
const at = {};
for (const [key, what, who] of steps) {
  if (!r[key]) continue;
  const tx = await get(`/transactions/${r[key]}`);
  at[key] = tx.created_at;
  say(tx.source_account === r[who] && tx.successful === (key !== "refused_swap_tx"), `${tx.created_at}  ${what}\n        ${HORIZON}/transactions/${r[key]}`);
}
say(at.order_left_tx < at.alarm_tx && at.alarm_tx < at.exit_tx, "order, alarm and exit came in that order");
if (r.code_ready_at) say(at.exit_tx < r.code_ready_at, `the exit was made before the new code could go live, ${r.code_ready_at}`);
const effects = (await get(`/transactions/${r.exit_tx}/effects?limit=50`))._embedded.records;
const got = (type) => effects.filter((e) => e.account === r.owner && e.type === "account_credited" && (type === "native" ? e.asset_type === type : e.asset_code === type)).reduce((n, e) => n + Number(e.amount), 0);
if (main) say(got("native") > 0 && got("USDC") > 0, `the owner was paid ${got("native").toFixed(7)} XLM and ${got("USDC").toFixed(7)} USDC, before the ${r.tip_xlm} XLM tip`);
console.log(wrong ? `\n${wrong} of these are not as recorded` : "\nPASS the record matches the network");
process.exitCode = wrong ? 1 : 0;
