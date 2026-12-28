//! A payment contract for the guard's testnet demo. As built, it passes a payment on, less the
//! fee its admin set, which starts at 0. Built with the `swapped` feature, it keeps 90% whatever
//! the fee says: the same functions, new code.
#![no_std]

use soroban_sdk::{
    contract, contractimpl, contracttype, token::TokenClient, Address, BytesN, ContractExecutable,
    Env,
};

#[contracttype]
enum Key {
    Admin,
    Fee,
}

#[contract]
pub struct DemoPay;

#[contractimpl]
impl DemoPay {
    pub fn __constructor(env: Env, admin: Address) {
        env.storage().instance().set(&Key::Admin, &admin);
    }

    pub fn pay(env: Env, from: Address, to: Address, token: Address, amount: i128) {
        from.require_auth();
        let token = TokenClient::new(&env, &token);
        // both builds move the whole amount here first, so the user signs the same thing
        let here = env.current_contract_address();
        token.transfer(&from, &here, &amount);
        let bps = if cfg!(feature = "swapped") {
            9_000
        } else {
            fee(&env)
        };
        let kept = amount * i128::from(bps) / 10_000;
        token.transfer(&here, &to, &(amount - kept));
        if kept > 0 {
            let admin = admin(&env);
            token.transfer(&here, &admin, &kept);
        }
    }

    /// The fee in basis points: 100 is 1%.
    pub fn fee(env: Env) -> u32 {
        fee(&env)
    }

    pub fn set_fee(env: Env, bps: u32) {
        admin(&env).require_auth();
        assert!(bps <= 10_000, "over 100%");
        env.storage().instance().set(&Key::Fee, &bps);
    }

    pub fn upgrade(env: Env, wasm_hash: BytesN<32>) {
        admin(&env).require_auth();
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(wasm_hash));
    }
}

fn admin(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&Key::Admin)
        .expect("set in constructor")
}

fn fee(env: &Env) -> u32 {
    env.storage().instance().get(&Key::Fee).unwrap_or(0)
}
