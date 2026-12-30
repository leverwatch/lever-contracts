//! What new code changes for the people who use a contract: calls they really made, and the
//! contract's own questions, asked again on a copy of mainnet with the old code and the new code.

use crate::{
    chain::{hex, text, Mainnet},
    copy::Copy,
};
use serde::{Deserialize, Serialize};
use soroban_env_host::xdr::{
    ContractEventBody, HostFunction, InvokeContractArgs, Limits, OperationBody, ReadXdr, ScVal,
    SorobanAuthorizedFunction, SorobanAuthorizedInvocation, TransactionEnvelope, WriteXdr,
};
use soroban_sdk::{testutils::Events, TryFromVal, Val, Vec as List};
use std::panic::{catch_unwind, AssertUnwindSafe};

const EACH: usize = 3;
const CALLS: usize = 15;
const SHOWN: usize = 160;
/// Replacing or setting up the code again says nothing about using the contract.
const SETUP: [&str; 4] = ["upgrade", "migrat", "init", "update_current"];
const MONEY: [&str; 4] = ["transfer", "mint", "burn", "clawback"];

#[derive(Debug, Deserialize)]
pub struct Request {
    pub contract: String,
    /// The code it runs, and the code that was uploaded for it.
    pub from: String,
    pub code: String,
    /// Functions both have; those that need no arguments are asked.
    #[serde(default)]
    pub functions: Vec<String>,
    /// Mainnet transactions that used the contract, latest first.
    #[serde(default)]
    pub transactions: Vec<Used>,
}

