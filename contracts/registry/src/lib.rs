//! On-chain record of Lever snapshots.
//!
//! Anyone can publish the hash of a power-map snapshot they produced, signed
//! by their own address, so a reader can tell who stands behind which data
//! and check the off-chain report against the hash. Protocols can also
//! declare the hash of their own powers manifest, signed by an address that
//! (readers check) holds a role in the contract. The registry has no admin and
//! no upgrade function: nobody can edit or remove what someone else published.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN, Env,
    String, Symbol,
};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    /// Ledger the snapshot's data was read at, as the publisher states it.
    pub data_ledger: u32,
    /// Ledger this record was written at.
    pub published_ledger: u32,
    /// SHA-256 of the published report file.
    pub report_hash: BytesN<32>,
    /// Where the report can be fetched.
    pub uri: String,
}

/// A powers manifest that `signer` vouches for as describing `contract`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Declaration {
    /// SHA-256 of the manifest file.
    pub manifest_hash: BytesN<32>,
    pub uri: String,
    pub declared_ledger: u32,
}

#[contracttype]
enum Key {
    Snapshot(Address, Symbol),
    Manifest(Address, Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    /// The stated data ledger is later than the ledger the record is written at.
    DataFromTheFuture = 1,
}

#[contractevent(topics = ["snapshot"], data_format = "vec")]
pub struct SnapshotPublished {
    #[topic]
    pub publisher: Address,
    #[topic]
    pub subject: Symbol,
    pub data_ledger: u32,
    pub report_hash: BytesN<32>,
}

#[contractevent(topics = ["manifest"], data_format = "vec")]
pub struct ManifestDeclared {
    #[topic]
    pub contract: Address,
    #[topic]
    pub signer: Address,
    pub manifest_hash: BytesN<32>,
}

// a year of ledgers at about 5 s each; records should outlive the hackathon by far
const KEEP_LEDGERS: u32 = 6_307_200;

#[contract]
pub struct Registry;

#[contractimpl]
impl Registry {
    /// Records `report_hash` as `publisher`'s latest snapshot for `subject`
    /// (a protocol or contract label). Replaces that publisher's previous
    /// record for the subject; other publishers' records are untouched.
    pub fn publish(
        env: Env,
        publisher: Address,
        subject: Symbol,
        data_ledger: u32,
        report_hash: BytesN<32>,
        uri: String,
    ) -> Result<(), Error> {
        publisher.require_auth();
        let now = env.ledger().sequence();
        if data_ledger > now {
            return Err(Error::DataFromTheFuture);
        }
        let key = Key::Snapshot(publisher.clone(), subject.clone());
        let snap = Snapshot {
            data_ledger,
            published_ledger: now,
            report_hash: report_hash.clone(),
            uri,
        };
        env.storage().persistent().set(&key, &snap);
        env.storage()
            .persistent()
            .extend_ttl(&key, KEEP_LEDGERS, KEEP_LEDGERS);
        SnapshotPublished {
            publisher,
            subject,
            data_ledger,
            report_hash,
        }
        .publish(&env);
        Ok(())
    }

    /// Records that `signer` vouches for the manifest at `uri` as describing
    /// `contract`. The registry cannot tell whether `signer` holds any power
    /// over `contract`; readers check that against the contract's own storage
    /// (Lever does), so a declaration from a stranger carries no weight.
    pub fn declare_manifest(
        env: Env,
        signer: Address,
        contract: Address,
        manifest_hash: BytesN<32>,
        uri: String,
    ) {
        signer.require_auth();
        let key = Key::Manifest(contract.clone(), signer.clone());
        let d = Declaration {
            manifest_hash: manifest_hash.clone(),
            uri,
            declared_ledger: env.ledger().sequence(),
        };
        env.storage().persistent().set(&key, &d);
        env.storage()
            .persistent()
            .extend_ttl(&key, KEEP_LEDGERS, KEEP_LEDGERS);
        ManifestDeclared {
            contract,
            signer,
            manifest_hash,
        }
        .publish(&env);
    }

    pub fn manifest(env: Env, contract: Address, signer: Address) -> Option<Declaration> {
        env.storage()
            .persistent()
            .get(&Key::Manifest(contract, signer))
    }

    pub fn snapshot(env: Env, publisher: Address, subject: Symbol) -> Option<Snapshot> {
        env.storage()
            .persistent()
            .get(&Key::Snapshot(publisher, subject))
    }
}

#[cfg(test)]
mod test;
