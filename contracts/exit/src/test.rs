extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, AuthorizedFunction, Ledger, MockAuth, MockAuthInvoke},
    token::StellarAssetClient,
};

// contracts/exit-demo, built as it is and with the `swapped` feature; CI rebuilds and compares both
const POOL: &[u8] = include_bytes!("../fixtures/pool.wasm");
const SWAPPED: &[u8] = include_bytes!("../fixtures/pool-swapped.wasm");
const WAIT: u64 = 3 * 86_400;
/// In ledgers of 5 seconds.
const DAYS_14: u32 = 241_920;

struct Setup {
    env: Env,
    exit: ExitClient<'static>,
    token: Address,
    pool: Address,
    admin: Address,
    user: Address,
    sender: Address,
    watchers: [Address; 3],
    swapped: BytesN<32>,
}

/// A user with 1,000 saved in the pool and 10 at hand.
fn setup() -> Setup {
    let env = Env::default();
    env.mock_all_auths_allowing_non_root_auth();
    env.ledger().set_sequence_number(1_000);
    let [admin, user, sender] = [(); 3].map(|_| Address::generate(&env));
    let watchers = [(); 3].map(|_| Address::generate(&env));
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&user, &1_010);
    let pool = env.register(POOL, (admin.clone(), token.clone(), WAIT));
    let exit = ExitClient::new(&env, &env.register(Exit, ()));
    let swapped = env.deployer().upload_contract_wasm(SWAPPED);
    let s = Setup {
        env,
        exit,
        token,
        pool,
        admin,
        user,
        sender,
        watchers,
        swapped,
    };
    s.pool("deposit", vec![&s.env, s.user.to_val(), s.v(1_000i128)]);
    s
}

impl Setup {
    fn v<T: IntoVal<Env, Val>>(&self, value: T) -> Val {
        value.into_val(&self.env)
    }
    fn f(&self, name: &str) -> Symbol {
        Symbol::new(&self.env, name)
    }
    fn pool(&self, name: &str, args: Vec<Val>) -> Val {
        self.env.invoke_contract(&self.pool, &self.f(name), args)
    }
    fn holds(&self, who: &Address) -> i128 {
        TokenClient::new(&self.env, &self.token).balance(who)
    }
    fn amount(&self, amount: i128) -> Amount {
        Amount {
            token: self.token.clone(),
            amount,
        }
    }
    /// Withdraw all 1,000, for a tip of 5, on the word of any of the three watchers.
    fn order(&self) -> Order {
        let env = &self.env;
        Order {
            user: self.user.clone(),
            pool: self.pool.clone(),
            code: code_of(&self.pool).unwrap(),
            function: self.f("withdraw"),
            args: vec![env, self.user.to_val(), self.v(1_000i128)],
            least: vec![env, self.amount(1_000)],
            watchers: Vec::from_array(env, self.watchers.clone()),
            settings: vec![
                env,
                Setting {
                    read: self.f("get_emergency_mode"),
                    args: vec![env],
                    value: vec![env, self.v(false)],
                },
            ],
            tip: self.amount(5),
            until: env.ledger().sequence() + 100_000,
        }
    }
    fn schedule(&self) {
        self.pool("commit_upgrade", vec![&self.env, self.swapped.to_val()]);
    }
    fn raise(&self, watcher: &Address) {
        self.exit.raise(watcher, &self.pool, &self.swapped);
    }
    fn refused(&self, order: &Order) -> Error {
        let before = (self.holds(&self.user), self.holds(&self.sender));
        let error = self.exit.try_run(order, &self.sender).unwrap_err().unwrap();
        assert_eq!(
            before,
            (self.holds(&self.user), self.holds(&self.sender)),
            "a refused order moved money"
        );
        error
    }
    /// The user got everything but the tip, the sender got the tip, the contract kept nothing.
    fn out(&self, order: &Order) {
        self.exit.run(order, &self.sender);
        let held =
            [&self.user, &self.sender, &self.pool, &self.exit.address].map(|a| self.holds(a));
        assert_eq!(held, [1_005, 5, 0, 0]);
    }
}

#[test]
fn any_one_of_three_watchers_is_enough() {
    for i in 0..3 {
        let s = setup();
        let order = s.order();
        assert_eq!(s.refused(&order), Error::NoAlarm);
        s.schedule();
        s.raise(&s.watchers[i]);
        s.out(&order);
    }
}

#[test]
fn an_alarm_from_anyone_else_counts_for_nothing() {
    let s = setup();
    s.schedule();
    s.raise(&s.sender);
    s.raise(&s.admin);
    assert_eq!(s.refused(&s.order()), Error::NoAlarm);
}

