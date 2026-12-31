// The one run Lever made on Stellar mainnet, with a few dollars of our own, on an Aquarius pool
// that had new code scheduled by Aquarius. The contracts have had no outside audit.
// Each step is done once and written to the record, so a run that stops can be started again.
// usage: OWNER_KEY=.. WATCHER_KEY=.. SENDER_KEY=.. node mainnet-run.mjs <record.json> <approval file> <step>...
// steps, in order: ready accounts guard swap deposit exit order early alarm send approve, and refuse once the new code is live
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";
import { exitTools, hex, unhex } from "./exit-run.mjs";
import { watchOnce } from "./exit-watch.mjs";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const [file, approvalFile, ...steps] = process.argv.slice(2);
const testnet = process.env.NETWORK === "testnet"; // to try the script itself
const network = testnet
  ? { net: S.Networks.TESTNET, rpc: "https://soroban-testnet.stellar.org", fee: "10000" }
  : { net: S.Networks.PUBLIC, rpc: "https://mainnet.sorobanrpc.com", fee: "10000" };
// if an answer is lost, this says what to look for before anything is tried again
network.sending = (hash) => appendFileSync(`${approvalFile}.sent`, `${new Date().toISOString()} ${hash}\n`);
const [owner, watcher, sender] = ["OWNER_KEY", "WATCHER_KEY", "SENDER_KEY"].map((k) => S.Keypair.fromSecret(process.env[k].trim()));
const XLM = 10_000_000n;
const native = S.Asset.native().contractId(network.net);
const USDC = new S.Asset(process.env.ASSET || "USDC", process.env.ISSUER || "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN");
const usdc = USDC.contractId(network.net);
const POOL = process.env.POOL || "CA6PUJLBYKZKUEKLZJMKBZLEKP2OTHANDEOWSFF44FTSYLKQPIICCJBE";
const SWAP = 20n * XLM;
const TIP = XLM / 2n;

const r = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : { network: testnet ? "testnet" : "mainnet", pool: POOL };
const keep = (more) => {
  Object.assign(r, more);
  writeFileSync(file, JSON.stringify(r, null, 2) + "\n");
  console.log(more);
};
const now = () => new Date().toISOString().replace(/\.\d+Z$/, "Z");
let t = exitTools(S, r.exit || native, network);
const { address, symbol, i128, u32, bytes, invoke, run, read, prepare } = t;
const { scvVec, scvMap } = S.xdr.ScVal;
const u128 = (n) => S.nativeToScVal(n, { type: "u128" });
const struct = (fields) => scvMap(Object.keys(fields).sort().map((key) => new S.xdr.ScMapEntry({ key: symbol(key), val: fields[key] })));
const value = async (contract, fn, args = []) => S.scValToNative(await read(owner, contract, fn, args));
const holds = (token, who) => value(token, "balance", [address(who)]);
const both = async (who) => Promise.all([holds(native, who), holds(usdc, who)]);
const decimal = (n) => `${n < 0n ? "-" : ""}${(n < 0n ? -n : n) / XLM}.${String((n < 0n ? -n : n) % XLM).padStart(7, "0")}`;
const less = (n, percent) => (n * BigInt(100 - percent)) / 100n;

function tested(name) {
  const wasm = readFileSync(new URL(`${process.env.WASM_DIR}/${name}.wasm`, "file:///"));
  const code = createHash("sha256").update(wasm).digest("hex");
  const { wasm_sha256 } = JSON.parse(readFileSync(new URL(`../deployments/testnet-${name}.json`, import.meta.url), "utf8"));
  if (code !== wasm_sha256) throw new Error(`${name}: not the code that runs on testnet`);
  return { wasm, code };
}

async function deploy(name) {
  const { wasm, code } = tested(name);
  if (!r[`${name}_upload_tx`]) keep({ [`${name}_upload_tx`]: (await run(owner, S.Operation.uploadContractWasm({ wasm }))).hash });
  const made = await run(owner, S.Operation.createCustomContract({ address: new S.Address(owner.publicKey()), wasmHash: unhex(code) }));
  keep({ [name]: String(S.scValToNative(made.value)), [`${name}_wasm_sha256`]: code, [`${name}_deploy_tx`]: made.hash });
}

/** A swap of XLM for USDC through the guard, held to the pool's code and fee of this moment. */
async function guardedSwap(amount, slack) {
  const [{ running }, fee, quote] = await Promise.all([
    t.waitingCode(POOL), read(owner, POOL, "get_fee_fraction"), value(POOL, "estimate_swap", [u32(0), u32(1), u128(amount)]),
  ]);
  const setting = struct({ read: symbol("get_fee_fraction"), args: scvVec([]), value: scvVec([fee]) });
  const pin = struct({ contract: address(POOL), code: bytes(unhex(running)), settings: scvVec([setting]) });
  const swap = [address(owner), u32(0), u32(1), u128(amount), u128(less(quote, slack))];
  return { running, args: [address(owner), scvVec([pin]), address(POOL), symbol("swap"), scvVec(swap)] };
}

