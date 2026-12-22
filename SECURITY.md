# Internal security review

This is the Lever team's own review, done on 22 Dec 2026. It is not an audit.

## What was checked

- **Authorization.** `publish` requires the publisher's authorization and `declare_manifest` the signer's (tests: `publish_without_auth_fails`, `manifest_declaration_without_auth_fails`). Records are keyed by publisher or signer, so nobody can overwrite another address's record (tests: `publishers_do_not_overwrite_each_other`, `manifest_declarations_need_the_signers_auth_and_stay_per_signer`).
- **No admin, no upgrade.** The registry stores no privileged address and its Wasm imports neither `update_current_contract_wasm` nor `update_current_contract_executable_ref`; Lever's own scan of the testnet deployment agrees.
- **Trust in declarations.** The registry cannot know whether a signer has power over the contract it declares for. That check belongs to readers; Lever only looks up declarations from addresses holding a role in the contract.
- **Storage growth.** Anyone can write records, but each writer pays for its own entries. Entries are extended when written to the network's maximum entry TTL (the code asks for a year; the host caps it at about 180 days on testnet in Dec 2026); after that they can be archived and must be restored to be read. Only the records are extended, not the contract instances: an instance left unused past its own TTL must be restored before it can be called.
- **Demo protocol.** Every state-changing function requires the admin (tests: `admin_actions_need_the_admin`, `pause_without_auth_fails`). It holds no funds and exists only on testnet.
- **Deployed code matches source.** CI builds the Wasm from the committed source and fails unless its SHA-256 equals the hash recorded for each deployed contract in `deployments/testnet.json` and `deployments/testnet-demo.json`.
- **Scripts.** Deploy, anchor and declare scripts take a Stellar CLI identity name and never read or print a secret key.
- **CI.** `permissions: contents: read`, actions pinned to commit SHAs, and the Stellar CLI download is checked against its SHA-256.

## Known limitations

- `cargo audit` on 22 Dec 2026 reported two advisories, RUSTSEC-2026-0387 (`crypto-bigint` 0.5.5, timing variability) and RUSTSEC-2026-0620 (`curve25519-dalek` 4.1.3, AVX-512 backend bug), plus two unmaintained crates (`chrono`, `paste`). All four come in through `soroban-env-host`, which soroban-sdk 30.1.0 uses for native tests. None of them is in the Wasm build tree (`cargo tree --target wasm32v1-none`), so the deployed contracts do not include them. Fixing them needs a newer soroban-env-host from upstream.
