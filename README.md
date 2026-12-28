# Lever contracts

**The on-chain half of [Lever](https://github.com/leverwatch/lever): a guard that refuses a payment when a contract's code or settings changed after you approved it, and a registry where data and powers manifests are signed by whoever stands behind them.**

[![ci](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml/badge.svg)](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml)

**[Live site](https://leverwatch.pages.dev/)** · **[Main repository, start there](https://github.com/leverwatch/lever)** · [Site repository](https://github.com/leverwatch/lever-web) · [Registry on testnet](https://stellar.expert/explorer/testnet/contract/CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ)

Lever maps who can change, pause or drain Stellar DeFi contracts. This repo holds its Soroban contracts, all on testnet:

| Contract | What it does | Testnet |
| --- | --- | --- |
| [Guard](#guard) | Runs a call only while every contract you pinned still has the code and settings you checked | `CD5VNWKC7VY5GVR5C5VGK42OE5DAGT6FNFDLB5GIP3XG6QONYDBMDVLW` |
| [Registry](#registry) | Records report hashes and powers manifests, each under the address that signed it | `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ` |
| [Demo protocol](#demo-protocol) | A stand-in protocol with one admin, used to show a manifest signed by a contract's real admin | `CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z` |

**In use now:** the Lever site's track job anchors each new data version here, several times a day, as publisher `GAQONBEFW3XRVOGA6JTZWPRYJVLRQF2ZMLDUEONZ4QKL4NL3GZV2MUYR` with subject `site`; [lever-web](https://github.com/leverwatch/lever-web)'s `scripts/verify.mjs` checks every anchor against its transaction. CI rebuilds all three contracts and fails unless their Wasm hashes equal the deployed ones.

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
- It is on testnet only and has had no outside audit.

The guard has no admin, no storage and no upgrade function. `contracts/guard-demo` is the payment contract used here; built with its `swapped` feature, it is the code that keeps 90%.

This is the guard's second version. The [first](https://stellar.expert/explorer/testnet/contract/CCRUUXNNDE6VADXHOZ7BQKS4NZFK4L5I3RRTJPNAX5GERU2FSUA7VZCY), which held code only, is the one in the demo video (`deployments/testnet-guard-v1.json`).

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
| Demo protocol | Identical | **Verified** on 27 Dec 2026 ([report](https://results.sv.blocksmith.co/reports/ab8c45d8e5425c5eb1248836f0f9c45c77df5dd51b79db73066922fa8f3e1e60.json)) |
| Registry | Identical | Not identical in a trial run, so not published |

Soroban Verifier is an independent service, run by 57Blocks and listed in Stellar's docs. It rebuilds a contract from its source, here [commit `f2e492a`](https://github.com/leverwatch/lever-contracts/tree/f2e492a5e22ee9383a3bb53c0b7a9b23b2c100b0) for the guard and [`6095136`](https://github.com/leverwatch/lever-contracts/tree/60951364a0a7cfb4636f5091bfd7170bdc728340) for the other two, and compares the result with the deployed code byte for byte. It says nothing about whether the code is safe.

About the registry: in the trial on 27 Dec 2026 the service rebuilt on ARM machines. The registry was built on x86-64, as GitHub's check is. The ARM rebuild had the same size and some different bytes. The service's own docs say that the same tools can give different code on another kind of machine, which is the likely reason.

## Tests

35 tests: 21 for the guard, 8 for the registry, 6 for the demo protocol. All three have 100% line coverage (`cargo llvm-cov`).

[cargo-mutants](https://github.com/sourcefrog/cargo-mutants) breaks the code in small ways, one at a time, to see whether a test notices. On 28 Dec 2026 it made 36 changes to these three contracts. 6 did not compile and the tests caught the other 30. An earlier run had found 3 gaps, all in the demo protocol, now closed.

```sh
cargo mutants -p lever-guard -p lever-registry -p lever-demo-protocol
```

## Deployments

Testnet registry: `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ`, deployed in transaction `ddbaf91e5f1e785072f7c54e64e2a533c5dcb33e20e52df3a26fde579239cf55` (details in `deployments/testnet.json`). An earlier deployment the same day, `CDTF3MBBD7VY266KRGC7642RXM6AXAFPIGXWAJN5Q52ROW53HCVM5236`, is superseded: it rejected snapshots whose data ledger came from mainnet.

Three reviewed mainnet reports from Lever are anchored there (`deployments/testnet-anchors.json`, with transaction hashes). To check one, hash the report file at the pinned commit and compare it with what the registry returns:

```sh
sha256sum fixtures/reports/soroswap-aggregator-v3.json     # in leverwatch/lever at commit 9e7ea89
stellar contract invoke --id CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ --network testnet \
  --source <any testnet identity> --send no -- \
  snapshot --publisher GCEBXLS4CRVLYDVLBRQKPQUXJWC3YV6CM45C2TF22IK5RT6NHMKIXNPE --subject soroswap
```

The demo protocol's admin has declared its powers manifest on the registry (`deployments/testnet-declarations.json`, transaction `8fb176f408a5a39d9b90dcf054ff37c4d36d29a6689351756f8de2b76d7d87d8`); `lever check manifests/demo-protocol.json --network testnet` finds it and confirms the hash.

`scripts/deploy.sh`, `scripts/deploy-guard.sh`, `scripts/deploy-demo.sh`, `scripts/anchor.sh` and `scripts/declare.sh` produced these; each takes a Stellar CLI identity name in `LEVER_SOURCE` and never reads a secret key itself.

## How to run

Requires Rust 1.96.0 with the `wasm32v1-none` target (pinned in `rust-toolchain.toml`) and Stellar CLI 30.0.1 or later: soroban-sdk 30 only builds contract Wasm through `stellar contract build`.

```sh
cargo test
stellar contract build    # writes the contracts to target/wasm32v1-none/release/
```

Neither command needs a key or an environment variable. The contracts are already deployed, so there is nothing to deploy. The helpers in `scripts/` that send testnet transactions need `LEVER_SOURCE`: the name of your own Stellar CLI testnet identity, never a secret key.

## License

MIT
