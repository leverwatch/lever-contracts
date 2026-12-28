extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    IntoVal,
};

// contracts/guard-demo, built as it is and with the `swapped` feature; CI rebuilds and compares both
const PAY: &[u8] = include_bytes!("../fixtures/pay.wasm");
const SWAPPED: &[u8] = include_bytes!("../fixtures/pay-swapped.wasm");

struct Setup {
    env: Env,
    guard: GuardClient<'static>,
    token: Address,
    pay: Address,
    admin: Address,
    user: Address,
    shop: Address,
}

fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths_allowing_non_root_auth();
    let [admin, user, shop] = [(); 3].map(|_| Address::generate(&env));
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&user, &1_000);
    let pay = env.register(PAY, (admin.clone(),));
    let guard = GuardClient::new(&env, &env.register(Guard, ()));
    Setup {
        env,
        guard,
        token,
        pay,
        admin,
        user,
        shop,
    }
}

impl Setup {
    fn pin(&self, contract: &Address) -> Pin {
        let Some(Executable::Wasm(code)) = contract.executable() else {
            panic!("no wasm")
        };
        Pin {
            contract: contract.clone(),
            code,
            settings: vec![&self.env],
        }
    }
    /// The payment contract, held to the fee it charges now.
    fn pin_fee(&self) -> Pin {
        let mut pin = self.pin(&self.pay);
        let (read, args) = (self.f("fee"), vec![&self.env]);
        let now: Val = self.env.invoke_contract(&self.pay, &read, args.clone());
        let value = vec![&self.env, now];
        pin.settings.push_back(Setting { read, args, value });
        pin
    }
    fn set_fee(&self, bps: u32) {
        let args = (bps,).into_val(&self.env);
        self.env
            .invoke_contract::<()>(&self.pay, &self.f("set_fee"), args);
    }
    fn pay_args(&self) -> Vec<Val> {
        let (from, to, token) = (&self.user, &self.shop, &self.token);
        (from, to, token, 100i128).into_val(&self.env)
    }
    fn swap(&self, contract: &Address) {
        let code = self.env.deployer().upload_contract_wasm(SWAPPED);
        self.env
            .invoke_contract::<()>(contract, &self.f("upgrade"), (code,).into_val(&self.env));
    }
    fn f(&self, name: &str) -> Symbol {
        Symbol::new(&self.env, name)
    }
    fn balance(&self, of: &Address) -> i128 {
        TokenClient::new(&self.env, &self.token).balance(of)
    }
    fn guarded(&self, pins: &Vec<Pin>) -> Result<(), Option<Error>> {
        let (f, args) = (self.f("pay"), self.pay_args());
        outcome(self.guard.try_call(&self.user, pins, &self.pay, &f, &args))
    }
    /// Signs one guarded payment with exactly these pins, as a wallet would.
    fn sign(&self, pins: &Vec<Pin>) {
        let pay = self.pay_args();
        let moved = (&self.user, &self.pay, 100i128).into_val(&self.env);
        let args = (&self.user, pins, &self.pay, self.f("pay"), pay.clone());
        self.env.mock_auths(&[MockAuth {
            address: &self.user,
            invoke: &MockAuthInvoke {
                contract: &self.guard.address,
                fn_name: "call",
                args: args.into_val(&self.env),
                sub_invokes: &[MockAuthInvoke {
                    contract: &self.pay,
                    fn_name: "pay",
                    args: pay,
                    sub_invokes: &[MockAuthInvoke {
                        contract: &self.token,
                        fn_name: "transfer",
                        args: moved,
                        sub_invokes: &[],
                    }],
                }],
            },
        }]);
    }
}

type Tried<T, C> = Result<Result<T, C>, Result<Error, soroban_sdk::InvokeError>>;

/// Err(Some) is the guard's own refusal, Err(None) any other failure.
fn outcome<T, C>(r: Tried<T, C>) -> Result<(), Option<Error>> {
    match r {
        Ok(_) => Ok(()),
        Err(e) => Err(e.ok()),
    }
}

#[test]
fn unchanged_code_goes_through_in_full() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    s.sign(&pins);
    assert_eq!(s.guarded(&pins), Ok(()));
    assert_eq!((s.balance(&s.user), s.balance(&s.shop)), (900, 100));
}

