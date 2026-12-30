//! A copy of mainnet in memory, where a contract's waiting code can be put in place.

use crate::chain::{hex, instance_key, unhex, Mainnet, View};
use lever_exit::{Amount, Error as ExitError, Exit, ExitClient, Order};
use serde::{Deserialize, Serialize};
use soroban_env_host::storage::SnapshotSource;
use soroban_sdk::{
    testutils::{Address as _, EnvTestConfig, LedgerInfo, SnapshotSourceInput},
    token::TokenClient,
    vec, Address, BytesN, Env, Executable, IntoVal, String as Text, Symbol, TryFromVal, Val,
    Vec as List,
};
use std::rc::Rc;

/// SHA-256 of "Public Global Stellar Network ; September 2015".
const MAINNET: &str = "7ac33997544e3175d266bd022439b22cdb16508c01163f26e5cb2a3e1045a979";
const CLOSE_SECONDS: u64 = 5;

/// What a pool answers. Amounts are in the smallest unit of each token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answers {
    /// The pool's own quote for the swap.
    pub swap: Option<String>,
    /// The quote for the same swap the other way round.
    pub back: Option<String>,
    /// What the depositor's withdrawal pays, one amount for each token.
    pub withdraw: Option<Vec<String>>,
    /// The version the code reports.
    pub version: Option<u32>,
}

/// What to ask a pool. It stays the same from the first forecast to the comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub tokens: Vec<String>,
    pub symbols: Vec<String>,
    pub decimals: Vec<u32>,
    /// How much of the first token to swap, and of the second for the way back.
    pub amounts: [String; 2],
    pub depositor: Option<Depositor>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Depositor {
    pub account: String,
    pub shares: String,
}

pub struct Copy {
    pub env: Env,
    source: Rc<View<'static>>,
}

impl Copy {
    /// `run_as` makes one contract run other code; `time` is what the copy's clock shows.
    pub fn new(
        main: &'static Mainnet,
        time: u64,
        now: u64,
        run_as: Option<(&str, &str)>,
    ) -> Result<Self, String> {
        let run_as = match run_as {
            Some((c, code)) => Some((instance_key(c)?, unhex(code)?)),
            None => None,
        };
        let source = Rc::new(View {
            main,
            run_as,
            only_here: None.into(),
            failed: None.into(),
        });
        let later = (time.saturating_sub(now) / CLOSE_SECONDS) as u32;
        let info = LedgerInfo {
            protocol_version: main.protocol,
            sequence_number: main.ledger + later,
            timestamp: time,
            network_id: unhex(MAINNET)?,
            base_reserve: 5_000_000,
            min_temp_entry_ttl: 17_280,
            min_persistent_entry_ttl: 2_073_600,
            max_entry_ttl: 3_110_400,
        };
        let mut env = Env::from_ledger_snapshot(SnapshotSourceInput {
            source: source.clone() as Rc<dyn SnapshotSource>,
            ledger_info: Some(info),
            snapshot: None,
        });
        env.set_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        // nobody's key is here, so every approval a call asks for counts as given
        env.mock_all_auths_allowing_non_root_auth();
        env.cost_estimate().budget().reset_unlimited();
        Ok(Self { env, source })
    }

    /// An answer means nothing if an entry it needed could not be read.
    pub fn complete(&self) -> Result<(), String> {
        self.source.failed.borrow().clone().map_or(Ok(()), Err)
    }

    pub fn address(&self, id: &str) -> Address {
        Address::from_string(&Text::from_str(&self.env, id))
    }

    pub fn call<T: TryFromVal<Env, Val>>(
        &self,
        to: &Address,
        name: &str,
        args: List<Val>,
    ) -> Option<T> {
        self.env
            .try_invoke_contract::<T, soroban_sdk::Error>(to, &Symbol::new(&self.env, name), args)
            .ok()?
            .ok()
    }

    fn holds(&self, token: &Address, who: &Address) -> i128 {
        TokenClient::new(&self.env, token).balance(who)
    }

    pub fn code(&self, contract: &Address) -> Option<String> {
        match contract.executable()? {
            Executable::Wasm(h) => Some(hex(&h.to_array())),
            _ => None,
        }
    }

    /// Puts the waiting code in place through the contract's own upgrade call.
    pub fn upgrade(&self, contract: &Address, admin: &str) -> Option<String> {
        let args = vec![&self.env, self.address(admin).into_val(&self.env)];
        self.call::<Val>(contract, "apply_upgrade", args)?;
        self.code(contract)
    }

    pub fn reserves(&self, pool: &Address) -> Option<Vec<String>> {
        let r: List<u128> = self.call(pool, "get_reserves", vec![&self.env])?;
        Some(r.iter().map(|x| x.to_string()).collect())
    }

