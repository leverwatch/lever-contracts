//! Mainnet's ledger entries, read over RPC and never written.

use serde_json::{json, Value};
use soroban_env_host::{
    storage::{EntryWithLiveUntil, SnapshotSource},
    HostError,
};
use soroban_sdk::xdr::{
    ContractDataDurability, ContractExecutable, ContractId, Hash, LedgerEntry, LedgerEntryData,
    LedgerEntryExt, LedgerKey, LedgerKeyContractData, Limits, ReadXdr, ScAddress, ScVal, WriteXdr,
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
    sync::{Mutex, RwLock},
    time::Duration,
};

const BATCH: usize = 200;
const TRIES: u32 = 12;
/// A copy looks up to three days ahead, so its entries must live that long.
const AHEAD: u32 = 200_000;

#[derive(Clone)]
struct Stored {
    data: String,
    live_until: Option<u32>,
    modified: u32,
}

/// One reading of mainnet, shared by every copy made from it.
pub struct Mainnet {
    /// Empty when nothing more may be read.
    url: String,
    pub ledger: u32,
    pub protocol: u32,
    entries: RwLock<HashMap<String, Option<Stored>>>,
    /// The last ledger any entry was read at.
    pub read_until: Mutex<u32>,
}

impl Mainnet {
    /// Reads every known key in a few requests, all from one moment: if an entry changed while they
    /// were read, half a trade could be in the copy, so everything is read again.
    pub fn read(url: &str, known: &BTreeSet<String>) -> Result<Self, String> {
        let keys: Vec<String> = known.iter().cloned().collect();
        for _ in 0..TRIES {
            let latest = call(url, "getLatestLedger", json!({}))?;
            let number = |k: &str| latest[k].as_u64().map(|n| n as u32).ok_or("no ledger");
            let main = Self {
                url: url.into(),
                ledger: number("sequence")?,
                protocol: number("protocolVersion")?,
                entries: RwLock::default(),
                read_until: Mutex::new(number("sequence")?),
            };
            for chunk in keys.chunks(BATCH) {
                main.fetch(chunk)?;
            }
            if main.is_one_moment() {
                return Ok(main);
            }
        }
        Err(format!("mainnet changed during each of {TRIES} readings"))
    }

    /// No entry changed after the ledger the reading started at.
    pub fn is_one_moment(&self) -> bool {
        let entries = self.entries.read().unwrap();
        entries
            .values()
            .flatten()
            .all(|e| e.modified <= self.ledger)
    }

