// The same signed payment, sent after the payment contract's code was replaced:
// once as it is, once through the guard. Testnet only, with accounts made for this run.
// usage: node guard.mjs [--save <file.json>]
import { readFileSync, writeFileSync } from "node:fs";
import { setDefaultAutoSelectFamilyAttemptTimeout } from "node:net";
import * as S from "@stellar/stellar-sdk";

setDefaultAutoSelectFamilyAttemptTimeout(5000);
const RPC = "https://soroban-testnet.stellar.org";
const HORIZON = "https://horizon-testnet.stellar.org";
const EXPLORER = "https://stellar.expert/explorer/testnet";
const net = S.Networks.TESTNET;
const server = new S.rpc.Server(RPC);
const here = (path) => new URL(path, import.meta.url);
const GUARD = JSON.parse(readFileSync(here("../deployments/testnet-guard.json"), "utf8")).guard;
const PAY = readFileSync(here("../contracts/guard/fixtures/pay.wasm"));
const SWAPPED = readFileSync(here("../contracts/guard/fixtures/pay-swapped.wasm"));
const XLM = S.Asset.native().contractId(net);
const AMOUNT = 100n * 10_000_000n;

const address = (a) => new S.Address(a.publicKey?.() ?? a).toScVal();
const symbol = (s) => S.nativeToScVal(s, { type: "symbol" });
const invoke = (contract, fn, args, auth = []) =>
  S.Operation.invokeContractFunction({ contract, function: fn, args, auth });

async function fund(key) {
  for (let i = 0; i < 5; i++) {
    const r = await fetch(`https://friendbot.stellar.org?addr=${key.publicKey()}`).catch(() => null);
    if (r?.ok) return;
    await new Promise((done) => setTimeout(done, 2000));
  }
  throw new Error("friendbot did not fund a test account, try again in a minute");
}

async function balance(key) {
  const account = await (await fetch(`${HORIZON}/accounts/${key.publicKey()}`)).json();
  return Number(account.balances.find((b) => b.asset_type === "native").balance);
}

async function prepare(source, op) {
  const account = await server.getAccount(source.publicKey());
  const tx = new S.TransactionBuilder(account, { fee: "1000000", networkPassphrase: net })
    .addOperation(op)
    .setTimeout(180)
    .build();
  const sim = await server.simulateTransaction(tx);
  return { tx, sim, refused: S.rpc.Api.isSimulationError(sim) ? sim.error : null };
}

async function send(source, tx) {
  tx.sign(source);
  const sent = await server.sendTransaction(tx);
  if (sent.status === "ERROR") throw new Error(`the network did not accept ${sent.hash}`);
  const result = await server.pollTransaction(sent.hash, { attempts: 60 });
  return { hash: sent.hash, ok: result.status === "SUCCESS", value: result.returnValue };
}

async function run(source, op) {
  const { tx, sim, refused } = await prepare(source, op);
  if (refused) throw new Error(refused);
  const done = await send(source, S.rpc.assembleTransaction(tx, sim).build());
  if (!done.ok) throw new Error(`failed: ${EXPLORER}/tx/${done.hash}`);
  return done;
}

const upload = async (source, wasm) =>
  Buffer.from(S.scValToNative((await run(source, S.Operation.uploadContractWasm({ wasm }))).value));

/** The user signs the call alone, not a transaction. Whoever holds the approval can submit it. */
async function approve(user, relayer, contract, fn, args) {
  const { sim, refused } = await prepare(relayer, invoke(contract, fn, args));
  if (refused) throw new Error(refused);
  const until = sim.latestLedger + 200;
  const auth = await Promise.all(sim.result.auth.map((e) => S.authorizeEntry(e, user, until, net)));
  return invoke(contract, fn, args, auth);
}

const say = (...lines) => console.log(lines.join("\n") + "\n");
const xlm = (n) => `${Math.round(n * 100) / 100} XLM`;

