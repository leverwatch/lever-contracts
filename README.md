# Lever contracts

Soroban contracts for [Lever](https://github.com/leverwatch/lever), which maps who can change, pause or drain Stellar DeFi protocols.

Work in progress.

## Registry

`contracts/registry` lets anyone publish the SHA-256 of a Lever snapshot (a power map of a protocol, served off-chain at a URI), signed by their own address. Readers can see who stands behind which data and check a downloaded report against its hash.

- `publish(publisher, subject, data_ledger, report_hash, uri)`: needs `publisher`'s authorization; replaces only that publisher's record for that subject; `data_ledger` is the publisher's statement of when the data was read and may belong to another network (mainnet data anchored on testnet), so it is not checked against this network; emits a `snapshot` event with the publisher and subject as topics.
- `snapshot(publisher, subject)`: the latest record, if any.
- `declare_manifest(signer, contract, manifest_hash, uri)`: needs `signer`'s authorization; records that the signer vouches for a powers manifest describing `contract`; emits a `manifest` event with the contract and signer as topics. Declarations are kept per signer, so a stranger's declaration sits beside the protocol's and never replaces it.
- `manifest(contract, signer)`: that signer's latest declaration for the contract.

The registry cannot see whether a signer holds any power over the contract it declares for. Readers check that against the contract's own storage: Lever counts a declaration only when its signer holds a role in the contract's power map.

The registry has no admin and no upgrade function. Lever's own Wasm check agrees: the built contract imports neither `update_current_contract_wasm` nor `update_current_contract_executable_ref`.

## Demo protocol

`contracts/demo-protocol` is a stand-in protocol for Lever's testnet demo. It holds nothing of value. One admin can pause it, change its fee, replace its code and hand control to someone else, each behind `require_auth`. It lets the demo show what Lever cannot do on mainnet: the contract's real admin signing a powers manifest, and a real upgrade being caught by the watcher.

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

`scripts/deploy.sh`, `scripts/deploy-demo.sh`, `scripts/anchor.sh` and `scripts/declare.sh` produced these; both take a Stellar CLI identity name in `LEVER_SOURCE` and never read a secret key themselves.

## Build and test

Requires Rust 1.96.0 with the `wasm32v1-none` target (pinned in `rust-toolchain.toml`) and Stellar CLI 30.0.1 or later: soroban-sdk 30 only builds contract Wasm through `stellar contract build`.

```sh
cargo test
stellar contract build    # writes target/wasm32v1-none/release/lever_registry.wasm
```

## License

MIT
