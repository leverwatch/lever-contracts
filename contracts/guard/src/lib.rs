//! Runs a call only while every contract it relies on still has the code you checked.
//!
//! The code hashes are arguments of a call the user signs, so nobody who submits it later can
//! drop or change them. The guard has no admin, no upgrade function and no storage.
//!
//! It must never hold anything. It is the direct caller of the target, so a contract treats a
//! call through it as approved by the guard's own address: tokens sent here belong to anyone.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, Address, BytesN, Env, Executable, Symbol,
    Val, Vec,
};

/// A contract and the hash of the code it ran when it was checked.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub contract: Address,
    pub code: BytesN<32>,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    /// A pinned contract does not run the code it was pinned to.
    CodeChanged = 1,
    /// The contract to call is not pinned, and it is not a Stellar asset, whose code is fixed.
    TargetNotPinned = 2,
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
        unchanged(&pins)?;
        let out = env.invoke_contract(&target, &function, args);
        // a contract can also be replaced from inside the call
        unchanged(&pins)?;
        Ok(out)
    }

    /// The pinned contracts that no longer run the code they were pinned to.
    pub fn changed(env: Env, pins: Vec<Pin>) -> Vec<Address> {
        let mut out = Vec::new(&env);
        for p in pins.iter().filter(|p| !p.holds()) {
            out.push_back(p.contract);
        }
        out
    }
}

impl Pin {
    /// The host follows a shared executable to the code it points to now.
    fn holds(&self) -> bool {
        self.contract.executable() == Some(Executable::Wasm(self.code.clone()))
    }
}

fn unchanged(pins: &Vec<Pin>) -> Result<(), Error> {
    if pins.iter().all(|p| p.holds()) {
        Ok(())
    } else {
        Err(Error::CodeChanged)
    }
}

#[cfg(test)]
mod test;
