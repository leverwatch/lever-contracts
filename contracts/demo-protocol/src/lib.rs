//! A stand-in protocol for Lever's testnet demo: one admin who can pause it,
//! replace its code, change its fee and hand control to someone else. It
//! holds nothing of value. It exists so the demo can show a real admin
//! signing a powers manifest and a real code upgrade being caught.
#![no_std]

use soroban_sdk::ContractExecutable;
use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, BytesN, Env};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub admin: Address,
    pub paused: bool,
    pub fee_bps: u32,
}

#[contracttype]
enum Key {
    Config,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    FeeTooHigh = 1,
}

#[contract]
pub struct DemoProtocol;

fn config(env: &Env) -> Config {
    env.storage()
        .instance()
        .get(&Key::Config)
        .expect("set in constructor")
}

fn save(env: &Env, c: &Config) {
    env.storage().instance().set(&Key::Config, c);
}

#[contractimpl]
impl DemoProtocol {
    pub fn __constructor(env: Env, admin: Address) {
        save(
            &env,
            &Config {
                admin,
                paused: false,
                fee_bps: 30,
            },
        );
    }

    pub fn config(env: Env) -> Config {
        config(&env)
    }

    pub fn pause(env: Env) {
        let mut c = config(&env);
        c.admin.require_auth();
        c.paused = true;
        save(&env, &c);
    }

    pub fn unpause(env: Env) {
        let mut c = config(&env);
        c.admin.require_auth();
        c.paused = false;
        save(&env, &c);
    }

    pub fn set_fee(env: Env, fee_bps: u32) -> Result<(), Error> {
        let mut c = config(&env);
        c.admin.require_auth();
        if fee_bps > 1_000 {
            return Err(Error::FeeTooHigh);
        }
        c.fee_bps = fee_bps;
        save(&env, &c);
        Ok(())
    }

    pub fn transfer_admin(env: Env, new_admin: Address) {
        let mut c = config(&env);
        c.admin.require_auth();
        c.admin = new_admin;
        save(&env, &c);
    }

    pub fn upgrade(env: Env, wasm_hash: BytesN<32>) {
        config(&env).admin.require_auth();
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(wasm_hash));
    }
}

#[cfg(test)]
mod test {
    extern crate std;
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn setup() -> (Env, Address, DemoProtocolClient<'static>) {
        let env = Env::default();
        let admin = Address::generate(&env);
        let id = env.register(DemoProtocol, (admin.clone(),));
        let c = DemoProtocolClient::new(&env, &id);
        (env, admin, c)
    }

    #[test]
    fn admin_actions_need_the_admin() {
        let (env, admin, c) = setup();
        env.mock_all_auths();
        c.pause();
        assert_eq!(env.auths()[0].0, admin);
        assert!(c.config().paused);
        c.set_fee(&50);
        assert_eq!(env.auths()[0].0, admin);
        let next = Address::generate(&env);
        c.transfer_admin(&next);
        assert_eq!(env.auths()[0].0, admin);
        assert_eq!(c.config().admin, next);
    }

    #[test]
    #[should_panic]
    fn pause_without_auth_fails() {
        let (_env, _admin, c) = setup();
        c.pause();
    }

    #[test]
    fn fee_is_capped() {
        let (env, _admin, c) = setup();
        env.mock_all_auths();
        assert_eq!(c.try_set_fee(&1_001), Err(Ok(Error::FeeTooHigh)));
        c.set_fee(&1_000);
        assert_eq!(c.config().fee_bps, 1_000);
    }

    #[test]
    fn unpause_undoes_a_pause() {
        let (env, admin, c) = setup();
        env.mock_all_auths();
        c.pause();
        c.unpause();
        assert_eq!(env.auths()[0].0, admin);
        assert!(!c.config().paused);
    }

    #[test]
    fn upgrade_replaces_the_code() {
        let (env, admin, c) = setup();
        env.mock_all_auths();
        // any other contract will do: this one has no `config`
        let other = include_bytes!("../../guard/fixtures/pay.wasm").as_slice();
        c.upgrade(&env.deployer().upload_contract_wasm(other));
        assert_eq!(env.auths()[0].0, admin);
        assert!(c.try_config().is_err());
    }

    #[test]
    fn nothing_changes_without_the_admin() {
        let (env, admin, c) = setup();
        let code = BytesN::from_array(&env, &[7; 32]);
        assert!(c.try_pause().is_err());
        assert!(c.try_unpause().is_err());
        assert!(c.try_set_fee(&50).is_err());
        assert!(c.try_transfer_admin(&Address::generate(&env)).is_err());
        assert!(c.try_upgrade(&code).is_err());
        assert_eq!(c.config().admin, admin);
    }
}
