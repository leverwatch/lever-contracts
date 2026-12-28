//! Runs a call only while every contract it relies on still has the code and settings you checked.
//!
//! The pins are arguments of a call the user signs, so nobody who submits it later can drop or
//! change them. The guard has no admin, no upgrade function and no storage.
//!
//! It must never hold anything. It is the direct caller of the target, so a contract treats a
//! call through it as approved by the guard's own address: tokens sent here belong to anyone.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, vec, Address, BytesN, Env, Executable,
    Symbol, Val, Vec,
};

/// A contract, the hash of the code it ran when it was checked, and the settings that must hold.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Pin {
    pub contract: Address,
    pub code: BytesN<32>,
    pub settings: Vec<Setting>,
}

/// What one of the contract's own read functions returned when it was checked, such as its fee.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Setting {
    pub read: Symbol,
    pub args: Vec<Val>,
    /// Holds one value; the SDK cannot keep a value of any type in a field by itself.
    pub value: Vec<Val>,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    /// A pinned contract does not run the code it was pinned to.
    CodeChanged = 1,
    /// The contract to call is not pinned, and it is not a Stellar asset, whose code is fixed.
    TargetNotPinned = 2,
    /// A pinned contract runs the pinned code, but one of its pinned settings reads differently.
    SettingChanged = 3,
}

#[contract]
pub struct Guard;

#[contractimpl]
impl Guard {
    /// Calls `function` on `target` as `user` would, or refuses and undoes everything.
    pub fn call(
        env: Env,
        user: Address,
        pins: Vec<Pin>,
        target: Address,
        function: Symbol,
        args: Vec<Val>,
    ) -> Result<Val, Error> {
        user.require_auth();
        let pinned = pins.iter().any(|p| p.contract == target);
        if !pinned && target.executable() != Some(Executable::StellarAsset) {
            return Err(Error::TargetNotPinned);
        }
        unchanged(&env, &pins)?;
        let out = env.invoke_contract(&target, &function, args);
        // code and settings can also be changed from inside the call
        unchanged(&env, &pins)?;
        Ok(out)
    }

    /// The pinned contracts whose code or pinned settings are no longer what was checked.
    pub fn changed(env: Env, pins: Vec<Pin>) -> Vec<Address> {
        let mut out = Vec::new(&env);
        for p in pins
            .iter()
            .filter(|p| !p.code_holds() || !p.settings_hold(&env))
        {
            out.push_back(p.contract);
        }
        out
    }
}

impl Pin {
    /// The host follows a shared executable to the code it points to now.
    fn code_holds(&self) -> bool {
        self.contract.executable() == Some(Executable::Wasm(self.code.clone()))
    }

    /// Only asked once the code holds: replaced code could answer anything.
    fn settings_hold(&self, env: &Env) -> bool {
        self.settings.iter().all(|s| {
            let now = env.try_invoke_contract::<Val, soroban_sdk::Error>(
                &self.contract,
                &s.read,
                s.args.clone(),
            );
            matches!(now, Ok(Ok(v)) if vec![env, v] == s.value)
        })
    }
}

fn unchanged(env: &Env, pins: &Vec<Pin>) -> Result<(), Error> {
    if !pins.iter().all(|p| p.code_holds()) {
        return Err(Error::CodeChanged);
    }
    if !pins.iter().all(|p| p.settings_hold(env)) {
        return Err(Error::SettingChanged);
    }
    Ok(())
}

#[cfg(test)]
mod test;