    fn fetch(&self, keys: &[String]) -> Result<(), String> {
        let r = call(&self.url, "getLedgerEntries", json!({ "keys": keys }))?;
        let mut entries = self.entries.write().unwrap();
        for k in keys {
            entries.insert(k.clone(), None);
        }
        for e in r["entries"].as_array().into_iter().flatten() {
            let (Some(key), Some(data)) = (e["key"].as_str(), e["xdr"].as_str()) else {
                return Err("an entry has no key or no data".into());
            };
            let number = |k: &str| e[k].as_u64().map(|n| n as u32);
            entries.insert(
                key.into(),
                Some(Stored {
                    data: data.into(),
                    live_until: number("liveUntilLedgerSeq"),
                    modified: number("lastModifiedLedgerSeq").unwrap_or(0),
                }),
            );
        }
        let at = r["latestLedger"].as_u64().unwrap_or(0) as u32;
        let mut until = self.read_until.lock().unwrap();
        *until = (*until).max(at);
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<Stored>, String> {
        if let Some(e) = self.entries.read().unwrap().get(key) {
            return Ok(e.clone());
        }
        if self.url.is_empty() {
            return Ok(None);
        }
        self.fetch(&[key.to_string()])?;
        Ok(self.entries.read().unwrap()[key].clone())
    }

    /// Every key asked for so far, to read together next time.
    pub fn keys(&self) -> BTreeSet<String> {
        self.entries.read().unwrap().keys().cloned().collect()
    }

    /// The hash of the code a contract runs, and the ledger that last changed its instance.
    pub fn code(&self, contract: &str) -> Result<Option<String>, String> {
        let key = instance_key(contract)?;
        let key = key.to_xdr_base64(Limits::none()).map_err(text)?;
        let Some(e) = self.get(&key)? else {
            return Ok(None);
        };
        match LedgerEntryData::from_xdr_base64(&e.data, Limits::none()).map_err(text)? {
            LedgerEntryData::ContractData(d) => match d.val {
                ScVal::ContractInstance(i) => match i.executable {
                    ContractExecutable::Wasm(h) => Ok(Some(hex(&h.0))),
                    _ => Ok(None),
                },
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }
}

/// Mainnet as one copy sees it. `run_as` makes one contract run other code from the start.
pub struct View<'a> {
    pub main: &'a Mainnet,
    pub run_as: Option<(LedgerKey, [u8; 32])>,
    /// A contract that only this copy has, so mainnet is not asked about it.
    pub only_here: RefCell<Option<ScAddress>>,
    /// Why an entry could not be read; the host only says that something went wrong.
    pub failed: RefCell<Option<String>>,
}

impl SnapshotSource for View<'_> {
    fn get(&self, key: &Rc<LedgerKey>) -> Result<Option<EntryWithLiveUntil>, HostError> {
        let failed = |why: String| {
            *self.failed.borrow_mut() = Some(why);
            HostError::from(soroban_env_host::Error::from_type_and_code(
                soroban_sdk::xdr::ScErrorType::Storage,
                soroban_sdk::xdr::ScErrorCode::InternalError,
            ))
        };
        if let LedgerKey::ContractData(d) = key.as_ref() {
            if self.only_here.borrow().as_ref() == Some(&d.contract) {
                return Ok(None);
            }
        }
        let encoded = key
            .to_xdr_base64(Limits::none())
            .map_err(|e| failed(text(e)))?;
        let Some(e) = self.main.get(&encoded).map_err(failed)? else {
            return Ok(None);
        };
        let mut data = LedgerEntryData::from_xdr_base64(&e.data, Limits::none())
            .map_err(|e| failed(text(e)))?;
        let temporary = matches!(&data, LedgerEntryData::ContractData(d) if d.durability == ContractDataDurability::Temporary);
        if temporary && e.live_until.is_some_and(|l| l < self.main.ledger) {
            return Ok(None);
        }
        if let (Some((instance, code)), LedgerEntryData::ContractData(d)) =
            (&self.run_as, &mut data)
        {
            if instance == key.as_ref() {
                if let ScVal::ContractInstance(i) = &mut d.val {
                    i.executable = ContractExecutable::Wasm(Hash(*code));
                }
            }
        }
        // the network restores a stored entry when a call needs it
        let live = e.live_until.map(|l| {
            if temporary {
                l
            } else {
                l.max(self.main.ledger + AHEAD)
            }
        });
        let entry = LedgerEntry {
            last_modified_ledger_seq: e.modified,
            data,
            ext: LedgerEntryExt::V0,
        };
        Ok(Some((Rc::new(entry), live)))
    }
}

pub fn instance_key(contract: &str) -> Result<LedgerKey, String> {
    let id: ContractId = contract.parse().map_err(text)?;
    Ok(LedgerKey::ContractData(LedgerKeyContractData {
        contract: ScAddress::Contract(id),
        key: ScVal::LedgerKeyContractInstance,
        durability: ContractDataDurability::Persistent,
    }))
}

/// A busy server is asked again; an answer that is an error is returned as one.
pub fn call(url: &str, method: &str, params: Value) -> Result<Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let mut last = String::new();
    for i in 0..8u64 {
        match ureq::post(url)
            .timeout(Duration::from_secs(20))
            .send_json(&body)
        {
            Ok(r) => match r.into_json::<Value>() {
                Ok(v) if v.get("result").is_some() => return Ok(v["result"].clone()),
                Ok(v) => return Err(format!("{method}: {}", v["error"])),
                Err(e) => last = e.to_string(),
            },
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(500 * (i + 1)));
    }
    Err(format!("{method}: {last}"))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64 || !s.is_ascii() {
        return Err(format!("{s} is not a hash"));
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(text)?;
    }
    Ok(out)
}

pub fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[cfg(test)]
impl Mainnet {
    /// A ledger made in a test; a key that is not in it does not exist.
    pub fn from_snapshot(env: &soroban_sdk::Env) -> Self {
        let snapshot = env.to_ledger_snapshot();
        let entries = snapshot
            .ledger_entries
            .iter()
            .map(|(key, (entry, live_until))| {
                let stored = Stored {
                    data: entry.data.to_xdr_base64(Limits::none()).unwrap(),
                    live_until: *live_until,
                    modified: entry.last_modified_ledger_seq,
                };
                (key.to_xdr_base64(Limits::none()).unwrap(), Some(stored))
            });
        Self {
            url: String::new(),
            ledger: snapshot.sequence_number,
            protocol: snapshot.protocol_version,
            entries: RwLock::new(entries.collect()),
            read_until: Mutex::new(snapshot.sequence_number),
        }
    }

    /// As if an entry had changed at `ledger`, after the reading started.
    pub fn change_at(&self, ledger: u32) {
        let mut entries = self.entries.write().unwrap();
        entries.values_mut().flatten().next().unwrap().modified = ledger;
    }
}
