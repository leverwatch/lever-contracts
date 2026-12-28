// Runs the guard's test on Stellar testnet, with accounts made for this run.
// usage: node guard.mjs [--save <file.json>]
import { readFileSync, writeFileSync } from "node:fs";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";
import { runGuardTest } from "./run.mjs";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const here = (path) => new URL(path, import.meta.url);
const deployed = JSON.parse(readFileSync(here("../deployments/testnet-guard.json"), "utf8"));
const { guard } = deployed;
const pay = readFileSync(here("../contracts/guard/fixtures/pay.wasm"));
const swapped = readFileSync(here("../contracts/guard/fixtures/pay-swapped.wasm"));

const link = (hash) => `https://stellar.expert/explorer/testnet/tx/${hash}`;
const xlm = (n) => `${Math.round(n * 100) / 100} XLM`;
const say = (title, what, hash) => console.log(`${title}\n   ${what ? `${what}   ` : ""}${link(hash)}\n`);

console.log("Making test accounts and two payment contracts, about a minute...\n");
const r = await runGuardTest(S, { guard, pay, swapped });
console.log(`Guard  ${guard}\n`);
say("1. Through the guard, nothing changed: goes through", `the shop gets ${xlm(r.fee.before.shop)} of 100, the fee is 1%`, r.fee.before.hash);
console.log("The user approves the same payment twice, plain and guarded. Before either is sent...\n");
say("2. The contract's admin raises the fee to 90%", "", r.fee.change.hash);
say("   The guarded approval: refused, SettingChanged", `the user loses ${xlm(r.fee.guarded.lost)}`, r.fee.guarded.hash);
say("   The plain approval: goes through", `the shop gets ${xlm(r.fee.plain.shop)}, the admin ${xlm(r.fee.plain.admin)}`, r.fee.plain.hash);
say("3. On a second contract, the admin replaces the code", "", r.replaced.change.hash);
say("   The guarded approval: refused, CodeChanged", `the user loses ${xlm(r.replaced.guarded.lost)}`, r.replaced.guarded.hash);
say("   The plain approval: goes through, with the new code", `the shop gets ${xlm(r.replaced.plain.shop)}, the admin ${xlm(r.replaced.plain.admin)}`, r.replaced.plain.hash);

const save = process.argv.indexOf("--save");
if (save > 0) {
  const hex = (b) => Buffer.from(b).toString("hex");
  const txs = (t) => ({
    payment_contract: t.contract,
    change_tx: t.change.hash,
    guarded_after_change_tx: t.guarded.hash,
    plain_after_change_tx: t.plain.hash,
  });
  const record = {
    network: "testnet",
    guard,
    code_before: hex(r.code),
    code_after: hex(r.newCode),
    guarded_before_change_tx: r.fee.before.hash,
    fee_raised: txs(r.fee),
    code_replaced: txs(r.replaced),
    run_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
  };
  writeFileSync(process.argv[save + 1], JSON.stringify(record, null, 2) + "\n");
}