    /// The first question for a pool: a small swap, and the withdrawal of a real depositor, if one
    /// of `accounts` still holds a share. An empty pool has nothing to answer.
    pub fn question(&self, pool: &Address, accounts: &[String]) -> Option<Question> {
        let none = || vec![&self.env];
        let tokens: List<Address> = self.call(pool, "get_tokens", none())?;
        let reserves: List<u128> = self.call(pool, "get_reserves", none())?;
        if reserves.iter().all(|r| r == 0) {
            return None;
        }
        let decimals: Vec<u32> = tokens
            .iter()
            .map(|t| self.call(&t, "decimals", none()))
            .collect::<Option<_>>()?;
        let symbols = tokens
            .iter()
            .map(|t| {
                self.call::<Text>(&t, "symbol", none())
                    .map(|s| s.to_string())
            })
            .collect::<Option<_>>()?;
        let amount = |i: u32| small(reserves.get(i).unwrap_or(0), decimals[i as usize]);
        let share: Option<Address> = self.call(pool, "share_id", none());
        let depositor = share.and_then(|share| {
            accounts.iter().find_map(|a| {
                let shares = self.holds(&share, &self.address(a));
                (shares > 0).then(|| Depositor {
                    account: a.clone(),
                    shares: shares.to_string(),
                })
            })
        });
        Some(Question {
            amounts: [amount(0), amount(1)],
            tokens: tokens.iter().map(|t| t.to_string().to_string()).collect(),
            symbols,
            decimals,
            depositor,
        })
    }

    /// Asks the pool. The withdrawal is last, because it changes the copy.
    pub fn ask(&self, pool: &Address, q: &Question) -> Answers {
        let quote = |from: u32, to: u32, amount: &str| -> Option<String> {
            let amount: u128 = amount.parse().ok().filter(|a| *a > 0)?;
            let args = vec![
                &self.env,
                from.into_val(&self.env),
                to.into_val(&self.env),
                amount.into_val(&self.env),
            ];
            self.call::<u128>(pool, "estimate_swap", args)
                .map(|x| x.to_string())
        };
        let least: Vec<u128> = q.tokens.iter().map(|_| 0).collect();
        Answers {
            swap: quote(0, 1, &q.amounts[0]),
            back: quote(1, 0, &q.amounts[1]),
            version: self.call(pool, "version", vec![&self.env]),
            withdraw: q.depositor.as_ref().and_then(|d| {
                let args = self.withdrawal(d, &least)?;
                let paid: List<u128> = self.call(pool, "withdraw", args)?;
                Some(paid.iter().map(|x| x.to_string()).collect())
            }),
        }
    }

    fn withdrawal(&self, d: &Depositor, least: &[u128]) -> Option<List<Val>> {
        let shares: u128 = d.shares.parse().ok()?;
        let least: List<u128> = List::from_iter(&self.env, least.iter().copied());
        Some(vec![
            &self.env,
            self.address(&d.account).into_val(&self.env),
            shares.into_val(&self.env),
            least.into_val(&self.env),
        ])
    }

    /// Runs the depositor's withdrawal as a Lever Exit order: refused before an alarm, then sent by
    /// a stranger. Returns what the depositor gained, before the tip, and the tip.
    pub fn exit(
        &self,
        pool: &Address,
        q: &Question,
        paid: &[String],
        waiting: &str,
    ) -> Result<ExitRun, String> {
        let env = &self.env;
        let d = q.depositor.as_ref().ok_or("no depositor")?;
        let paid: Vec<i128> = paid
            .iter()
            .map(|x| x.parse())
            .collect::<Result<_, _>>()
            .map_err(|_| "a payment too large")?;
        let least: Vec<u128> = paid.iter().map(|x| (*x / 100 * 99) as u128).collect();
        let tokens: Vec<Address> = q.tokens.iter().map(|t| self.address(t)).collect();
        // the tip comes out of the first token the withdrawal pays: a thousandth of it
        let tipped = paid
            .iter()
            .position(|x| *x >= 1000)
            .ok_or("too little to tip")?;
        let tip = Amount {
            token: tokens[tipped].clone(),
            amount: paid[tipped] / 1000,
        };
        // both are contract addresses, which hold a classic asset without a trustline
        let [sender, watcher] = [(); 2].map(|_| Address::generate(env));
        let user = self.address(&d.account);
        let exit = env.register(Exit, ());
        *self.source.only_here.borrow_mut() = Some((&exit).into());
        let exit = ExitClient::new(env, &exit);
        let order = Order {
            user: user.clone(),
            pool: pool.clone(),
            code: BytesN::from_array(env, &unhex(&self.code(pool).ok_or("no code")?)?),
            function: Symbol::new(env, "withdraw"),
            args: self.withdrawal(d, &least).ok_or("shares")?,
            least: List::from_iter(
                env,
                tokens.iter().zip(&least).map(|(t, l)| Amount {
                    token: t.clone(),
                    amount: *l as i128,
                }),
            ),
            watchers: vec![env, watcher.clone()],
            settings: vec![env],
            tip,
            until: env.ledger().sequence() + 100_000,
        };
        let refused =
            |e: ExitError| matches!(exit.try_run(&order, &sender), Err(Ok(got)) if got == e);
        if !refused(ExitError::NoAlarm) {
            return Err("the order was not refused before an alarm".into());
        }
        exit.raise(&watcher, pool, &BytesN::from_array(env, &unhex(waiting)?));
        let had: Vec<i128> = tokens.iter().map(|t| self.holds(t, &user)).collect();
        if exit.try_run(&order, &sender).is_err() {
            return Err("the order was refused after the alarm".into());
        }
        let tip = self.holds(&order.tip.token, &sender);
        let paid = tokens.iter().zip(&had).enumerate();
        let paid = paid.map(|(i, (t, had))| {
            (self.holds(t, &user) - had + if i == tipped { tip } else { 0 }).to_string()
        });
        Ok(ExitRun {
            paid: paid.collect(),
            tip: tip.to_string(),
            tip_in: q.symbols[tipped].clone(),
        })
    }
}