#[test]
fn swapped_code_is_refused_and_no_money_moves() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    s.swap(&s.pay);
    s.sign(&pins);
    assert_eq!(s.guarded(&pins), Err(Some(Error::CodeChanged)));
    assert_eq!((s.balance(&s.user), s.balance(&s.shop)), (1_000, 0));
}

#[test]
fn swapped_code_never_runs() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    s.swap(&s.pay);
    // more than the user has: if the new code ran, its failure would show instead
    let args = (&s.user, &s.shop, &s.token, 5_000i128).into_val(&s.env);
    let r = s.guard.try_call(&s.user, &pins, &s.pay, &s.f("pay"), &args);
    assert_eq!(outcome(r), Err(Some(Error::CodeChanged)));
}

#[test]
fn without_the_guard_the_swapped_code_takes_its_cut() {
    let s = setup();
    s.swap(&s.pay);
    s.env
        .invoke_contract::<()>(&s.pay, &s.f("pay"), s.pay_args());
    assert_eq!((s.balance(&s.shop), s.balance(&s.admin)), (10, 90));
}

#[test]
fn any_pinned_contract_can_stop_the_call() {
    let s = setup();
    let other = s.env.register(PAY, (s.admin.clone(),));
    let pins = vec![&s.env, s.pin(&s.pay), s.pin(&other)];
    s.swap(&other);
    assert_eq!(s.guarded(&pins), Err(Some(Error::CodeChanged)));
    assert_eq!(s.balance(&s.shop), 0);
}

#[test]
fn the_target_must_be_pinned() {
    let s = setup();
    let other = s.env.register(PAY, (s.admin.clone(),));
    let refused = Err(Some(Error::TargetNotPinned));
    assert_eq!(s.guarded(&vec![&s.env]), refused);
    assert_eq!(s.guarded(&vec![&s.env, s.pin(&other)]), refused);
}

#[test]
fn a_stellar_asset_needs_no_pin() {
    let s = setup();
    let args = (&s.user, &s.shop, 100i128).into_val(&s.env);
    s.guard
        .call(&s.user, &vec![&s.env], &s.token, &s.f("transfer"), &args);
    assert_eq!(s.balance(&s.shop), 100);
}

#[test]
fn the_user_must_sign() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    s.env.mock_auths(&[]);
    assert_eq!(s.guarded(&pins), Err(None));
    assert_eq!(s.balance(&s.shop), 0);
}

#[test]
fn a_signature_covers_its_own_pins_only() {
    let s = setup();
    let signed = vec![&s.env, s.pin(&s.pay)];
    s.swap(&s.pay);
    let swapped = vec![&s.env, s.pin(&s.pay)];
    s.sign(&signed);
    // whoever submits it cannot pin the new code instead
    assert_eq!(s.guarded(&swapped), Err(None));
    assert_eq!(s.balance(&s.shop), 0);
}

#[test]
fn code_replaced_during_the_call_is_put_back() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    let code = s.env.deployer().upload_contract_wasm(SWAPPED);
    let args = (code,).into_val(&s.env);
    let r = s
        .guard
        .try_call(&s.admin, &pins, &s.pay, &s.f("upgrade"), &args);
    assert_eq!(outcome(r), Err(Some(Error::CodeChanged)));
    assert_eq!(s.guard.changed(&pins), vec![&s.env]);
}

#[test]
fn an_address_without_a_contract_never_matches() {
    let s = setup();
    let mut missing = s.pin(&s.pay);
    missing.contract = Address::generate(&s.env);
    let pins = vec![&s.env, s.pin(&s.pay), missing.clone()];
    assert_eq!(s.guarded(&pins), Err(Some(Error::CodeChanged)));
    assert_eq!(s.guard.changed(&pins), vec![&s.env, missing.contract]);
}

#[test]
fn changed_names_only_the_replaced_contracts() {
    let s = setup();
    let other = s.env.register(PAY, (s.admin.clone(),));
    let pins = vec![&s.env, s.pin(&s.pay), s.pin(&other)];
    assert_eq!(s.guard.changed(&pins), vec![&s.env]);
    s.swap(&other);
    assert_eq!(s.guard.changed(&pins), vec![&s.env, other]);
}

