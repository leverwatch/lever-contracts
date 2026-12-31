# AGENTS.md

Instructions for working on this repository.

## Layout

- `contracts/registry`: snapshot hashes and manifest declarations. No admin, no upgrade.
- `contracts/demo-protocol`: testnet stand-in with one admin, used by Lever's demo.
- `contracts/guard`: runs a call only while the pinned contracts keep their code. No admin, no upgrade, no storage.
- `contracts/guard-demo`: a payment contract whose admin can replace its code. Its two builds are the guard's test files, in `contracts/guard/fixtures`; rebuild both after changing it.
- `contracts/exit`: sends a withdrawal signed in advance, on a watcher's alarm. No admin, no upgrade, holds nothing.
- `contracts/exit-demo`: a savings pool with a wait before new code. Its two builds are the exit's test files, in `contracts/exit/fixtures`; rebuild both after changing it.
- `demo/`: the testnet proofs of the guard (`guard.mjs`) and the exit (`exit.mjs`), in Node, with accounts made for each run. `watch.mjs` is the exit's watcher; `cloudflare/` and `.github/workflows/watch.yml` run it on a schedule. `run.mjs` and `exit-run.mjs` are copied to lever-web, for its home page.
- `deployments/`: where each contract is deployed, with transaction hashes. `scripts/`: deploy, anchor and declare helpers.

## Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
stellar contract build --locked        # Stellar CLI 30.0.1+; plain cargo build cannot produce the Wasm
cd demo && npm ci && node guard.mjs     # Node 22.12+; sends testnet transactions, needs no key
node exit.mjs                           # the same for the exit
```

## Rules

- Testnet only for new deployments. The guard and the exit were used once on mainnet, on 31 Dec 2026 (`deployments/mainnet.json`); send nothing more there unless a maintainer decides it. Scripts take a Stellar CLI identity name in `LEVER_SOURCE`; never put a secret key in the repo or on a command line.
- After deploying, record the contract ID, transaction and Wasm SHA-256 in `deployments/`, and keep superseded deployments listed with the reason.
