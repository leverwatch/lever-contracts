extern crate std;

use soroban_sdk::testutils::{Address as _, AuthorizedFunction, Events, Ledger};
use soroban_sdk::{symbol_short, Address, BytesN, Env, String};

use crate::{Declaration, Registry, RegistryClient, Snapshot};

fn setup() -> (Env, RegistryClient<'static>) {
    let env = Env::default();
    env.ledger().set_sequence_number(1_000);
    let id = env.register(Registry, ());
    let client = RegistryClient::new(&env, &id);
    (env, client)
}

#[test]
fn publish_records_and_requires_the_publishers_auth() {
    let (env, c) = setup();
    env.mock_all_auths();
    let who = Address::generate(&env);
    let hash = BytesN::from_array(&env, &[7; 32]);
    let uri = String::from_str(&env, "https://example.org/report.json");
    c.publish(&who, &symbol_short!("blend"), &990, &hash, &uri);

    let auths = env.auths();
    assert_eq!(auths.len(), 1);
    assert_eq!(auths[0].0, who);
    let AuthorizedFunction::Contract((_, name, args)) = &auths[0].1.function else {
        panic!()
    };
    assert_eq!(name, &soroban_sdk::Symbol::new(&env, "publish"));
    assert_eq!(args.len(), 5);

    assert_eq!(
        c.snapshot(&who, &symbol_short!("blend")),
        Some(Snapshot {
            data_ledger: 990,
            published_ledger: 1_000,
            report_hash: hash,
            uri
        })
    );
}

#[test]
#[should_panic]
fn publish_without_auth_fails() {
    let (env, c) = setup();
    let who = Address::generate(&env);
    c.publish(
        &who,
        &symbol_short!("blend"),
        &990,
        &BytesN::from_array(&env, &[1; 32]),
        &String::from_str(&env, "x"),
    );
}

#[test]
fn publishers_do_not_overwrite_each_other() {
    let (env, c) = setup();
    env.mock_all_auths();
    let (a, b) = (Address::generate(&env), Address::generate(&env));
    let s = symbol_short!("soroswap");
    c.publish(
        &a,
        &s,
        &1,
        &BytesN::from_array(&env, &[1; 32]),
        &String::from_str(&env, "a"),
    );
    c.publish(
        &b,
        &s,
        &2,
        &BytesN::from_array(&env, &[2; 32]),
        &String::from_str(&env, "b"),
    );
    c.publish(
        &a,
        &s,
        &3,
        &BytesN::from_array(&env, &[3; 32]),
        &String::from_str(&env, "a2"),
    );
    assert_eq!(c.snapshot(&a, &s).unwrap().data_ledger, 3);
    assert_eq!(c.snapshot(&b, &s).unwrap().data_ledger, 2);
    assert_eq!(c.snapshot(&a, &symbol_short!("other")), None);
}

#[test]
fn data_ledger_may_come_from_another_network() {
    // mainnet ledgers run far ahead of testnet ones; a snapshot of mainnet data anchored on testnet must be accepted
    let (env, c) = setup();
    env.mock_all_auths();
    let who = Address::generate(&env);
    c.publish(
        &who,
        &symbol_short!("x"),
        &66_100_000,
        &BytesN::from_array(&env, &[0; 32]),
        &String::from_str(&env, "x"),
    );
    assert_eq!(
        c.snapshot(&who, &symbol_short!("x")).unwrap().data_ledger,
        66_100_000
    );
}

#[test]
fn publish_emits_an_event_with_publisher_and_subject() {
    let (env, c) = setup();
    env.mock_all_auths();
    let who = Address::generate(&env);
    c.publish(
        &who,
        &symbol_short!("aqua"),
        &5,
        &BytesN::from_array(&env, &[9; 32]),
        &String::from_str(&env, "u"),
    );
    let events = env.events().all().filter_by_contract(&c.address);
    assert_eq!(events.events().len(), 1);
    use soroban_sdk::xdr::{ContractEventBody, ScAddress, ScSymbol, ScVal};
    let ContractEventBody::V0(body) = &events.events()[0].body;
    let topics: std::vec::Vec<ScVal> = body.topics.iter().cloned().collect();
    assert_eq!(topics.len(), 3);
    assert_eq!(
        topics[0],
        ScVal::Symbol(ScSymbol("snapshot".try_into().unwrap()))
    );
    assert_eq!(topics[1], ScVal::Address(ScAddress::from(&who)));
    assert_eq!(
        topics[2],
        ScVal::Symbol(ScSymbol("aqua".try_into().unwrap()))
    );
}

#[test]
fn manifest_declarations_need_the_signers_auth_and_stay_per_signer() {
    let (env, c) = setup();
    env.mock_all_auths();
    let pool = Address::generate(&env);
    let (admin, stranger) = (Address::generate(&env), Address::generate(&env));
    let h1 = BytesN::from_array(&env, &[1; 32]);
    let uri = String::from_str(&env, "https://example.org/manifest.json");
    c.declare_manifest(&admin, &pool, &h1, &uri);
    assert_eq!(env.auths()[0].0, admin);

    c.declare_manifest(&stranger, &pool, &BytesN::from_array(&env, &[2; 32]), &uri);
    assert_eq!(
        c.manifest(&pool, &admin),
        Some(Declaration {
            manifest_hash: h1,
            uri: uri.clone(),
            declared_ledger: 1_000
        })
    );
    // the stranger's declaration sits beside the admin's, never over it
    assert_eq!(
        c.manifest(&pool, &stranger).unwrap().manifest_hash,
        BytesN::from_array(&env, &[2; 32])
    );

    env.ledger().set_sequence_number(1_010);
    let h3 = BytesN::from_array(&env, &[3; 32]);
    c.declare_manifest(&admin, &pool, &h3, &uri);
    let d = c.manifest(&pool, &admin).unwrap();
    assert_eq!((d.manifest_hash, d.declared_ledger), (h3, 1_010));
}

#[test]
#[should_panic]
fn manifest_declaration_without_auth_fails() {
    let (env, c) = setup();
    let (pool, admin) = (Address::generate(&env), Address::generate(&env));
    c.declare_manifest(
        &admin,
        &pool,
        &BytesN::from_array(&env, &[1; 32]),
        &String::from_str(&env, "x"),
    );
}

#[test]
fn manifest_event_names_contract_and_signer() {
    use soroban_sdk::xdr::{ContractEventBody, ScAddress, ScSymbol, ScVal};
    let (env, c) = setup();
    env.mock_all_auths();
    let (pool, admin) = (Address::generate(&env), Address::generate(&env));
    c.declare_manifest(
        &admin,
        &pool,
        &BytesN::from_array(&env, &[4; 32]),
        &String::from_str(&env, "u"),
    );
    let events = env.events().all().filter_by_contract(&c.address);
    let ContractEventBody::V0(body) = &events.events()[0].body;
    let topics: std::vec::Vec<ScVal> = body.topics.iter().cloned().collect();
    assert_eq!(
        topics[0],
        ScVal::Symbol(ScSymbol("manifest".try_into().unwrap()))
    );
    assert_eq!(topics[1], ScVal::Address(ScAddress::from(&pool)));
    assert_eq!(topics[2], ScVal::Address(ScAddress::from(&admin)));
}