say("Making five test accounts and a payment contract...");
const [setup, admin, user, shop, relayer] = Array.from({ length: 5 }, () => S.Keypair.random());
await Promise.all([setup, admin, user, shop, relayer].map(fund));
const [code, swapped] = [await upload(setup, PAY), await upload(setup, SWAPPED)];
const deployed = await run(
  admin,
  S.Operation.createCustomContract({
    address: new S.Address(admin.publicKey()),
    wasmHash: code,
    constructorArgs: [address(admin)],
  }),
);
const pay = String(S.scValToNative(deployed.value));

const payArgs = [address(user), address(shop), address(XLM), S.nativeToScVal(AMOUNT, { type: "i128" })];
const pin = S.nativeToScVal(
  { code, contract: new S.Address(pay) },
  { type: { code: ["symbol"], contract: ["symbol"] } },
);
const guardArgs = [
  address(user),
  S.xdr.ScVal.scvVec([pin]),
  address(pay),
  symbol("pay"),
  S.xdr.ScVal.scvVec(payArgs),
];
say(`Payment contract  ${pay}`, `Guard             ${GUARD}`);

const start = await balance(shop);
const before = await run(relayer, await approve(user, relayer, GUARD, "call", guardArgs));
const paid = (await balance(shop)) - start;
say(
  "1. Through the guard, code unchanged: goes through",
  `   the shop gets ${xlm(paid)} of 100   ${EXPLORER}/tx/${before.hash}`,
);

const plain = await approve(user, relayer, pay, "pay", payArgs);
const guarded = await approve(user, relayer, GUARD, "call", guardArgs);
const early = await prepare(relayer, guarded);
const swap = await run(admin, invoke(pay, "upgrade", [S.nativeToScVal(swapped)]));
say(
  "2. The user approves the same payment twice, plain and guarded. Before either is sent,",
  "   the contract's admin replaces its code",
  `   ${EXPLORER}/tx/${swap.hash}`,
);

// The guard refuses in simulation, so a wallet would never send this. It is sent here to leave a
// record. The new code is added to the entries it may load, so only the guard can be what stops it.
const { refused } = await prepare(relayer, guarded);
if (!refused?.includes("Error(Contract, #1)")) throw new Error(`expected CodeChanged, got ${refused}`);
const tx = S.rpc.assembleTransaction(early.tx, early.sim);
const newCode = S.xdr.LedgerKey.contractCode(new S.xdr.LedgerKeyContractCode({ hash: swapped }));
const data = new S.SorobanDataBuilder(early.sim.transactionData.build());
data.setReadOnly([...data.getReadOnly(), newCode]);
tx.setSorobanData(data.build());
const [userBefore, shopBefore] = [await balance(user), await balance(shop)];
const stopped = await send(relayer, tx.build());
if (stopped.ok) throw new Error("the guard let the payment through");
say(
  "3. The guarded approval: refused, CodeChanged",
  `   the user loses ${xlm(userBefore - (await balance(user)))}   ${EXPLORER}/tx/${stopped.hash}`,
);

const adminBefore = await balance(admin);
const taken = await run(relayer, plain);
const [shopGot, adminGot] = [(await balance(shop)) - shopBefore, (await balance(admin)) - adminBefore];
say(
  "4. The plain approval: goes through, with the new code",
  `   the shop gets ${xlm(shopGot)}, the admin ${xlm(adminGot)}   ${EXPLORER}/tx/${taken.hash}`,
);
if (paid !== 100 || Math.round(shopGot) !== 10 || Math.round(adminGot) !== 90) {
  throw new Error("the balances are not what this demo describes");
}

const save = process.argv.indexOf("--save");
if (save > 0) {
  const record = {
    network: "testnet",
    guard: GUARD,
    payment_contract: pay,
    code_before: code.toString("hex"),
    code_after: swapped.toString("hex"),
    guarded_before_swap_tx: before.hash,
    swap_tx: swap.hash,
    guarded_after_swap_tx: stopped.hash,
    plain_after_swap_tx: taken.hash,
    run_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
  };
  writeFileSync(process.argv[save + 1], JSON.stringify(record, null, 2) + "\n");
}
