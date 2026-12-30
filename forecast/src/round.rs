//! One round: a forecast for every contract still waiting, and the real answers of every contract
//! whose new code went live, beside the last forecast made before it.

use crate::{
    chain::{hex, Mainnet},
    copy::{Answers, Copy, ExitRun, Question},
};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Targets {
    pub admin: String,
    pub contracts: Vec<Target>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Target {
    pub contract: String,
    pub name: String,
    /// The code that is scheduled, and when it can go live.
    pub code: String,
    pub ready_at: u64,
    /// Accounts seen depositing.
    #[serde(default)]
    pub accounts: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forecasts {
    /// Unix seconds.
    pub time: u64,
    /// The ledgers the state was read from.
    pub ledgers: [u32; 2],
    pub contracts: Vec<Forecast>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forecast {
    /// When this contract was last read; older than the rest if a round could not read it.
    pub time: u64,
    pub contract: String,
    pub name: String,
    pub ready_at: u64,
    pub running: String,
    pub waiting: String,
    /// The code the contract runs after its own upgrade call, on the copy. None if that call fails.
    pub installs: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserves: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<Answers>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<Answers>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<ExitRun>,
}

/// The real answers after the new code went live.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Landed {
    pub contract: String,
    pub name: String,
    pub code: String,
    /// When these answers were read, not when the code went live.
    pub time: u64,
    pub ledger: u32,
    /// The forecast compared with: the last one made before.
    pub forecast_time: u64,
    pub forecast: Option<Forecast>,
    pub reserves: Option<Vec<String>>,
    pub real: Option<Answers>,
    /// What the old code would answer on the same state.
    pub old: Option<Answers>,
    pub verdict: Verdict,
}

impl Landed {
    pub fn target(&self) -> Target {
        Target {
            contract: self.contract.clone(),
            name: self.name.clone(),
            code: self.code.clone(),
            ready_at: 0,
            accounts: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Every answer is the one forecast.
    Exact,
    /// The pool's money moved after the forecast; the upgrade changed the answers as forecast.
    Moved,
    /// Something is not as forecast.
    Miss,
    /// The code is the one forecast, and the contract answers no question about money.
    CodeOnly,
    /// No forecast was made before the code went live.
    None,
}

/// Compares the real answers with the forecast. `same_state`: the pool holds what it held then.
pub fn verdict(
    f: Option<&Forecast>,
    code: &str,
    same_state: bool,
    real: Option<&Answers>,
    old: Option<&Answers>,
) -> Verdict {
    let Some(f) = f else { return Verdict::None };
    if f.installs.as_deref() != Some(code) {
        return Verdict::Miss;
    }
    let (Some(next), Some(real)) = (&f.next, real) else {
        return if f.next.is_none() && real.is_none() {
            Verdict::CodeOnly
        } else {
            Verdict::Miss
        };
    };
    if next == real {
        return Verdict::Exact;
    }
    // other amounts are only fair to compare through the change the upgrade makes on one state
    match (same_state, &f.now, old) {
        (false, Some(now), Some(old)) if changes(now, next) == changes(old, real) => Verdict::Moved,
        _ => Verdict::Miss,
    }
}

/// Which answers the new code changes, and whether it still gives them.
fn changes(before: &Answers, after: &Answers) -> [(bool, bool, bool); 3] {
    fn one<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> (bool, bool, bool) {
        (a.is_some(), b.is_some(), a == b)
    }
    [
        one(&before.swap, &after.swap),
        one(&before.back, &after.back),
        one(&before.withdraw, &after.withdraw),
    ]
}

pub struct Round<'a> {
    pub main: &'static Mainnet,
    pub targets: &'a Targets,
    pub last: Option<&'a Forecasts>,
    /// Contracts compared in an earlier round.
    pub done: &'a [Landed],
    pub now: u64,
}

pub enum Outcome {
    Waiting(Box<Forecast>),
    Landed(Box<Landed>),
}

impl Round<'_> {
    pub fn run(&self, threads: usize) -> Vec<Result<Outcome, (String, String)>> {
        let left: Vec<&Target> = self
            .targets
            .contracts
            .iter()
            .filter(|t| !self.done.iter().any(|d| d.contract == t.contract))
            .collect();
        let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(t) = left.get(i) else { break };
                    let one =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.one(t)));
                    let one = one.unwrap_or_else(|_| Err("the copy could not be made".into()));
                    out.lock()
                        .unwrap()
                        .push((i, one.map_err(|e| (t.contract.clone(), e))));
                });
            }
        });
        let mut out = out.into_inner().unwrap();
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().map(|(_, r)| r).collect()
    }

    fn one(&self, t: &Target) -> Result<Outcome, String> {
        let running = self
            .main
            .code(&t.contract)?
            .ok_or("its code could not be read")?;
        let before = self
            .last
            .and_then(|l| l.contracts.iter().find(|f| f.contract == t.contract));
        // whatever replaced the code is compared, also when it is not the code that was waiting
        if running == t.code || before.is_some_and(|f| f.running != running) {
            return self
                .landed(t, running, before)
                .map(|l| Outcome::Landed(Box::new(l)));
        }
        let copy = Copy::new(self.main, self.now, self.now, None)?;
        let pool = copy.address(&t.contract);
        let question = before
            .and_then(|f| f.question.clone())
            .or_else(|| copy.question(&pool, &t.accounts));
        let reserves = copy.reserves(&pool);
        let now = question.as_ref().map(|q| copy.ask(&pool, q));

        let after = Copy::new(self.main, self.now.max(t.ready_at + 60), self.now, None)?;
        let pool = after.address(&t.contract);
        let installs = after.upgrade(&pool, &self.targets.admin);
        let next = question
            .as_ref()
            .filter(|_| installs.is_some())
            .map(|q| after.ask(&pool, q));
        copy.complete()?;
        after.complete()?;

        let paid = now.as_ref().and_then(|n| n.withdraw.as_ref());
        let exit = match (&question, paid) {
            (Some(q), Some(paid)) => {
                let copy = Copy::new(self.main, self.now, self.now, None)?;
                match copy.exit(&copy.address(&t.contract), q, paid, &t.code) {
                    Ok(e) => Some(e),
                    Err(e) => {
                        eprintln!("{}: Lever Exit: {e}", t.contract);
                        None
                    }
                }
            }
            _ => None,
        };
        Ok(Outcome::Waiting(Box::new(Forecast {
            time: self.now,
            contract: t.contract.clone(),
            name: t.name.clone(),
            ready_at: t.ready_at,
            running,
            waiting: t.code.clone(),
            installs,
            question,
            reserves,
            now,
            next,
            exit,
        })))
    }

    fn landed(
        &self,
        t: &Target,
        code: String,
        before: Option<&Forecast>,
    ) -> Result<Landed, String> {
        let question = before.and_then(|f| f.question.as_ref());
        let ask = |run_as| -> Result<(Option<Vec<String>>, Option<Answers>), String> {
            let copy = Copy::new(self.main, self.now, self.now, run_as)?;
            let pool = copy.address(&t.contract);
            let answers = (copy.reserves(&pool), question.map(|q| copy.ask(&pool, q)));
            copy.complete()?;
            Ok(answers)
        };
        let (reserves, real) = ask(None)?;
        let old = match before {
            Some(f) => ask(Some((&t.contract, &f.running)))?.1,
            None => None,
        };
        let same = before.is_some_and(|f| f.reserves == reserves);
        let verdict = verdict(before, &code, same, real.as_ref(), old.as_ref());
        Ok(Landed {
            contract: t.contract.clone(),
            name: t.name.clone(),
            code,
            time: self.now,
            ledger: self.main.ledger,
            forecast_time: before.map_or(0, |f| f.time),
            verdict,
            forecast: before.cloned(),
            reserves,
            real,
            old,
        })
    }
}