#[test]
fn a_failing_call_fails_through_the_guard() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    let args = (&s.user, &s.shop, &s.token, 5_000i128).into_val(&s.env);
    let r = s.guard.try_call(&s.user, &pins, &s.pay, &s.f("pay"), &args);
    assert!(outcome(r).is_err());
    assert_eq!(s.balance(&s.user), 1_000);
}

#[test]
fn an_unchanged_fee_goes_through() {
    let s = setup();
    s.set_fee(1_000);
    let pins = vec![&s.env, s.pin_fee()];
    s.sign(&pins);
    assert_eq!(s.guarded(&pins), Ok(()));
    assert_eq!((s.balance(&s.shop), s.balance(&s.admin)), (90, 10));
}

#[test]
fn a_raised_fee_is_refused_and_no_money_moves() {
    let s = setup();
    let pins = vec![&s.env, s.pin_fee()];
    s.set_fee(9_000);
    s.sign(&pins);
    assert_eq!(s.guarded(&pins), Err(Some(Error::SettingChanged)));
    assert_eq!((s.balance(&s.user), s.balance(&s.shop)), (1_000, 0));
}

#[test]
fn pinning_code_alone_lets_a_raised_fee_through() {
    let s = setup();
    let pins = vec![&s.env, s.pin(&s.pay)];
    s.set_fee(9_000);
    assert_eq!(s.guarded(&pins), Ok(()));
    assert_eq!((s.balance(&s.shop), s.balance(&s.admin)), (10, 90));
}

#[test]
fn replaced_code_is_never_asked_for_its_settings() {
    let s = setup();
    // the swapped code still answers that the fee is 0
    let pins = vec![&s.env, s.pin_fee()];
    s.swap(&s.pay);
    assert_eq!(s.guarded(&pins), Err(Some(Error::CodeChanged)));
}

#[test]
fn a_setting_changed_during_the_call_is_put_back() {
    let s = setup();
    let pins = vec![&s.env, s.pin_fee()];
    let args = (9_000u32,).into_val(&s.env);
    let r = s
        .guard
        .try_call(&s.admin, &pins, &s.pay, &s.f("set_fee"), &args);
    assert_eq!(outcome(r), Err(Some(Error::SettingChanged)));
    assert_eq!(s.guard.changed(&pins), vec![&s.env]);
}

#[test]
fn a_signature_covers_its_settings() {
    let s = setup();
    let signed = vec![&s.env, s.pin_fee()];
    s.set_fee(9_000);
    s.env.mock_auths(&[]);
    s.sign(&signed);
    // whoever submits it can neither drop the setting nor pin the new fee
    for other in [s.pin(&s.pay), s.pin_fee()] {
        assert_eq!(s.guarded(&vec![&s.env, other]), Err(None));
    }
    assert_eq!(s.balance(&s.shop), 0);
}

#[test]
fn a_setting_that_cannot_be_read_counts_as_changed() {
    let s = setup();
    let mut pin = s.pin_fee();
    let mut fee = pin.settings.get_unchecked(0);
    fee.read = s.f("no_such_function");
    pin.settings.push_back(fee);
    let pins = vec![&s.env, pin];
    assert_eq!(s.guarded(&pins), Err(Some(Error::SettingChanged)));
    assert_eq!(s.guard.changed(&pins), vec![&s.env, s.pay]);
}

#[contract]
struct Limits;

#[contractimpl]
impl Limits {
    pub fn limit(env: Env, of: Address) -> Option<i128> {
        env.storage().instance().get(&of)
    }
    pub fn set(env: Env, of: Address, limit: i128) {
        env.storage().instance().set(&of, &limit);
    }
}

#[test]
fn a_setting_is_read_with_its_own_arguments() {
    let s = setup();
    let id = s.env.register(Limits, ());
    let limits = LimitsClient::new(&s.env, &id);
    limits.set(&s.user, &50);
    let mut pin = s.pin(&id);
    pin.settings.push_back(Setting {
        read: s.f("limit"),
        args: (&s.user,).into_val(&s.env),
        value: (50i128,).into_val(&s.env),
    });
    let pins = vec![&s.env, s.pin(&s.pay), pin];
    limits.set(&s.shop, &1);
    assert_eq!(s.guard.changed(&pins), vec![&s.env]);
    limits.set(&s.user, &51);
    assert_eq!(s.guard.changed(&pins), vec![&s.env, id]);
    assert_eq!(s.guarded(&pins), Err(Some(Error::SettingChanged)));
}
