//! Sends a withdrawal you signed in advance, once new code is waiting for the pool it leaves.
//!
//! You sign one order: this pool, while it still runs this code, this withdrawal, at least this
//! much back. It can be sent by anyone, and only after an alarm: a watcher you named reported
//! waiting code, or one of the pool's own settings no longer reads as it did when you signed.
//! Whoever sends it is paid the tip you signed for, in the same transaction.
//!
//! The contract has no admin and no upgrade function. It must never hold anything: the tip passes
//! through within one call, and tokens sent here belong to anyone.
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token::TokenClient, vec,
    xdr::ToXdr, Address, Bytes, BytesN, Env, Executable, IntoVal, Symbol, Val, Vec,
};

/// An alarm lasts about 14 days, unless its watcher clears or renews it.
const ALARM_LEDGERS: u32 = 14 * 17_280;
/// Room for a signed approval of an order with a long list of arguments.
const MAX_APPROVAL: u32 = 4_096;

/// What one signature allows. Every field is signed, so nobody can change one later.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Order {
    pub user: Address,
    pub pool: Address,
    /// The code the pool must still run when the withdrawal is made.
    pub code: BytesN<32>,
    pub function: Symbol,
    pub args: Vec<Val>,
    /// What `user` must have gained when the withdrawal is done, before the tip.
    pub least: Vec<Amount>,
    /// Any one of them can raise the alarm.
    pub watchers: Vec<Address>,
    /// The pool's own read functions, with what they returned when the order was signed. If one
    /// answers differently, no watcher is needed.
    pub settings: Vec<Setting>,
    pub tip: Amount,
    /// The last ledger in which the order can be sent.
    pub until: u32,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct Amount {
    pub token: Address,
    pub amount: i128,
}

/// What one of the pool's own read functions returned when the order was signed.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Setting {
    pub read: Symbol,
    pub args: Vec<Val>,
    /// Holds one value; the SDK cannot keep a value of any type in a field by itself.
    pub value: Vec<Val>,
}

/// A watcher's report that `pool`, running `running`, has `waiting` scheduled.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Alarm {
    pub running: BytesN<32>,
    pub waiting: BytesN<32>,
    pub ledger: u32,
}

/// An order left on chain for anyone to send, with the approval its owner signed.
#[contracttype]
#[derive(Clone, Debug)]
pub struct Left {
    pub order: Order,
    pub approval: Bytes,
}

#[contracttype]
enum Key {
    Alarm(Address, Address),
    Cancelled(BytesN<32>),
    Count(Address),
    Left(Address, u32),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    /// The pool no longer runs the code the owner trusted, so its withdrawal could do anything.
    CodeChanged = 1,
    /// No watcher named in the order raised an alarm, and no setting changed.
    NoAlarm = 2,
    Expired = 3,
    Cancelled = 4,
    /// The owner would get less than the order asks for.
    TooLittle = 5,
    /// The code reported as waiting is the code the pool runs, or the pool is not a Wasm contract.
    NothingWaiting = 6,
    /// The order names no least amount, its tip is negative, or its approval is too long to store.
    BadOrder = 7,
}

#[contractevent]
#[derive(Clone, Debug)]
pub struct Raised {
    #[topic]
    pub pool: Address,
    #[topic]
    pub watcher: Address,
    pub waiting: BytesN<32>,
}

#[contractevent]
#[derive(Clone, Debug)]
pub struct Exited {
    #[topic]
    pub pool: Address,
    #[topic]
    pub user: Address,
    pub sender: Address,
}

#[contract]
pub struct Exit;

#[contractimpl]
impl Exit {
    /// Sends the withdrawal of `order`, or refuses and undoes everything. `sender` gets the tip.
    pub fn run(env: Env, order: Order, sender: Address) -> Result<Val, Error> {
        // the owner signs the order alone, so any sender can send it
        order
            .user
            .require_auth_for_args(vec![&env, order.clone().into_val(&env)]);
        if env.ledger().sequence() > order.until {
            return Err(Error::Expired);
        }
        // without a least amount, whoever moves the pool's price first could take the rest
        if order.tip.amount < 0 || order.least.is_empty() {
            return Err(Error::BadOrder);
        }
        if env
            .storage()
            .temporary()
            .has(&Key::Cancelled(id_of(&env, &order)))
        {
            return Err(Error::Cancelled);
        }
        if code_of(&order.pool) != Some(order.code.clone()) {
            return Err(Error::CodeChanged);
        }
        if !alarmed(&env, &order) && !order.settings.iter().any(|s| s.changed(&env, &order.pool)) {
            return Err(Error::NoAlarm);
        }

        let had = balances(&env, &order);
        let out = env.invoke_contract(&order.pool, &order.function, order.args.clone());
        for (i, now) in balances(&env, &order).iter().enumerate() {
            let i = i as u32;
            if now - had.get_unchecked(i) < order.least.get_unchecked(i).amount {
                return Err(Error::TooLittle);
            }
        }

        if order.tip.amount > 0 {
            let token = TokenClient::new(&env, &order.tip.token);
            let here = env.current_contract_address();
            // the owner cannot sign a payment to a sender nobody knows yet, so it passes through
            token.transfer(&order.user, &here, &order.tip.amount);
            token.transfer(&here, &sender, &order.tip.amount);
        }
        Exited {
            pool: order.pool,
            user: order.user,
            sender,
        }
        .publish(&env);
        Ok(out)
    }