const does = {
  /** Everything the run depends on, asked before any money is spent. */
  async ready() {
    const { waiting, ready } = await t.waitingCode(POOL);
    const flags = await Promise.all(["get_emergency_mode", "get_is_killed_swap", "get_is_killed_deposit"].map((f) => value(POOL, f)));
    const [tokens, xlm] = await Promise.all([value(POOL, "get_tokens"), holds(native, owner)]);
    const spend = Number(process.env.NEEDS || 85);
    const used = await Promise.all([watcher, sender].map((k) => t.server.getAccount(k.publicKey()).then(() => true, () => false)));
    const checks = {
      "the code to upload is the code on testnet": Boolean(tested("exit") && tested("guard")),
      "new code is waiting, with more than 2 hours left": Boolean(waiting) && ready - Date.now() / 1000 > 7200,
      "the pool is open for swaps and deposits": flags.every((f) => f === false),
      "the pool trades XLM for USDC, in that order": tokens.join() === [native, usdc].join(),
      [`the wallet holds at least ${spend} XLM`]: Number(xlm) / 1e7 >= spend,
      "three different wallets, two of them new": new Set([owner, watcher, sender].map((k) => k.publicKey())).size === 3 && !used.includes(true),
      "nothing has been done yet": !r.accounts_tx,
    };
    console.log(checks);
    if (Object.values(checks).includes(false)) throw new Error("not ready");
  },
  async accounts() {
    const account = await t.server.getAccount(owner.publicKey());
    const tx = new S.TransactionBuilder(account, { fee: "1000", networkPassphrase: network.net })
      .addOperation(S.Operation.changeTrust({ asset: USDC }))
      .addOperation(S.Operation.createAccount({ destination: watcher.publicKey(), startingBalance: "3" }))
      .addOperation(S.Operation.createAccount({ destination: sender.publicKey(), startingBalance: "3" }))
      .setTimeout(180)
      .build();
    tx.sign(owner);
    const { hash } = await t.server.sendTransaction(tx);
    const done = await t.server.pollTransaction(hash, { attempts: 60 });
    if (done.status !== "SUCCESS") throw new Error(`transaction ${hash}: ${done.status}`);
    keep({ owner: owner.publicKey(), watcher: watcher.publicKey(), sender: sender.publicKey(), accounts_tx: hash });
  },
  exit: () => deploy("exit"),
  guard: () => deploy("guard"),
  async swap() {
    const { args } = await guardedSwap(SWAP, 1);
    const before = await holds(usdc, owner);
    const { hash } = await run(owner, invoke(r.guard, "call", args));
    keep({ guarded_swap_tx: hash, swapped_xlm: decimal(SWAP), got_usdc: decimal((await holds(usdc, owner)) - before) });
  },
  async deposit() {
    const share = await value(POOL, "share_id");
    const [reserves, had] = await Promise.all([value(POOL, "get_reserves"), both(owner)]);
    const dollars = less(had[1], 1);
    const lumens = (dollars * reserves[0]) / reserves[1];
    const shares = await holds(share, owner);
    const { hash } = await run(owner, invoke(POOL, "deposit", [address(owner), scvVec([u128(lumens), u128(dollars)]), u128(1n)]));
    const [mine, left] = await Promise.all([holds(share, owner), both(owner)]);
    // the network fee is in the XLM difference, so the amount comes from what the pool was asked for
    keep({ deposit_tx: hash, deposited_xlm: decimal(lumens), deposited_usdc: decimal(had[1] - left[1]), shares: String(mine - shares) });
  },
  async order() {
    const shares = BigInt(r.shares);
    const quote = S.scValToNative((await prepare(owner, invoke(POOL, "withdraw", [address(owner), u128(shares), scvVec([u128(1n), u128(1n)])]))).sim.result.retval);
    const least = quote.map((q) => less(q, 2));
    const { order, approval, until } = await t.signOrder(owner, sender, {
      pool: POOL,
      fn: "withdraw",
      args: [address(owner), u128(shares), scvVec(least.map(u128))],
      least: [{ token: native, amount: least[0] }, { token: usdc, amount: least[1] }],
      watchers: [watcher],
      settings: [{ read: "get_emergency_mode", value: await read(owner, POOL, "get_emergency_mode") }],
      tip: { token: native, amount: TIP },
      days: 2,
    });
    const { hash } = await run(owner, invoke(r.exit, "leave", [order, bytes(approval.toXDR())]));
    keep({ order_left_tx: hash, order_until_ledger: until, order_left_at: now() });
  },
  async early() {
    const [found] = await t.ordersFor(sender, POOL);
    const { refused } = await prepare(sender, t.sendOrder(found.order, found.approval, sender));
    if (!refused?.includes("Error(Contract, #2)")) throw new Error(`expected NoAlarm, got ${refused}`);
    keep({ before_alarm: "refused, NoAlarm (asked, not sent)" });
  },
  async alarm() {
    const { running, waiting, ready } = await t.waitingCode(POOL);
    if (!waiting) throw new Error("no code is waiting");
    const { hash } = await run(watcher, invoke(r.exit, "raise", [address(watcher), address(POOL), bytes(unhex(waiting))]));
    keep({ alarm_tx: hash, code_running: running, code_waiting: waiting, code_ready_at: new Date(ready * 1000).toISOString() });
  },
  async send() {
    const [before, tipped] = await Promise.all([both(owner), holds(native, sender)]);
    const said = [];
    // the program anyone can run for the tips: it knows only the pool, and finds the order on chain
    const done = await watchOnce(S, { exit: r.exit, pools: [POOL], key: sender, alarms: false, network }, (line) => (said.push(line), console.log(line)));
    if (done.sent !== 1) throw new Error("the order was not sent");
    const hash = said.join().match(/sent in ([0-9a-f]{64})/)[1];
    const [after, tip] = await Promise.all([both(owner), holds(native, sender)]);
    keep({
      exit_tx: hash, exit_at: now(), owner_got_xlm: decimal(after[0] - before[0]), owner_got_usdc: decimal(after[1] - before[1]),
      tip_xlm: decimal(TIP), sender_earned_xlm_after_fee: decimal(tip - tipped),
    });
  },
  /** Signed while the old code runs, and kept to be sent after the new code is live. */
  async approve() {
    const { running, args } = await guardedSwap(XLM, 50);
    const op = invoke(r.guard, "call", args);
    const { sim, refused } = await prepare(sender, op);
    if (refused) throw new Error(refused);
    const until = sim.latestLedger + 3 * 17_280;
    const auth = await Promise.all(sim.result.auth.map((e) => S.authorizeEntry(e, owner, until, network.net)));
    // asked again with the signature, so what is kept is known to work today
    const signed = await prepare(sender, invoke(r.guard, "call", args, auth));
    if (signed.refused) throw new Error(signed.refused);
    const approval = { args: args.map((a) => a.toXDR("base64")), auth: auth.map((a) => a.toXDR("base64")), data: signed.sim.transactionData.build().toXDR("base64"), fee: signed.sim.minResourceFee };
    const text = JSON.stringify(approval);
    writeFileSync(approvalFile, text, { mode: 0o600 });
    keep({ approval_sha256: createHash("sha256").update(text).digest("hex"), approval_for_code: running, approval_signed_at: now(), approval_until_ledger: until });
  },
  async refuse() {
    const { running } = await t.waitingCode(POOL);
    if (running === r.approval_for_code) throw new Error("the pool still runs the old code");
    const a = JSON.parse(readFileSync(approvalFile, "utf8"));
    const op = invoke(r.guard, "call", a.args.map((x) => S.xdr.ScVal.fromXDR(x, "base64")), a.auth.map((x) => S.xdr.SorobanAuthorizationEntry.fromXDR(x, "base64")));
    const { refused } = await prepare(sender, op);
    if (!refused?.includes("Error(Contract, #1)")) throw new Error(`expected CodeChanged, got ${refused}`);
    // A wallet would stop here. It is sent to leave a record, with the new code among the entries it
    // may load, so only the guard can be what stops it.
    const data = new S.SorobanDataBuilder(a.data);
    data.setReadOnly([...data.getReadOnly(), S.xdr.LedgerKey.contractCode(new S.xdr.LedgerKeyContractCode({ hash: unhex(running) }))]);
    const before = await both(owner);
    const account = await t.server.getAccount(sender.publicKey());
    const tx = new S.TransactionBuilder(account, { fee: String(BigInt(a.fee) * 2n + 10_000n), networkPassphrase: network.net })
      .addOperation(op).setSorobanData(data.build()).setTimeout(180).build();
    tx.sign(sender);
    const { hash } = await t.server.sendTransaction(tx);
    const done = await t.server.pollTransaction(hash, { attempts: 60 });
    // a transaction can fail for other reasons, such as its fee: the network must name the guard's own error
    const [result, events] = [done.resultXdr, done.diagnosticEventsXdr].map((x) => JSON.stringify(x) || "");
    // not every server keeps the events; without them, the simulation above has already named the error
    if (done.status !== "FAILED" || !result.includes('"trapped"') || (events.length > 2 && !events.includes('{"contract":1}'))) throw new Error(`${hash}: ${done.status}, not refused by the guard`);
    const after = await both(owner);
    keep({ code_after: running, refused_swap_tx: hash, refused_at: now(), owner_lost: String(before[0] - after[0] + before[1] - after[1]) });
  },
};
const leaves = {
  accounts: "accounts_tx", exit: "exit", guard: "guard", swap: "guarded_swap_tx", deposit: "deposit_tx", order: "order_left_tx",
  alarm: "alarm_tx", send: "exit_tx", approve: "approval_sha256", refuse: "refused_swap_tx",
};
for (const step of steps) {
  if (!does[step]) throw new Error(`no step ${step}`);
  if (r[leaves[step]]) throw new Error(`${step} was done already`);
  console.log(`== ${step}`);
  t = exitTools(S, r.exit || native, network); // an earlier step may have made the exit
  await does[step]();
}
