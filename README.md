# Lever contracts

**The on-chain half of [Lever](https://github.com/leverwatch/lever): a registry where data and powers manifests are signed by whoever stands behind them.**

[![ci](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml/badge.svg)](https://github.com/leverwatch/lever-contracts/actions/workflows/ci.yml)

**[Live site](https://leverwatch.pages.dev/)** · **[Main repository, start there](https://github.com/leverwatch/lever)** · [Site repository](https://github.com/leverwatch/lever-web) · [Registry on testnet](https://stellar.expert/explorer/testnet/contract/CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ)

Lever maps who can change, pause or drain Stellar DeFi contracts. This repo holds the two Soroban contracts it uses on testnet:

| Contract | What it does | Testnet |
| --- | --- | --- |
| Registry | Records report hashes and powers manifests, each under the address that signed it | `CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ` |
| Demo protocol | A stand-in protocol with one admin, used to show a manifest signed by a contract's real admin | `CDEFOOEGJMAV5XWDHXKSLEYQJXWORA3TI7VGKGCIBQZPWNNX4PRQQE3Z` |

**In use now:** the Lever site's track job anchors each new data version here, several times a day, as publisher `GAQONBEFW3XRVOGA6JTZWPRYJVLRQF2ZMLDUEONZ4QKL4NL3GZV2MUYR` with subject `site`; [lever-web](https://github.com/leverwatch/lever-web)'s `scripts/verify.mjs` checks every anchor against its transaction. CI rebuilds both contracts and fails unless their Wasm hashes equal the deployed ones.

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

`scripts/deploy.sh`, `scripts/deploy-demo.sh`, `scripts/anchor.sh` and `scripts/declare.sh` produced these; each takes a Stellar CLI identity name in `LEVER_SOURCE` and never reads a secret key itself.

## How to run

Requires Rust 1.96.0 with the `wasm32v1-none` target (pinned in `rust-toolchain.toml`) and Stellar CLI 30.0.1 or later: soroban-sdk 30 only builds contract Wasm through `stellar contract build`.

```sh
cargo test
stellar contract build    # writes lever_registry.wasm and lever_demo_protocol.wasm to target/wasm32v1-none/release/
```

Neither command needs a key or an environment variable. The contracts are already deployed, so there is nothing to deploy. The helpers in `scripts/` that send testnet transactions need `LEVER_SOURCE`: the name of your own Stellar CLI testnet identity, never a secret key.

## License

MIT