#[test]
fn an_alarm_about_another_pool_counts_for_nothing() {
    let s = setup();
    let other = s
        .env
        .register(POOL, (s.admin.clone(), s.token.clone(), WAIT));
    s.exit.raise(&s.watchers[0], &other, &s.swapped);
    assert_eq!(s.refused(&s.order()), Error::NoAlarm);
}

#[test]
fn a_changed_setting_needs_no_watcher() {
    let s = setup();
    let order = s.order();
    s.pool("set_emergency_mode", vec![&s.env, s.v(true)]);
    s.out(&order);
}

#[test]
fn a_setting_that_cannot_be_read_proves_nothing() {
    let s = setup();
    let mut order = s.order();
    let mut setting = order.settings.get_unchecked(0);
    setting.read = s.f("no_such_function");
    order.settings = vec![&s.env, setting];
    assert_eq!(s.refused(&order), Error::NoAlarm);
}

#[test]
fn once_the_new_code_is_live_the_order_is_refused() {
    let s = setup();
    let order = s.order();
    s.schedule();
    s.raise(&s.watchers[0]);
    s.env.ledger().with_mut(|l| l.timestamp += WAIT);
    s.pool("apply_upgrade", vec![&s.env]);
    assert_eq!(s.refused(&order), Error::CodeChanged);
    // what a withdrawal does now, sent without this contract
    let had = s.holds(&s.admin);
    s.pool("withdraw", order.args);
    assert_eq!((s.holds(&s.user), s.holds(&s.admin) - had), (10, 1_000));
}

#[test]
fn an_alarm_does_not_outlive_the_code_it_was_about() {
    let s = setup();
    s.schedule();
    s.raise(&s.watchers[0]);
    assert!(s.exit.alarm(&s.watchers[0], &s.pool).is_some());
    s.env.ledger().with_mut(|l| l.timestamp += WAIT);
    s.pool("apply_upgrade", vec![&s.env]);
    assert_eq!(s.exit.alarm(&s.watchers[0], &s.pool), None);
    // an order signed for the new code starts without an alarm
    let mut order = s.order();
    order.settings = vec![&s.env];
    assert_eq!(s.refused(&order), Error::NoAlarm);
}

#[test]
fn a_watcher_can_take_its_alarm_back() {
    let s = setup();
    s.schedule();
    s.raise(&s.watchers[1]);
    s.exit.clear(&s.watchers[1], &s.pool);
    assert_eq!(s.refused(&s.order()), Error::NoAlarm);
}

#[test]
fn an_alarm_ends_by_itself() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let started = s.env.ledger().sequence();
    s.env.ledger().set_sequence_number(started + DAYS_14 - 1);
    assert!(s.exit.alarm(&s.watchers[0], &s.pool).is_some());
    s.env.ledger().set_sequence_number(started + DAYS_14 + 1);
    assert_eq!(s.exit.alarm(&s.watchers[0], &s.pool), None);
}

#[test]
fn an_alarm_must_name_code_the_pool_does_not_run() {
    let s = setup();
    let running = code_of(&s.pool).unwrap();
    let w = &s.watchers[0];
    let nothing = Err(Ok(Error::NothingWaiting));
    assert_eq!(s.exit.try_raise(w, &s.pool, &running), nothing);
    // a Stellar asset runs no Wasm that could be replaced
    assert_eq!(s.exit.try_raise(w, &s.token, &s.swapped), nothing);
}

#[test]
fn the_owner_gets_the_least_they_asked_for_or_nothing_happens() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let mut order = s.order();
    order.least = vec![&s.env, s.amount(1_001)];
    assert_eq!(s.refused(&order), Error::TooLittle);
    order.least = vec![&s.env, s.amount(1_000), s.amount(1_001)];
    assert_eq!(s.refused(&order), Error::TooLittle);
    assert_eq!(s.holds(&s.pool), 1_000);
}

#[test]
fn an_order_without_a_least_amount_or_with_a_negative_tip_is_refused() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let mut order = s.order();
    order.least = vec![&s.env];
    assert_eq!(s.refused(&order), Error::BadOrder);
    let mut order = s.order();
    order.tip.amount = -1;
    assert_eq!(s.refused(&order), Error::BadOrder);
}

#[test]
fn a_tip_the_owner_cannot_pay_undoes_the_withdrawal() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let mut order = s.order();
    order.tip.amount = 1_011;
    assert!(s.exit.try_run(&order, &s.sender).is_err());
    assert_eq!((s.holds(&s.user), s.holds(&s.pool)), (10, 1_000));
}

#[test]
fn no_tip_is_fine() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let mut order = s.order();
    order.tip.amount = 0;
    s.exit.run(&order, &s.sender);
    // the owner signed the withdrawal alone, so not even a payment of nothing may be asked for
    let (who, asked) = s.env.auths().first().unwrap().clone();
    assert_eq!((who, asked.sub_invocations.len()), (s.user.clone(), 1));
    assert_eq!((s.holds(&s.user), s.holds(&s.sender)), (1_010, 0));
}