#[derive(Debug, Deserialize)]
pub struct Used {
    pub tx: String,
    pub envelope: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// The transaction it was made in; none for a question of our own.
    pub tx: Option<String>,
    pub function: String,
    pub args: Vec<ScVal>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    /// What the call returned, in short; none when it was refused.
    pub value: Option<String>,
    /// SHA-256 of the whole return value.
    pub hash: Option<String>,
    /// Every token movement it caused, in order.
    pub money: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Same,
    /// It returns something else; the same money moves.
    Value,
    /// Other money moves.
    Money,
    /// The new code refuses a call that the old code accepts.
    Refused,
    /// The old code refuses it too, as the ledger is now, so there is nothing to compare.
    Unusable,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tx: Option<String>,
    pub function: String,
    pub change: Change,
    pub before: Answer,
    pub after: Answer,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Effects {
    pub time: u64,
    pub ledgers: [u32; 2],
    pub contract: String,
    pub from: String,
    pub code: String,
    pub items: Vec<Item>,
}

/// The calls to `contract` in one transaction: its own call, or those its signers approved below it.
fn calls_in(envelope: &str, contract: &str) -> Result<Vec<(String, Vec<ScVal>)>, String> {
    let envelope = TransactionEnvelope::from_xdr_base64(envelope, Limits::none()).map_err(text)?;
    let ops = match &envelope {
        TransactionEnvelope::Tx(e) => &e.tx.operations,
        TransactionEnvelope::TxFeeBump(e) => {
            let soroban_env_host::xdr::FeeBumpTransactionInnerTx::Tx(e) = &e.tx.inner_tx;
            &e.tx.operations
        }
        TransactionEnvelope::TxV0(_) => return Ok(Vec::new()),
    };
    let ours = |c: &InvokeContractArgs| {
        (c.contract_address.to_string() == contract).then(|| {
            (
                c.function_name.0.to_utf8_string_lossy(),
                c.args.iter().cloned().collect(),
            )
        })
    };
    fn below<T>(
        i: &SorobanAuthorizedInvocation,
        ours: &impl Fn(&InvokeContractArgs) -> Option<T>,
        out: &mut Vec<T>,
    ) {
        if let SorobanAuthorizedFunction::ContractFn(c) = &i.function {
            if let Some(c) = ours(c) {
                out.push(c);
                return;
            }
        }
        i.sub_invocations.iter().for_each(|s| below(s, ours, out));
    }
    let mut out = Vec::new();
    for op in ops.iter() {
        let OperationBody::InvokeHostFunction(f) = &op.body else {
            continue;
        };
        match &f.host_function {
            HostFunction::InvokeContract(c) if ours(c).is_some() => out.extend(ours(c)),
            _ => f
                .auth
                .iter()
                .for_each(|a| below(&a.root_invocation, &ours, &mut out)),
        }
    }
    Ok(out)
}

/// What to ask: a few real calls of each function, then every question without arguments.
pub fn calls(r: &Request) -> Vec<Call> {
    let setup = |f: &str| SETUP.iter().any(|s| f.to_lowercase().contains(s));
    let mut out: Vec<Call> = Vec::new();
    for t in &r.transactions {
        for (function, args) in calls_in(&t.envelope, &r.contract).unwrap_or_default() {
            let same = out.iter().filter(|c| c.function == function);
            let known = same.clone().any(|c| c.args == args);
            if out.len() < CALLS && !known && !setup(&function) && same.count() < EACH {
                out.push(Call {
                    tx: Some(t.tx.clone()),
                    function,
                    args,
                });
            }
        }
    }
    let asks = r.functions.iter().filter(|f| !setup(f));
    out.extend(asks.map(|f| Call {
        tx: None,
        function: f.clone(),
        args: Vec::new(),
    }));
    out
}

pub fn compare(before: &Answer, after: &Answer) -> Change {
    match (&before.hash, &after.hash) {
        (None, _) => Change::Unusable,
        (_, None) => Change::Refused,
        _ if before.money != after.money => Change::Money,
        (a, b) if a != b => Change::Value,
        _ => Change::Same,
    }
}

fn answer(copy: &Copy, contract: &str, call: &Call) -> Answer {
    let refused = Answer {
        value: None,
        hash: None,
        money: Vec::new(),
    };
    let env = &copy.env;
    let mut args: List<Val> = List::new(env);
    for a in &call.args {
        match Val::try_from_val(env, a) {
            Ok(v) => args.push_back(v),
            Err(_) => return refused,
        }
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if call.function.len() > 32 || !call.function.chars().all(word) {
        return refused;
    }
    let to = copy.address(contract);
    let Some(value) = copy.call::<Val>(&to, &call.function, args) else {
        return refused;
    };
    // the events are of this call only
    let events = env.events().all();
    let money = events.events().iter().filter_map(|e| {
        let ContractEventBody::V0(body) = &e.body;
        let ScVal::Symbol(kind) = body.topics.first()? else {
            return None;
        };
        let kind = kind.0.to_utf8_string_lossy();
        if !MONEY.contains(&kind.as_str()) {
            return None;
        }
        let token = e.contract_id.as_ref().map(ToString::to_string)?;
        let rest: Vec<String> = body.topics.iter().skip(1).map(show).collect();
        Some(format!(
            "{kind} {} {} of {token}",
            rest.join(" "),
            show(&body.data)
        ))
    });
    let money = money.collect();
    let Ok(value) = ScVal::try_from_val(env, &value) else {
        return refused;
    };
    let whole = value.to_xdr(Limits::none()).unwrap_or_default();
    Answer {
        value: Some(short(&show(&value))),
        hash: Some(crate::round::sha256(&whole)),
        money,
    }
}

pub fn run(main: &'static Mainnet, r: &Request, now: u64) -> Result<Vec<Item>, String> {
    let mut out = Vec::new();
    for call in calls(r) {
        let ask = |code: &str| -> Result<Answer, String> {
            let copy = Copy::new(main, now, now, Some((&r.contract, code)))?;
            let a = catch_unwind(AssertUnwindSafe(|| answer(&copy, &r.contract, &call)))
                .map_err(|_| format!("{} stopped the copy", call.function))?;
            copy.complete()?;
            Ok(a)
        };
        let before = ask(&r.from)?;
        // a function that needs arguments refuses a call without any; it was never a question
        if call.tx.is_none() && before.hash.is_none() {
            continue;
        }
        let after = ask(&r.code)?;
        out.push(Item {
            change: compare(&before, &after),
            tx: call.tx,
            function: call.function,
            before,
            after,
        });
    }
    Ok(out)
}

fn short(s: &str) -> String {
    match s.char_indices().nth(SHOWN) {
        Some((i, _)) => format!("{}...", &s[..i]),
        None => s.into(),
    }
}

/// A value in words a reader can compare.
pub fn show(v: &ScVal) -> String {
    let list = |x: Vec<String>| x.join(", ");
    match v {
        ScVal::Bool(b) => b.to_string(),
        ScVal::Void => "nothing".into(),
        ScVal::U32(x) => x.to_string(),
        ScVal::I32(x) => x.to_string(),
        ScVal::U64(x) => x.to_string(),
        ScVal::I64(x) => x.to_string(),
        ScVal::Timepoint(x) => x.0.to_string(),
        ScVal::Duration(x) => x.0.to_string(),
        ScVal::U128(x) => (((x.hi as u128) << 64) | x.lo as u128).to_string(),
        ScVal::I128(x) => (((x.hi as i128) << 64) | x.lo as i128).to_string(),
        ScVal::Bytes(b) => hex(&b.0),
        ScVal::String(s) => format!("\"{}\"", s.0.to_utf8_string_lossy()),
        ScVal::Symbol(s) => s.0.to_utf8_string_lossy(),
        ScVal::Address(a) => a.to_string(),
        ScVal::Vec(Some(x)) => format!("[{}]", list(x.iter().map(show).collect())),
        ScVal::Map(Some(m)) => {
            let each = m
                .iter()
                .map(|e| format!("{}: {}", show(&e.key), show(&e.val)));
            format!("{{{}}}", list(each.collect()))
        }
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy::tests::{ledger, T};
    use soroban_env_host::xdr::{
        Hash, HostFunction, Int128Parts, InvokeHostFunctionOp, Memo, MuxedAccount, Operation,
        Preconditions, ScAddress, ScSymbol, SequenceNumber, SorobanAddressCredentials,
        SorobanAuthorizationEntry, SorobanCredentials, Transaction, TransactionExt,
        TransactionV1Envelope, Uint256,
    };

    const OTHER: &str = "CBDZQDWPP5GIDULOOEBPPNL5DFOV6GDDFHLR27VTQWGXU4SY25KMB6YJ";

    fn invoke(contract: &str, function: &str, args: Vec<ScVal>) -> InvokeContractArgs {
        InvokeContractArgs {
            contract_address: contract.parse().unwrap(),
            function_name: ScSymbol(function.try_into().unwrap()),
            args: args.try_into().unwrap(),
        }
    }

    /// A transaction that calls `top`, whose signer approved `below` under it.
    fn envelope(top: InvokeContractArgs, below: Vec<InvokeContractArgs>) -> String {
        let leaf = |c| SorobanAuthorizedInvocation {
            function: SorobanAuthorizedFunction::ContractFn(c),
            sub_invocations: Default::default(),
        };
        let auth = SorobanAuthorizationEntry {
            credentials: SorobanCredentials::Address(SorobanAddressCredentials {
                address: ScAddress::Contract(Hash([1; 32]).into()),
                nonce: 0,
                signature_expiration_ledger: 0,
                signature: ScVal::Void,
            }),
            root_invocation: SorobanAuthorizedInvocation {
                function: SorobanAuthorizedFunction::ContractFn(top.clone()),
                sub_invocations: below
                    .into_iter()
                    .map(leaf)
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap(),
            },
        };
        let op = Operation {
            source_account: None,
            body: OperationBody::InvokeHostFunction(InvokeHostFunctionOp {
                host_function: HostFunction::InvokeContract(top),
                auth: vec![auth].try_into().unwrap(),
            }),
        };
        let tx = Transaction {
            source_account: MuxedAccount::Ed25519(Uint256([0; 32])),
            fee: 0,
            seq_num: SequenceNumber(0),
            cond: Preconditions::None,
            memo: Memo::None,
            operations: vec![op].try_into().unwrap(),
            ext: TransactionExt::V0,
        };
        let v1 = TransactionV1Envelope {
            tx,
            signatures: Default::default(),
        };
        TransactionEnvelope::Tx(v1)
            .to_xdr_base64(Limits::none())
            .unwrap()
    }

    fn request(contract: &str, envelopes: Vec<String>, functions: &[&str]) -> Request {
        let transactions = envelopes.into_iter().enumerate();
        Request {
            contract: contract.into(),
            from: String::new(),
            code: String::new(),
            functions: functions.iter().map(|f| f.to_string()).collect(),
            transactions: transactions
                .map(|(i, envelope)| Used {
                    tx: i.to_string(),
                    envelope,
                })
                .collect(),
        }
    }

    #[test]
    fn real_calls_are_found_alone_and_below_another_contract() {
        let ours = invoke(OTHER, "swap", vec![ScVal::U32(1)]);
        let router: String = ScAddress::Contract(Hash([9; 32]).into()).to_string();
        let through = envelope(
            invoke(&router, "route", vec![]),
            vec![ours.clone(), invoke(&router, "x", vec![])],
        );
        for e in [envelope(ours.clone(), vec![]), through] {
            let got = calls_in(&e, OTHER).unwrap();
            assert_eq!(got, [("swap".to_string(), vec![ScVal::U32(1)])]);
        }
        let elsewhere = envelope(invoke(&router, "route", vec![]), vec![]);
        assert!(calls_in(&elsewhere, OTHER).unwrap().is_empty());
        assert!(calls_in("not a transaction", OTHER).is_err());
    }

    #[test]
    fn a_few_calls_of_each_function_are_kept_and_never_an_upgrade() {
        let one = |f: &str, n: u32| envelope(invoke(OTHER, f, vec![ScVal::U32(n)]), vec![]);
        let mut all: Vec<String> = (0..5).map(|n| one("swap", n)).collect();
        all.insert(1, one("swap", 0));
        all.push(one("upgrade", 1));
        all.push("damaged".into());
        all.push(one("claim", 1));
        let got = calls(&request(OTHER, all, &["fee", "migrate_v2", "initialize"]));
        let got: Vec<_> = got
            .iter()
            .map(|c| (c.function.as_str(), c.tx.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                ("swap", Some("0")),
                ("swap", Some("2")),
                ("swap", Some("3")),
                ("claim", Some("8")),
                ("fee", None)
            ]
        );
    }

    #[test]
    fn code_that_keeps_the_money_is_seen_and_the_same_code_is_not() {
        let (main, [pool, user, _, swapped]) = ledger();
        let amount = ScVal::I128(Int128Parts { hi: 0, lo: 1_000 });
        let withdraw = invoke(
            &pool,
            "withdraw",
            vec![ScVal::Address(user.parse().unwrap()), amount],
        );
        let running = main.code(&pool).unwrap().unwrap();
        let mut r = request(
            &pool,
            vec![envelope(withdraw, vec![])],
            &["withdraw", "no_such_question"],
        );
        (r.from, r.code) = (running.clone(), running.clone());
        let same = run(main, &r, T).unwrap();
        // "withdraw" without arguments and a function that does not exist are not questions
        assert_eq!(same.len(), 1);
        assert_eq!(same[0].change, Change::Same);
        assert_eq!(same[0].before.money.len(), 1);
        assert!(same[0].before.money[0].contains(&user));
        r.code = swapped;
        let bad = run(main, &r, T).unwrap();
        assert_ne!(bad[0].before.money, bad[0].after.money);
        assert!(matches!(bad[0].change, Change::Money | Change::Refused));
    }

    #[test]
    fn what_changed_is_named() {
        let a = |hash: Option<&str>, money: &[&str]| Answer {
            value: hash.map(Into::into),
            hash: hash.map(Into::into),
            money: money.iter().map(|m| m.to_string()).collect(),
        };
        let was = a(Some("1"), &["transfer"]);
        assert_eq!(compare(&was, &was), Change::Same);
        assert_eq!(compare(&was, &a(Some("2"), &["transfer"])), Change::Value);
        assert_eq!(compare(&was, &a(Some("1"), &[])), Change::Money);
        assert_eq!(compare(&was, &a(None, &[])), Change::Refused);
        assert_eq!(compare(&a(None, &[]), &was), Change::Unusable);
    }

    #[test]
    fn values_are_shown_in_words() {
        let n = |lo| ScVal::I128(Int128Parts { hi: 0, lo });
        let list = ScVal::Vec(Some(vec![n(5), ScVal::Bool(true)].try_into().unwrap()));
        assert_eq!(show(&list), "[5, true]");
        assert_eq!(
            show(&ScVal::I128(Int128Parts {
                hi: -1,
                lo: u64::MAX
            })),
            "-1"
        );
        assert_eq!(short(&"x".repeat(200)).len(), SHOWN + 3);
    }
}
