//! A payment contract for the guard's testnet demo. As built, it passes a payment on in full.
//! Built with the `swapped` feature, it keeps 90% for its admin: the same function, new code.
#![no_std]

use soroban_sdk::{
    contract, contractimpl, contracttype, token::TokenClient, Address, BytesN, ContractExecutable,
    Env,
};

#[contracttype]
enum Key {
    Admin,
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
        let kept = if cfg!(feature = "swapped") {
            amount / 10 * 9
        } else {
            0
        };
        token.transfer(&here, &to, &(amount - kept));
        if kept > 0 {
            let admin = admin(&env);
            token.transfer(&here, &admin, &kept);
        }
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
