# Lever contracts

Soroban contracts for [Lever](https://github.com/leverwatch/lever), which maps who can change, pause or drain Stellar DeFi protocols.

Work in progress.

## Registry

`contracts/registry` lets anyone publish the SHA-256 of a Lever snapshot (a power map of a protocol, served off-chain at a URI), signed by their own address. Readers can see who stands behind which data and check a downloaded report against its hash.

- `publish(publisher, subject, data_ledger, report_hash, uri)`: needs `publisher`'s authorization; replaces only that publisher's record for that subject; rejects a data ledger later than the current one; emits a `snapshot` event with the publisher and subject as topics.
- `snapshot(publisher, subject)`: the latest record, if any.
- `declare_manifest(signer, contract, manifest_hash, uri)`: needs `signer`'s authorization; records that the signer vouches for a powers manifest describing `contract`; emits a `manifest` event with the contract and signer as topics. Declarations are kept per signer, so a stranger's declaration sits beside the protocol's and never replaces it.
- `manifest(contract, signer)`: that signer's latest declaration for the contract.

The registry cannot see whether a signer holds any power over the contract it declares for. Readers check that against the contract's own storage: Lever counts a declaration only when its signer holds a role in the contract's power map.

The registry has no admin and no upgrade function. Lever's own Wasm check agrees: the built contract imports neither `update_current_contract_wasm` nor `update_current_contract_executable_ref`.

## Build and test

Requires Rust 1.96.0 with the `wasm32v1-none` target (pinned in `rust-toolchain.toml`) and Stellar CLI 30.0.1 or later: soroban-sdk 30 only builds contract Wasm through `stellar contract build`.

```sh
cargo test
stellar contract build    # writes target/wasm32v1-none/release/lever_registry.wasm
```

## License

MIT