/// What the depositor gained through Lever Exit, before the tip, and what the sender earned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExitRun {
    pub paid: Vec<String>,
    pub tip: String,
    pub tip_in: String,
}

/// Ten whole tokens, or a hundredth of what the pool holds if that is less.
pub fn small(reserve: u128, decimals: u32) -> String {
    10u128
        .pow(decimals.min(30))
        .saturating_mul(10)
        .min(reserve / 100)
        .to_string()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use soroban_sdk::{testutils::Ledger, token::StellarAssetClient, vec};

    const POOL: &[u8] = include_bytes!("../../contracts/exit/fixtures/pool.wasm");
    const SWAPPED: &[u8] = include_bytes!("../../contracts/exit/fixtures/pool-swapped.wasm");
    pub const T: u64 = 1_800_000_000;

    /// Our own savings pool, holding 1,000 of one user, on a ledger of its own.
    pub fn ledger() -> (&'static Mainnet, [String; 4]) {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_timestamp(T);
        env.ledger().set_sequence_number(1_000);
        let [admin, user] = [(); 2].map(|_| Address::generate(&env));
        let token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();
        StellarAssetClient::new(&env, &token).mint(&user, &1_000);
        let pool = env.register(POOL, (admin.clone(), token.clone(), 60u64));
        let swapped = env.deployer().upload_contract_wasm(SWAPPED);
        let args = vec![&env, user.into_val(&env), 1_000i128.into_val(&env)];
        env.invoke_contract::<Val>(&pool, &Symbol::new(&env, "deposit"), args);
        let main = Box::leak(Box::new(Mainnet::from_snapshot(&env)));
        let ids = [&pool, &user, &token].map(|a| a.to_string().to_string());
        let [pool, user, token] = ids;
        (main, [pool, user, token, hex(&swapped.to_array())])
    }

    fn withdrawn(c: &Copy, pool: &str, user: &str, token: &str) -> i128 {
        let (pool, user, token) = (c.address(pool), c.address(user), c.address(token));
        let args = vec![&c.env, user.into_val(&c.env), 1_000i128.into_val(&c.env)];
        c.call::<Val>(&pool, "withdraw", args);
        c.holds(&token, &user)
    }

    #[test]
    fn a_copy_can_run_other_code_and_never_changes_what_it_was_made_from() {
        let (main, [pool, user, token, swapped]) = ledger();
        let bad = Copy::new(main, T, T, Some((&pool, &swapped))).unwrap();
        assert_eq!(bad.code(&bad.address(&pool)), Some(swapped));
        assert_eq!(withdrawn(&bad, &pool, &user, &token), 0);
        // the next copy starts from the same ledger, with the money still in the pool
        let good = Copy::new(main, T, T, None).unwrap();
        assert_eq!(withdrawn(&good, &pool, &user, &token), 1_000);
    }

    #[test]
    fn a_later_copy_has_a_later_clock_and_ledger() {
        let (main, _) = ledger();
        let c = Copy::new(main, T + 600, T, None).unwrap();
        assert_eq!(c.env.ledger().timestamp(), T + 600);
        assert_eq!(c.env.ledger().sequence(), 1_120);
    }

    #[test]
    fn a_contract_that_is_not_a_pool_is_not_asked() {
        let (main, [pool, ..]) = ledger();
        let c = Copy::new(main, T, T, None).unwrap();
        assert!(c.question(&c.address(&pool), &[]).is_none());
        assert_eq!(c.upgrade(&c.address(&pool), &pool), None);
    }

    #[test]
    fn the_swap_is_ten_tokens_or_a_hundredth_of_a_small_pool() {
        assert_eq!(small(1_000_000_000_000, 7), "100000000");
        assert_eq!(small(5_000, 7), "50");
        assert_eq!(
            small(u128::MAX, 200),
            (u128::MAX / 100).min(10u128.pow(31)).to_string()
        );
    }

    #[test]
    fn an_answer_is_dropped_when_an_entry_could_not_be_read() {
        let (main, _) = ledger();
        let c = Copy::new(main, T, T, None).unwrap();
        assert_eq!(c.complete(), Ok(()));
        *c.source.failed.borrow_mut() = Some("busy".into());
        assert_eq!(c.complete(), Err("busy".into()));
    }

    #[test]
    fn a_reading_that_a_trade_ran_through_is_noticed() {
        let (main, _) = ledger();
        assert!(main.is_one_moment());
        main.change_at(main.ledger);
        assert!(main.is_one_moment());
        main.change_at(main.ledger + 1);
        assert!(!main.is_one_moment());
    }
}
