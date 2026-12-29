// Runs an exit watcher. Its key comes from WATCHER_KEY; without one it makes a test account and
// only sends orders, for their tips.
// usage: node watch.mjs [--every <minutes>] [pool ...]
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";
import { watchOnce } from "./exit-watch.mjs";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const saved = (name) => JSON.parse(readFileSync(new URL(`../deployments/${name}`, import.meta.url), "utf8"));
const args = process.argv.slice(2);
const at = args.indexOf("--every");
const every = at < 0 ? 0 : Number(args.splice(at, 2)[1]);
if (at >= 0 && !(every > 0)) throw new Error("--every needs a number of minutes");
const pools = args.length ? args : saved("testnet-exit-pools.json").pools;

const alarms = Boolean(process.env.WATCHER_KEY);
const key = alarms ? S.Keypair.fromSecret(process.env.WATCHER_KEY) : S.Keypair.random();
if (!alarms) await fetch(`https://friendbot.stellar.org?addr=${key.publicKey()}`);
console.log(`Watcher ${key.publicKey()}${alarms ? "" : " (a new test account: it sends orders and raises no alarm)"}`);

// a web host sets PORT and expects an answer there: the last round, and nothing secret
let last = { watcher: key.publicKey(), round: null };
if (process.env.PORT) {
  createServer((_, res) => res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(last))).listen(process.env.PORT);
}

for (;;) {
  const done = await watchOnce(S, { exit: saved("testnet-exit.json").exit, pools, key, alarms }, (line) => console.log(`- ${line}`));
  last = { ...last, round: { at: new Date().toISOString(), ...done } };
  console.log(`${new Date().toISOString()} ${done.raised} raised, ${done.cleared} taken back, ${done.sent} sent, ${done.failed} failed`);
  if (!every) {
    process.exitCode = done.failed ? 1 : 0;
    break;
  }
  await new Promise((next) => setTimeout(next, every * 60_000));
}
