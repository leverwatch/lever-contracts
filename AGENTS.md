# AGENTS.md

Instructions for working on this repository.

## Layout

- `contracts/registry`: snapshot hashes and manifest declarations. No admin, no upgrade.
- `contracts/demo-protocol`: testnet stand-in with one admin, used by Lever's demo.
- `contracts/guard`: runs a call only while the pinned contracts keep their code. No admin, no upgrade, no storage.
- `contracts/guard-demo`: a payment contract whose admin can replace its code. Its two builds are the guard's test files, in `contracts/guard/fixtures`; rebuild both after changing it.
- `demo/`: the guard's testnet proof, in Node, with accounts made for each run.
- `deployments/`: where each contract is deployed, with transaction hashes. `scripts/`: deploy, anchor and declare helpers.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
stellar contract build --locked        # Stellar CLI 30.0.1+; plain cargo build cannot produce the Wasm
cd demo && npm ci && node guard.mjs     # Node 22.12+; sends testnet transactions, needs no key
```

## Rules

- Testnet only for the guard and the demo contracts. Scripts take a Stellar CLI identity name in `LEVER_SOURCE`; never put a secret key in the repo or on a command line.
- After deploying, record the contract ID, transaction and Wasm SHA-256 in `deployments/`, and keep superseded deployments listed with the reason.