/// SHA-256, as the registry records it.
pub fn sha256(bytes: &[u8]) -> String {
    let env = soroban_sdk::Env::default();
    hex(&env
        .crypto()
        .sha256(&soroban_sdk::Bytes::from_slice(&env, bytes))
        .to_array())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers(swap: u32, withdraw: u32) -> Answers {
        Answers {
            swap: Some(swap.to_string()),
            back: None,
            withdraw: Some(vec![withdraw.to_string()]),
            version: Some(2),
        }
    }

    fn forecast(now: Answers, next: Answers) -> Forecast {
        Forecast {
            time: 1,
            contract: "C".into(),
            name: "Pool".into(),
            ready_at: 2,
            running: "aa".into(),
            waiting: "bb".into(),
            installs: Some("bb".into()),
            question: None,
            reserves: None,
            now: Some(now),
            next: Some(next),
            exit: None,
        }
    }

    #[test]
    fn the_same_answers_are_exact() {
        let f = forecast(answers(5, 9), answers(5, 9));
        let real = answers(5, 9);
        assert_eq!(
            verdict(Some(&f), "bb", true, Some(&real), Some(&real)),
            Verdict::Exact
        );
        // also when the pool traded and came back to the same answer
        assert_eq!(
            verdict(Some(&f), "bb", false, Some(&real), None),
            Verdict::Exact
        );
    }

    #[test]
    fn another_answer_on_the_same_state_is_a_miss() {
        let f = forecast(answers(5, 9), answers(5, 9));
        let real = answers(4, 9);
        assert_eq!(
            verdict(Some(&f), "bb", true, Some(&real), Some(&real)),
            Verdict::Miss
        );
    }

    #[test]
    fn a_pool_that_traded_is_compared_with_its_old_code_on_the_new_state() {
        let f = forecast(answers(5, 9), answers(5, 9));
        let real = answers(7, 9);
        assert_eq!(
            verdict(Some(&f), "bb", false, Some(&real), Some(&real)),
            Verdict::Moved
        );
        // the old code would have paid 8 there, so the upgrade did change it
        let old = answers(8, 9);
        assert_eq!(
            verdict(Some(&f), "bb", false, Some(&real), Some(&old)),
            Verdict::Miss
        );
        assert_eq!(
            verdict(Some(&f), "bb", false, Some(&real), None),
            Verdict::Miss
        );
    }

    #[test]
    fn a_forecast_of_no_change_does_not_cover_an_answer_that_stopped() {
        let f = forecast(answers(5, 9), answers(5, 9));
        let mut real = answers(7, 9);
        real.withdraw = None;
        assert_eq!(
            verdict(Some(&f), "bb", false, Some(&real), Some(&answers(7, 9))),
            Verdict::Miss
        );
    }

    #[test]
    fn other_code_than_forecast_is_a_miss_whatever_it_pays() {
        let f = forecast(answers(5, 9), answers(5, 9));
        let real = answers(5, 9);
        assert_eq!(
            verdict(Some(&f), "cc", true, Some(&real), Some(&real)),
            Verdict::Miss
        );
        let mut called_off = f.clone();
        called_off.installs = None;
        assert_eq!(
            verdict(Some(&called_off), "bb", true, Some(&real), Some(&real)),
            Verdict::Miss
        );
    }

    #[test]
    fn an_empty_pool_only_shows_its_code() {
        let mut f = forecast(answers(5, 9), answers(5, 9));
        (f.now, f.next) = (None, None);
        assert_eq!(verdict(Some(&f), "bb", true, None, None), Verdict::CodeOnly);
        assert_eq!(verdict(None, "bb", true, None, None), Verdict::None);
    }
}
