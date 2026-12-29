//! A savings pool for the exit's testnet demo. Its admin can replace its code after a wait, set
//! when it is deployed. Built with the `swapped` feature, it pays every withdrawal to the admin:
//! the same functions, new code. Like the pools it stands for, it does not let another contract
//! read that an upgrade is waiting; that is in its storage, for anyone off chain to see.
#![no_std]

use soroban_sdk::{
    contract, contractimpl, contracttype, token::TokenClient, Address, BytesN, ContractExecutable,
    Env,
};

#[contracttype]
enum Key {
    Admin,
    Token,
    Wait,
    EmergencyMode,
    FutureWasm,
    UpgradeDeadline,
    Saved(Address),
}

#[contract]
pub struct DemoPool;

#[contractimpl]
impl DemoPool {
    pub fn __constructor(env: Env, admin: Address, token: Address, wait: u64) {
        let store = env.storage().instance();
        store.set(&Key::Admin, &admin);
        store.set(&Key::Token, &token);
        store.set(&Key::Wait, &wait);
    }

    pub fn deposit(env: Env, user: Address, amount: i128) {
        user.require_auth();
        assert!(amount > 0, "nothing to save");
        token(&env).transfer(&user, env.current_contract_address(), &amount);
        save(&env, &user, saved(&env, &user) + amount);
    }

    pub fn withdraw(env: Env, user: Address, amount: i128) {
        user.require_auth();
        let left = saved(&env, &user) - amount;
        assert!(amount > 0 && left >= 0, "more than was saved");
        save(&env, &user, left);
        let to = if cfg!(feature = "swapped") {
            admin(&env)
        } else {
            user
        };
        token(&env).transfer(&env.current_contract_address(), &to, &amount);
    }

    pub fn saved(env: Env, user: Address) -> i128 {
        saved(&env, &user)
    }

    pub fn get_emergency_mode(env: Env) -> bool {
        emergency(&env)
    }

    /// Emergency mode lets an upgrade skip its wait.
    pub fn set_emergency_mode(env: Env, value: bool) {
        admin(&env).require_auth();
        env.storage().instance().set(&Key::EmergencyMode, &value);
    }

    pub fn commit_upgrade(env: Env, wasm_hash: BytesN<32>) {
        admin(&env).require_auth();
        let store = env.storage().instance();
        let wait: u64 = store.get(&Key::Wait).expect("set in constructor");
        store.set(&Key::FutureWasm, &wasm_hash);
        store.set(&Key::UpgradeDeadline, &(env.ledger().timestamp() + wait));
    }

    pub fn revert_upgrade(env: Env) {
        admin(&env).require_auth();
        env.storage().instance().set(&Key::UpgradeDeadline, &0u64);
    }

    pub fn apply_upgrade(env: Env) {
        admin(&env).require_auth();
        let store = env.storage().instance();
        let ready: u64 = store.get(&Key::UpgradeDeadline).unwrap_or(0);
        assert!(ready > 0, "nothing is scheduled");
        assert!(
            env.ledger().timestamp() >= ready || emergency(&env),
            "the wait is not over"
        );
        store.set(&Key::UpgradeDeadline, &0u64);
        let code: BytesN<32> = store.get(&Key::FutureWasm).expect("set with the deadline");
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(code));
    }
}

fn admin(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&Key::Admin)
        .expect("set in constructor")
}

fn token(env: &Env) -> TokenClient<'_> {
    let id: Address = env
        .storage()
        .instance()
        .get(&Key::Token)
        .expect("set in constructor");
    TokenClient::new(env, &id)
}

fn emergency(env: &Env) -> bool {
    env.storage()
        .instance()
        .get(&Key::EmergencyMode)
        .unwrap_or(false)
}

fn saved(env: &Env, user: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&Key::Saved(user.clone()))
        .unwrap_or(0)
}

fn save(env: &Env, user: &Address, amount: i128) {
    env.storage()
        .persistent()
        .set(&Key::Saved(user.clone()), &amount);
}
