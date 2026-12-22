# AGENTS.md

Instructions for working on this repository.

## Layout

- `contracts/registry`: snapshot hashes and manifest declarations. No admin, no upgrade.
- `contracts/demo-protocol`: testnet stand-in with one admin, used by Lever's demo.
- `deployments/`: where each contract is deployed, with transaction hashes. `scripts/`: deploy, anchor and declare helpers.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
stellar contract build --locked        # Stellar CLI 30.0.1+; plain cargo build cannot produce the Wasm
```

## Rules

- Testnet only for the demo protocol. Scripts take a Stellar CLI identity name in `LEVER_SOURCE`; never put a secret key in the repo or on a command line.
- After deploying, record the contract ID, transaction and Wasm SHA-256 in `deployments/`, and keep superseded deployments listed with the reason.
