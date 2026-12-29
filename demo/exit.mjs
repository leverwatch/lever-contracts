// Runs the exit's test on Stellar testnet, with accounts made for this run.
// usage: node exit.mjs [--save <file.json>]
import { readFileSync, writeFileSync } from "node:fs";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";
import { runExitTest } from "./exit-run.mjs";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const here = (path) => new URL(path, import.meta.url);
const { exit } = JSON.parse(readFileSync(here("../deployments/testnet-exit.json"), "utf8"));
const pool = readFileSync(here("../contracts/exit/fixtures/pool.wasm"));
const swapped = readFileSync(here("../contracts/exit/fixtures/pool-swapped.wasm"));

const xlm = (n) => `${Math.round(n * 100) / 100} XLM`;
const lines = {
  saved: () => "Two people save 1,000 XLM each in the same pool",
  signed: () => "One of them signs an exit order naming 3 watchers, with a tip of 0.5 XLM, and leaves it on chain",
  early: () => "A stranger tries to send it now: refused, NoAlarm",
  scheduled: (e) => `The pool's admin schedules new code. It can go live in ${e.wait} seconds (3 days on the pools this stands for)`,
  alarm: () => "Two watchers are silent. The third finds the code in the pool's storage and raises the alarm",
  out: (e) => `The stranger sends the order: its owner gets ${xlm(e.got)}, the stranger earns ${xlm(e.earned)} after the network fee`,
  live: () => "The wait is over and the new code goes live",
  late: (e) => `The other saver withdraws 1,000 XLM and gets ${xlm(Math.max(0, e.got))}. The admin gets ${xlm(e.taken)}`,
};
console.log(`Exit  ${exit}\nMaking test accounts and a pool, about a minute and a half in all...\n`);
const r = await runExitTest(S, { exit, pool, swapped }, (e) => {
  console.log(`- ${lines[e.step](e)}${e.hash ? `\n  https://stellar.expert/explorer/testnet/tx/${e.hash}` : ""}`);
});

const save = process.argv.indexOf("--save");
if (save > 0) {
  const record = {
    network: "testnet", exit, pool: r.pool, order_id: r.order_id,
    order_left_tx: r.left, code_scheduled_tx: r.scheduled, alarm_tx: r.alarm,
    exit_tx: r.out.hash, owner_received_xlm: r.out.got, sender_earned_xlm: r.out.earned,
    code_live_tx: r.live, late_withdrawal_tx: r.late.hash, admin_took_xlm: r.late.taken,
    run_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
  };
  writeFileSync(process.argv[save + 1], JSON.stringify(record, null, 2) + "\n");
}