    /// A watcher reports that `pool` has `waiting` scheduled. Orders that name it can now be sent.
    pub fn raise(
        env: Env,
        watcher: Address,
        pool: Address,
        waiting: BytesN<32>,
    ) -> Result<(), Error> {
        watcher.require_auth();
        let running = code_of(&pool).ok_or(Error::NothingWaiting)?;
        if running == waiting {
            return Err(Error::NothingWaiting);
        }
        let key = Key::Alarm(watcher.clone(), pool.clone());
        let alarm = Alarm {
            running,
            waiting: waiting.clone(),
            ledger: env.ledger().sequence(),
        };
        keep(&env, &key, &alarm, ALARM_LEDGERS);
        Raised {
            pool,
            watcher,
            waiting,
        }
        .publish(&env);
        Ok(())
    }

    /// The watcher takes its alarm back, for example because the upgrade was called off.
    pub fn clear(env: Env, watcher: Address, pool: Address) {
        watcher.require_auth();
        env.storage().temporary().remove(&Key::Alarm(watcher, pool));
    }

    /// The alarm `watcher` has raised for `pool`, if it still stands.
    pub fn alarm(env: Env, watcher: Address, pool: Address) -> Option<Alarm> {
        standing(&env, &watcher, &pool)
    }

    /// Makes a signed order useless, before anyone sent it.
    pub fn cancel(env: Env, order: Order) {
        order.user.require_auth();
        let left = order.until.saturating_sub(env.ledger().sequence());
        keep(&env, &Key::Cancelled(id_of(&env, &order)), &true, left);
    }

    /// Leaves a signed order on chain, so no server has to keep it. Returns its place in the
    /// pool's list. The owner signs this call; `approval` is the signed authorization for `run`.
    pub fn leave(env: Env, order: Order, approval: Bytes) -> Result<u32, Error> {
        order.user.require_auth();
        let now = env.ledger().sequence();
        if now > order.until {
            return Err(Error::Expired);
        }
        if approval.len() > MAX_APPROVAL {
            return Err(Error::BadOrder);
        }
        let count = Key::Count(order.pool.clone());
        let n: u32 = env.storage().persistent().get(&count).unwrap_or(0);
        let left = (order.until - now).min(env.storage().max_ttl());
        keep(
            &env,
            &Key::Left(order.pool.clone(), n),
            &Left { order, approval },
            left,
        );
        env.storage().persistent().set(&count, &(n + 1));
        env.storage().persistent().extend_ttl(&count, left, left);
        Ok(n)
    }

    /// How many orders were ever left for `pool`.
    pub fn count(env: Env, pool: Address) -> u32 {
        env.storage()
            .persistent()
            .get(&Key::Count(pool))
            .unwrap_or(0)
    }

    /// One order left for `pool`. Empty once it has expired.
    pub fn left(env: Env, pool: Address, n: u32) -> Option<Left> {
        env.storage().temporary().get(&Key::Left(pool, n))
    }

    /// The name a cancelled order is remembered by.
    pub fn id(env: Env, order: Order) -> BytesN<32> {
        id_of(&env, &order)
    }
}

impl Setting {
    /// Only an answer that differs counts: a read that fails proves nothing.
    fn changed(&self, env: &Env, pool: &Address) -> bool {
        let now =
            env.try_invoke_contract::<Val, soroban_sdk::Error>(pool, &self.read, self.args.clone());
        matches!(now, Ok(Ok(v)) if vec![env, v] != self.value)
    }
}

fn id_of(env: &Env, order: &Order) -> BytesN<32> {
    env.crypto().sha256(&order.clone().to_xdr(env)).to_bytes()
}

/// The host follows a shared executable to the code it points to now.
fn code_of(contract: &Address) -> Option<BytesN<32>> {
    match contract.executable() {
        Some(Executable::Wasm(code)) => Some(code),
        _ => None,
    }
}

/// An alarm stands only while the pool runs the code it was raised about.
fn standing(env: &Env, watcher: &Address, pool: &Address) -> Option<Alarm> {
    let key = Key::Alarm(watcher.clone(), pool.clone());
    let alarm: Alarm = env.storage().temporary().get(&key)?;
    (code_of(pool) == Some(alarm.running.clone())).then_some(alarm)
}

fn alarmed(env: &Env, order: &Order) -> bool {
    order
        .watchers
        .iter()
        .any(|w| standing(env, &w, &order.pool).is_some())
}

fn balances(env: &Env, order: &Order) -> Vec<i128> {
    let mut out = Vec::new(env);
    for a in order.least.iter() {
        out.push_back(TokenClient::new(env, &a.token).balance(&order.user));
    }
    out
}

/// Stores a temporary entry that lives for `ledgers` more, as far as the network allows.
fn keep<T: IntoVal<Env, Val>>(env: &Env, key: &Key, value: &T, ledgers: u32) {
    let store = env.storage().temporary();
    store.set(key, value);
    let ledgers = ledgers.min(env.storage().max_ttl());
    store.extend_ttl(key, ledgers, ledgers);
}

#[cfg(test)]
mod test;
