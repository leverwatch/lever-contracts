# Lever contracts

**The on-chain half of [Lever](https://github.com/leverwatch/lever): a guard that refuses a payment when a contract's code or settings changed after you approved it, an exit that gets your money out before a pool's new code goes live, and a registry where data and powers manifests are signed by whoever stands behind them.**

[![ci](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml/badge.svg)](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml)

**[Judges: start here](https://github.com/leverwatch/lever#judges-start-here)** · **[Try it now](https://github.com/leverwatch/lever#try-it-now-3-steps-about-4-minutes)** · **[Demo video, 2.5 minutes](https://www.youtube.com/watch?v=J7_agKoUnVM)** · **[Used on mainnet](#on-mainnet)**

[Live site](https://leverwatch.pages.dev/) · [Main repository](https://github.com/leverwatch/lever) · [Site repository](https://github.com/leverwatch/lever-web) · [Registry on testnet](https://stellar.expert/explorer/testnet/contract/CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ)

Lever maps who can change, pause or drain Stellar DeFi contracts. This repo holds its Soroban contracts. All run on testnet, and the guard and the exit have also been [used once on mainnet](#on-mainnet):

| Contract | What it does | Testnet |
| --- | --- | --- |
| [Guard](#guard) | Runs a call only while every contract you pinned still has the code and settings you checked | `CD5VNWKC7VY5GVR5C5VGK42OE5DAGT6FNFDLB5GIP3XG6QONYDBMDVLW` |
| [Exit](#exit) | Sends a withdrawal you signed in advance, once new code is waiting for the pool | `CCGOE7GA6UG6EBA2PAKCCSYZCP3IOYPIE7PYTSMRMRG4NUVMOZCGJYV2` |
| [Registry](#registry) | Records report hashes and powers manifests, each under the address that signed it | `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ` |
| [Demo protocol](#demo-protocol) | A stand-in protocol with one admin, used to show a manifest signed by a contract's real admin | `CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z` |

**In use now:** the Lever site's track job anchors each new data version here, several times a day, as publisher `GAQONBEFW3XRVOGA6JTZWPRYJVLRQF2ZMLDUEONZ4QKL4NL3GZV2MUYR` with subject `site`; [lever-web](https://github.com/leverwatch/lever-web)'s `scripts/verify.mjs` checks every anchor against its transaction. CI rebuilds all four contracts and fails unless their Wasm hashes equal the deployed ones.

## On mainnet

On 31 Dec 2026 we used the guard and the exit once on Stellar mainnet, with about $4 of our own money, on an Aquarius pool we do not control. Aquarius had scheduled new code for that pool two days earlier, ready from 1 Jan 2027, 08:34 UTC.

| UTC | Step | What happened |
| --- | --- | --- |
| 10:39:00 | [A swap through the guard](https://stellar.expert/explorer/public/tx/1c2bfd2715556c15c28404edbf5fd6ba3cae5485bb85cf259bf6f88d3cacc3a7) | 20 XLM became 2.1624 USDC, held to the pool's code and its 0.1% fee |
| 10:39:10 | [A deposit in the pool](https://stellar.expert/explorer/public/tx/970bb264f78532718f3516fdc958971567775ed0a433b1c3ba73c3c8ff0d3689) | 19.78 XLM and 2.14 USDC |
| 10:39:50 | [An exit order left on chain](https://stellar.expert/explorer/public/tx/9341493ff6e21e1f68ad36fa7f12177bf7a5cc71951ed481fad50b5df9dc9f52) | It names one watcher and a tip of 0.5 XLM. Asked to send it now, the exit refuses: `NoAlarm` |
| 10:39:55 | [The alarm](https://stellar.expert/explorer/public/tx/cbcbbe2cf10ddcdabddaff446f1563af5db51a51e325d1a363f718b881a91a50) | The watcher found Aquarius's waiting code in the pool's storage and reported it |
| 10:40:10 | [The order sent from another account](https://stellar.expert/explorer/public/tx/99503e6f5439c8cb30f700d4ee18de2d1746f73d351adf2e1be927747c4aaa5e) | **The owner got back 19.76 XLM and 2.14 USDC, then paid the 0.5 XLM tip.** The sender earned 0.46 XLM after the network fee |

What this shows: both contracts work with real money, on a real protocol, against an upgrade someone else scheduled. What it does not show: demand, or a rescue. All three accounts are ours, and we expect the new code to [pay the same](#forecast).

Before the upgrade we also signed a second guarded swap and kept it, to send once the pool runs its new code. The SHA-256 of that approval is in `deployments/mainnet.json`.

Check all of it against the network, without a key:

```sh
cd demo && npm ci && node mainnet-check.mjs
```

- Exit: [`CAWAJGJIHBGHIS5NZ7TACE6BAAZFGTVSVESPVN6GUVU77HQM5OWFE3TJ`](https://stellar.expert/explorer/public/contract/CAWAJGJIHBGHIS5NZ7TACE6BAAZFGTVSVESPVN6GUVU77HQM5OWFE3TJ)
- Guard: [`CC3L74AUEZQTH5HJE4VBPWRLXG6BIZ6BKJX3BEIXFBBV5S3KPAW6RPL7`](https://stellar.expert/explorer/public/contract/CC3L74AUEZQTH5HJE4VBPWRLXG6BIZ6BKJX3BEIXFBBV5S3KPAW6RPL7)

They run the same Wasm as on testnet, which an outside service [rebuilt from this source](#the-deployed-code-matches-this-source), and nobody can change it: neither has an admin or an upgrade function. **Neither has had an outside audit**, so do not trust them with money you cannot lose. The three hosted watchers still work on testnet only; this alarm came from our own computer. `demo/mainnet-run.mjs` is the program we ran.

## Guard

On Stellar you can sign an approval for one call and let someone else submit it: a relayer, a passkey wallet's backend, an agent. The approval names the contract and the arguments, not the code or the settings. If the contract's admin raises a fee or replaces the code before the approval is submitted, your approval still works. The contract can only pull the amounts you signed for, but its code and settings decide where they go next.

`contracts/guard` closes that gap. You sign the same call wrapped in the guard, with the code hash of each contract you checked and the settings you want held, such as `fee()` still answering 1%. If any of them is different when the call arrives, everything is refused and no money moves.

The same 100 XLM payment on testnet, with a 1% fee, approved twice by the same user, then the contract was changed before either approval was sent:

| What the admin changed | The plain approval | The approval through the guard |
| --- | --- | --- |
| [The fee, from 1% to 90%](https://stellar.expert/explorer/testnet/tx/abb3819eacee8c95d417ab47ca2212d5bc9391136f117428b37b795fb3fd5607) | **Goes through.** The shop gets 10 XLM, the admin 90: [`3aec7ed1…`](https://stellar.expert/explorer/testnet/tx/3aec7ed1a817a5967ed48f82e6056bc5e2501209c492d5e6eb193ef13540449b) | **Refused**, `SettingChanged`. The user loses nothing: [`be2d1d0a…`](https://stellar.expert/explorer/testnet/tx/be2d1d0a41238517cc1dab92c8feb6edcabbea99292fbb77ed4111553063da38) |
| [The code](https://stellar.expert/explorer/testnet/tx/9354f402d7f1ee7e644406b2fb7f2546988b200530bd476b5bd173151011156d) | **Goes through.** The shop gets 10 XLM, the admin 90: [`bb813305…`](https://stellar.expert/explorer/testnet/tx/bb813305b4a6d07edb9087cbed83841f1ea8484a5aedb27d4e427e9da054a630) | **Refused**, `CodeChanged`. The user loses nothing: [`430a5c88…`](https://stellar.expert/explorer/testnet/tx/430a5c88300416f0f60c3c26d5b59d82b0221435a818b8f91db347ffe0276836) |

With nothing changed, the [same guarded payment](https://stellar.expert/explorer/testnet/tx/235e94c9383b0418a603f77f261f02e498b8523034c76cf03c1293e0adc38088) paid the shop its 99 XLM. All the transactions are in `deployments/testnet-guard-proof.json`.

**Run it yourself.** Press "Run this test now" on [Lever's home page](https://leverwatch.pages.dev/#guard), or use Node 22.12 or later. It takes about a minute and makes its own testnet accounts, so it needs no key and no environment variable:

```sh
cd demo && npm ci && node guard.mjs
```

- `call(user, pins, target, function, args)`: needs `user`'s authorization over the whole call, so whoever submits it cannot change a pin. `target` must be pinned, unless it is a Stellar asset, whose code is fixed. Pins are checked before the call and again after it. Returns what the target returns.
- `changed(pins)`: the pinned contracts whose code or pinned settings are no longer what was checked. Free to simulate.

A pin is `{ contract, code, settings }`, and a setting is `{ read, args, value }`: a read function of that contract, and a one-item list with what it answered. Settings are read only once the code holds, because replaced code could answer anything. [Check](https://leverwatch.pages.dev/sign.html) makes the pins for any mainnet transaction you paste, and [`assets/pins.js`](https://github.com/leverwatch/lever-web/blob/main/assets/pins.js) does the same in a wallet.

**What it does not do:**

- It holds a setting only if the contract has a read function for it.
- A value that moves by itself, such as a running total, will stop the call. Do not pin it.
- It sees only the contracts and settings you pin.
- When only the code changes, a transaction that was fully prepared before the change already fails on Stellar without the guard, because it lists the code it may load. For code, the guard is for approvals that somebody else prepares and submits later.
- It must never hold tokens or a role: anyone can make a call through it.
- It has had no outside audit. On mainnet it has been [used once](#on-mainnet), by us.

The guard has no admin, no storage and no upgrade function. `contracts/guard-demo` is the payment contract used here; built with its `swapped` feature, it is the code that keeps 90%.

This is the guard's second version. The [first](https://stellar.expert/explorer/testnet/contract/CCRUUXNNDE6VADXHOZ7BQKS4NZFK4L5I3RRTJPNAX5GERU2FSUA7VZCY), which held code only, is the one in the demo video (`deployments/testnet-guard-v1.json`).

## Exit

Some pools make new code wait before it goes live, often three days. The wait is there so that people can leave, but it helps only those who notice. On 29 Dec 2026, new code was scheduled this way for [205 contracts of Aquarius](https://leverwatch.pages.dev/directory.html), a Stellar exchange. Scheduled code is normal and usually harmless; the question is who gets to decide in time.

`contracts/exit` lets you decide in advance. You sign one order: this pool, while it still runs the code I trust, this withdrawal, at least this much back. It can sit on chain for up to about 180 days and does nothing. Once new code is waiting, **anyone can send it**. The withdrawal goes to you, and whoever sent it earns the tip you chose, in the same transaction.

Our run on testnet, with two people who saved 1,000 XLM each in the same pool:

| Step | What happened |
| --- | --- |
| One of them [leaves an order on chain](https://stellar.expert/explorer/testnet/tx/d8703b7cd6f4f0b65c37baa3735738b7c66aebc36f3765f563544671559dffd4) | It names three watchers and a tip of 0.5 XLM. A stranger tries to send it at once: refused, `NoAlarm` |
| The admin [schedules new code](https://stellar.expert/explorer/testnet/tx/87bbc554e555b841c0fe5fb4d796e9eec75194e6b299b4fccc8f4db5fc067d80) that keeps every withdrawal | Two watchers stay silent. The third [raises the alarm](https://stellar.expert/explorer/testnet/tx/9dc2262ce0618af5deb8a903844b2bcb7dccdd92845c9e9e76c93a7a3be42a24) |
| A stranger [sends the order](https://stellar.expert/explorer/testnet/tx/945d932def68d721646531195a44793901e8a0927d89121fb6efc7760be5e472) | **The owner gets 1,000 XLM and pays the 0.5 tip.** The stranger earns 0.48 XLM after the network fee |
| The wait ends and [the new code goes live](https://stellar.expert/explorer/testnet/tx/0f838a8b8bb0b5f63fc534004ee506d6aaa8e48b3dfc9ad25ac80858600bf533) | |
| The other person [withdraws 1,000 XLM](https://stellar.expert/explorer/testnet/tx/84e1b1d35ac7c09b1c868eca0ff1142aa17465f742b9f4a0909bb38f4c069cac) | **They get nothing.** The admin gets all 1,000 |

**Run it yourself.** Press "Run this test now" on [Lever's home page](https://leverwatch.pages.dev/#exit), or use Node 22.12 or later. It takes about a minute and a half and makes its own testnet accounts:

```sh
cd demo && npm ci && node exit.mjs
```

### What sets an order free

- **A watcher's alarm.** You name the watchers you trust, and any one of them is enough. An alarm names the code the pool runs and the code that is waiting. It ends after 14 days, when its watcher takes it back, or when the pool's code changes.
- **A setting that changed.** You can also name the pool's own read functions, such as `get_emergency_mode`, with the answers they gave when you signed. If one answers differently, the order can be sent with no watcher at all.

Watchers hold no one's money and cannot change an order. The worst a dishonest one can do is stay silent, or raise a false alarm: then you are out of the pool early, with your money, less the tip.

### The three watchers

They watch [a test pool](https://stellar.expert/explorer/testnet/contract/CBJTIRV7VA3MHQSMEEF3H4K7UXZDA5FZIFJC55K3GECIW6D536QS5VPJ) on testnet that has bad code scheduled. All three run the same program, `demo/exit-watch.mjs`, in three places, each with its own key:

| Runs on | Address | Checks | Its alarm |
| --- | --- | --- | --- |
| Cloudflare | `GC5SHDTJ7UWI77SXSY2CCZ3XT4G7NYJ6KETNNW7Q3ZB3HQD6UZITN7XS` | Every 10 minutes | [29 Dec, 11:10 UTC](https://stellar.expert/explorer/testnet/tx/d56e5a888feda505546554e74ae50d5b7c707151e6719fceb86bb5e4f58529d0) |
| GitHub | `GDCX6SJM7V7Y5ROIYWLFX2EWMUO52YA5SW7XL7KDP3RMY6PGTCBXNACK` | Set to twice an hour, but GitHub skips many of these runs: it started 1 in the first 9 hours | [29 Dec, 11:26 UTC](https://stellar.expert/explorer/testnet/tx/991b70788c23775d4523c391953369805b3b3c3e9392e2f9c16aed56378ad457) |
| [Render](https://lever-exit-watcher.onrender.com) | `GCIE7IMAJPM4G3DUSFFAUZ23PPHX52STTEPHYLMWT23SAKDLWRNDMY3W` | Every 10 minutes | [29 Dec, 12:14 UTC](https://stellar.expert/explorer/testnet/tx/92092bce8e2aca556022247348ea8e33f325b72f602945c699b986db1f944faf) |

Watchers also send every order that can be sent. On 29 Dec we [left one on chain](https://stellar.expert/explorer/testnet/tx/298ba1e2ff74a887de13d716879e7e63b1ab25f6e0a5ce45f7efb970c284911d) at 11:29:01 UTC, and the Cloudflare watcher [sent it](https://stellar.expert/explorer/testnet/tx/c17b9ffab1a5a30f33ece7eab23636b22a956b4ffc432b30a3011bbf55198a29) at 11:30:21 in its next round, with nobody at the keyboard. The Render watcher [did the same](https://stellar.expert/explorer/testnet/tx/375fccc21795f53f2e175b857d91c209e138a8d65e42c03c92b80d250541f326) at 12:14:41 with [another](https://stellar.expert/explorer/testnet/tx/c3e4862092c812fc239a093fc236c87be733f0f74095e7423e5c834f2242ccef). Anyone can do that part for the tips, without a key: `node watch.mjs --every 10` makes a test account and starts. To run a watcher of your own, put the key of a testnet account in `WATCHER_KEY`, name the pools after the command, and have people name that account in their orders.

### Functions

- `run(order, sender)`: needs the owner's signature over the order, not over the sender. It checks, in this order: not expired, not cancelled, the pool still runs the code you signed for, and an alarm or a changed setting. Then it makes the withdrawal, checks that you gained at least what you asked for, and pays the tip. If anything fails, everything is undone.
- `raise(watcher, pool, waiting)`, `clear(watcher, pool)` and `alarm(watcher, pool)`: a watcher's alarms.
- `leave(order, approval)`, `count(pool)` and `left(pool, n)`: signed orders kept on chain, so no server has to keep them.
- `cancel(order)`: makes your order useless. `id(order)` is the name it is remembered by.

### What it does not do

- It helps only if new code has to wait. If an admin can replace the code at once, nobody can get out in time.
- For scheduled code, you depend on a watcher you named acting in time. We run all three at first, with the same program, so they can share a mistake. Three hosts protect against one going down, not against us. Name a watcher of your own if you can.
- The contract does not check a watcher's report against the pool's storage, because one Soroban contract cannot read another's.
- The amount is fixed when you sign. If you add money later, sign a new order. If you withdraw some yourself, the old order can fail.
- If the pool cannot pay you, or pays less than your least amount, nothing is sent.
- An order left on chain is public, and so is the amount in it.
- You can always withdraw from the pool yourself. The exit never holds your money.
- It has had no outside audit. On mainnet it has been [used once](#on-mainnet), by us.

The exit has no admin and no upgrade function. It must never hold tokens. `contracts/exit-demo` is the savings pool used here; built with its `swapped` feature, it is the code that keeps every withdrawal.

## Registry

`contracts/registry` lets anyone publish the SHA-256 of a Lever snapshot (a power map of a protocol, served off-chain at a URI), signed by their own address. Readers can see who stands behind which data and check a downloaded report against its hash.

- `publish(publisher, subject, data_ledger, report_hash, uri)`: needs `publisher`'s authorization; replaces only that publisher's record for that subject; `data_ledger` is the publisher's statement of when the data was read and may belong to another network (mainnet data anchored on testnet), so it is not checked against this network; emits a `snapshot` event with the publisher and subject as topics.
- `snapshot(publisher, subject)`: the latest record, if any.
- `declare_manifest(signer, contract, manifest_hash, uri)`: needs `signer`'s authorization; records that the signer vouches for a powers manifest describing `contract`; emits a `manifest` event with the contract and signer as topics. Declarations are kept per signer, so a stranger's declaration sits beside the protocol's and never replaces it.
- `manifest(contract, signer)`: that signer's latest declaration for the contract.

The registry cannot see whether a signer holds any power over the contract it declares for. Readers check that against the contract's own storage: Lever counts a declaration only when its signer holds a role in the contract's power map.

The registry has no admin and no upgrade function. Lever's own Wasm check agrees: the built contract imports neither `update_current_contract_wasm` nor `update_current_contract_executable_ref`.

## Demo protocol

`contracts/demo-protocol` is a stand-in protocol for Lever's testnet demo. It holds nothing of value. One admin can pause it, change its fee, replace its code and hand control to someone else, each behind `require_auth`. It lets the demo show what no mainnet protocol has done yet: the contract's real admin signing a powers manifest.

Testnet: `CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z`, admin `GCEBXLS4CRVLYDVLBRQKPQUXJWC3YV6CM45C2TF22IK5RT6NHMKIXNPE` (Lever's testnet deployer), deployed in `f3dbe83e67cfb09c60d6ea0edeea424a3b605395167f01256c8e54418f9abe58` (`deployments/testnet-demo.json`).

## The deployed code matches this source

| Contract | Rebuilt by GitHub on every push | Rebuilt by [Soroban Verifier](https://sv.blocksmith.co) |
| --- | --- | --- |
| Guard | Identical | **Verified** on 28 Dec 2026 ([report](https://results.sv.blocksmith.co/reports/46df8bb41e0d1e2fcba6d89f19dda4e06db848e00bc2a575bb54302fb40907f3.json)) |
| Guard, first version | Not any more | **Verified** on 27 Dec 2026 ([report](https://results.sv.blocksmith.co/reports/104f4f56a2e7a78b83823e8370144e8de5b357d2ec4b54cb9b9222cbe38f45ed.json)) |
| Exit | Identical | **Verified** on 31 Dec 2026, from its mainnet address ([report](https://results.sv.blocksmith.co/reports/37ad150b978876459cfa6bc5f114019f4c0866933276ee4f1c6ee0180e26997c.json)) |
| Demo protocol | Identical | **Verified** on 27 Dec 2026 ([report](https://results.sv.blocksmith.co/reports/ab8c45d8e5425c5eb1248836f0f9c45c77df5dd51b79db73066922fa8f3e1e60.json)) |
| Registry | Identical | **Verified** on 31 Dec 2026 ([report](https://results.sv.blocksmith.co/reports/f6609a962830b33139495d6802e3d9a7637451c35bd7ad2c72786b41e857521c.json)) |

Soroban Verifier is an independent service, run by 57Blocks and listed in Stellar's docs. It rebuilds a contract from its source, here [commit `dba71fe`](https://github.com/leverwatch/lever-contracts/tree/dba71fe6d3043df9206e0529a56f49840fdb16ce) for the exit, [`f2e492a`](https://github.com/leverwatch/lever-contracts/tree/f2e492a5e22ee9383a3bb53c0b7a9b23b2c100b0) for the guard and [`6095136`](https://github.com/leverwatch/lever-contracts/tree/60951364a0a7cfb4636f5091bfd7170bdc728340) for the rest, and compares the result with the deployed code byte for byte. It says nothing about whether the code is safe.

A result belongs to the code, not to one address, so the guard's and the exit's cover both their mainnet and testnet contracts. The registry did not match in a first trial on 27 Dec 2026, when the service rebuilt on ARM machines. It now rebuilds on x86-64, where the registry was built, and gets the same code.

## Forecast

`forecast/` is not a contract. It works out what scheduled code will pay **before it goes live**, on a copy of mainnet in memory. It reads each ledger entry a call needs over RPC, puts the waiting code in place through the contract's own `apply_upgrade`, and asks the same questions before and after: a small swap each way, and the withdrawal of a real depositor.

It also runs those withdrawals through Lever Exit, against the real pools' code. On 30 Dec 2026, on 19 Aquarius pools with a depositor it could find, the exit refused each order before an alarm and sent it after one, and the depositor got what the pool pays today.

```sh
cd forecast
cargo run --release -- round aquarius.json out     # under a minute, after the build
```

`out/latest.json` then holds the forecast. After the code goes live, run it again: `out/results.json` holds the real answers beside it. [Lever's site](https://leverwatch.pages.dev/forecast.html) shows the published ones.

It also works for a contract Lever has never seen, from the moment new code for it is uploaded. `effects` takes calls people really made to the contract and runs each one twice on the copy, with the old code and with the new code. For each call it compares what comes back and every token movement, and says `same`, `value`, `money`, `refused`, or `unusable` when the old code would refuse the call today too. [Upgrades called before they happen](https://leverwatch.pages.dev/early.html) uses it.

Every entry is read from one moment of mainnet. If one changes while they are being read, all are read again, so a trade in progress cannot look like an effect of the upgrade.

Limits: the copy has nobody's keys, so every signature counts as given, and the program raises the alarm itself. It asks these questions only, not everything the new code can do. It only reads mainnet: no key, no transaction.

## Tests

17 for the forecast, in its own workspace. For the contracts, 56 tests: 21 for the guard, 21 for the exit, 8 for the registry, 6 for the demo protocol. All four have 100% line coverage (`cargo llvm-cov`), and GitHub fails a push that brings it below that. The two test contracts are run as built Wasm, which that tool does not measure.

[cargo-mutants](https://github.com/sourcefrog/cargo-mutants) breaks the code in small ways, one at a time, to see whether a test notices. On 28 Dec 2026 it made 36 changes to the guard, the registry and the demo protocol. 6 did not compile and the tests caught the other 30. An earlier run had found 3 gaps, all in the demo protocol, now closed. On 29 Dec 2026 it made 61 changes to the exit. 10 did not compile. The first run found 4 gaps, now closed, and the tests catch the other 51. Since 30 Dec 2026 GitHub [runs this again](https://github.com/leverwatch/lever-contracts/actions/workflows/planted-bugs.yml) whenever a contract or its tests change, and every week, and fails if any change goes unnoticed.

```sh
cargo mutants -p lever-guard -p lever-exit -p lever-registry -p lever-demo-protocol
```

## Deployments

Mainnet guard and exit: [above](#on-mainnet), with every transaction in `deployments/mainnet.json`.

Testnet registry: `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`, deployed in transaction `ddbaf91e5f1e785072f7c54e64e2a533c5dcb33e20e52df3a26fde579239cf55` (details in `deployments/testnet.json`). An earlier deployment the same day, `CDTF3MBBD7VY266KRGC7642RXM6AXAFPIGXWAJN5Q52ROW53HCVM5236`, is superseded: it rejected snapshots whose data ledger came from mainnet.

Three reviewed mainnet reports from Lever are anchored there (`deployments/testnet-anchors.json`, with transaction hashes). To check one, hash the report file at the pinned commit and compare it with what the registry returns:

```sh
sha256sum fixtures/reports/soroswap-aggregator-v3.json     # in leverwatch/lever at commit 9e7ea89
stellar contract invoke --id CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ --network testnet \
  --source <any testnet identity> --send no -- \
  snapshot --publisher GCEBXLS4CRVLYDVLBRQKPQUXJWC3YV6CM45C2TF22IK5RT6NHMKIXNPE --subject soroswap
```

The demo protocol's admin has declared its powers manifest on the registry (`deployments/testnet-declarations.json`, transaction `8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8`); `lever check manifests/demo-protocol.json --network testnet` finds it and confirms the hash.

`scripts/deploy.sh`, `scripts/deploy-guard.sh`, `scripts/deploy-exit.sh`, `scripts/deploy-demo.sh`, `scripts/anchor.sh` and `scripts/declare.sh` produced these; each takes a Stellar CLI identity name in `LEVER_SOURCE` and never reads a secret key itself.

## How to run

Requires Rust 1.96.0 with the `wasm32v1-none` target (pinned in `rust-toolchain.toml`) and Stellar CLI 30.0.1: soroban-sdk 30 only builds contract Wasm through `stellar contract build`. Later versions build too, but the CLI writes its own version into the Wasm, so only 30.0.1 gives the same hashes as the deployed contracts.

```sh
cargo test
stellar contract build    # writes the contracts to target/wasm32v1-none/release/
```

Neither command needs a key or an environment variable. The contracts are already deployed, so there is nothing to deploy. The helpers in `scripts/` that send testnet transactions need `LEVER_SOURCE`: the name of your own Stellar CLI testnet identity, never a secret key.

## License

MIT