#[test]
fn an_order_ends_when_it_says() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let mut order = s.order();
    order.until = s.env.ledger().sequence();
    s.env.ledger().with_mut(|l| l.sequence_number += 1);
    assert_eq!(s.refused(&order), Error::Expired);
    order.until += 1;
    s.out(&order);
}

#[test]
fn a_cancelled_order_is_refused_and_others_are_not() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let order = s.order();
    s.exit.cancel(&order);
    assert_eq!(s.refused(&order), Error::Cancelled);
    let mut other = s.order();
    other.until += 1;
    assert_ne!(s.exit.id(&order), s.exit.id(&other));
    s.out(&other);
}

#[test]
fn the_owner_signs_the_order_and_not_the_sender() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let order = s.order();
    s.exit.run(&order, &s.sender);
    let auths = s.env.auths();
    assert_eq!(auths.len(), 1, "only the owner signs");
    let (who, call) = &auths[0];
    assert_eq!(who, &s.user);
    let signed = vec![&s.env, order.clone().into_val(&s.env)];
    assert_eq!(
        call.function,
        AuthorizedFunction::Contract((s.exit.address.clone(), s.f("run"), signed))
    );
    // under it: the withdrawal, and the tip to this contract
    let calls: std::vec::Vec<_> = call
        .sub_invocations
        .iter()
        .map(|c| match &c.function {
            AuthorizedFunction::Contract((id, name, _)) => (id.clone(), name.clone()),
            _ => panic!("only contract calls are signed"),
        })
        .collect();
    assert_eq!(
        calls,
        [
            (s.pool.clone(), s.f("withdraw")),
            (s.token.clone(), s.f("transfer"))
        ]
    );
}

#[test]
fn a_signature_for_one_order_does_not_send_another() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let signed = s.order();
    let mut other = s.order();
    other.tip.amount = 10;
    let args = vec![&s.env, signed.into_val(&s.env)];
    let invoke = MockAuthInvoke {
        contract: &s.exit.address,
        fn_name: "run",
        args,
        sub_invokes: &[],
    };
    s.env.mock_auths(&[MockAuth {
        address: &s.user,
        invoke: &invoke,
    }]);
    assert!(s.exit.try_run(&other, &s.sender).is_err());
    assert_eq!(s.holds(&s.pool), 1_000);
}

#[test]
fn only_the_watcher_raises_and_clears_and_only_the_owner_cancels_and_leaves() {
    let s = setup();
    s.raise(&s.watchers[0]);
    let order = s.order();
    s.env.mock_auths(&[]);
    assert!(s
        .exit
        .try_raise(&s.watchers[1], &s.pool, &s.swapped)
        .is_err());
    assert!(s.exit.try_clear(&s.watchers[0], &s.pool).is_err());
    assert!(s.exit.try_cancel(&order).is_err());
    assert!(s.exit.try_leave(&order, &Bytes::new(&s.env)).is_err());
    assert!(s.exit.try_run(&order, &s.sender).is_err());
}

#[test]
fn an_order_left_on_chain_can_be_found_and_sent_until_it_ends() {
    let s = setup();
    let order = s.order();
    let approval = Bytes::from_array(&s.env, &[7; 600]);
    assert_eq!(s.exit.count(&s.pool), 0);
    assert_eq!(s.exit.leave(&order, &approval), 0);
    assert_eq!(s.exit.leave(&order, &approval), 1);
    assert_eq!(s.exit.count(&s.pool), 2);
    let left = s.exit.left(&s.pool, &1).unwrap();
    assert_eq!(left.approval, approval);
    assert_eq!(s.exit.id(&left.order), s.exit.id(&order));
    s.raise(&s.watchers[2]);
    s.out(&left.order);
    assert!(s.exit.left(&s.pool, &2).is_none());
    s.env.ledger().set_sequence_number(order.until);
    assert!(s.exit.left(&s.pool, &0).is_some());
    assert_eq!(s.exit.leave(&order, &approval), 2);
    s.env.ledger().set_sequence_number(order.until + 1);
    assert!(s.exit.left(&s.pool, &0).is_none());
    assert_eq!(s.exit.try_leave(&order, &approval), Err(Ok(Error::Expired)));
}

#[test]
fn an_approval_too_long_to_store_is_refused() {
    let s = setup();
    let mut long = Bytes::from_slice(&s.env, &[0; MAX_APPROVAL as usize]);
    assert_eq!(s.exit.leave(&s.order(), &long), 0);
    long.push_back(0);
    assert_eq!(
        s.exit.try_leave(&s.order(), &long),
        Err(Ok(Error::BadOrder))
    );
}
