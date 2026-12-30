//! What scheduled code will pay, worked out on a copy of mainnet before it goes live.
//!
//!   lever-forecast round <targets.json> <folder>    reads mainnet once, writes the new forecast and
//!                                                   the real answers of what went live since
//!
//!   lever-forecast repeat <folder>                  for everything that went live: asks the new and the
//!                                                   old code again, on mainnet as it is now
//!
//!   lever-forecast effects <request.json> <out.json>  what uploaded code changes for one contract's users:
//!                                                   real calls, with the old code and the new code
//!
//! Only reads mainnet: no key, no transaction, nothing sent.

mod chain;
mod copy;
mod effects;
mod round;

use chain::Mainnet;
use round::{Forecasts, Landed, Outcome, Round, Targets, Verdict};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const RPC: &str = "https://rpc.lightsail.network";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["round", targets, folder] => round(targets, Path::new(folder)),
        ["repeat", folder] => repeat(Path::new(folder)),
        ["effects", request, out] => effects(Path::new(request), Path::new(out)),
        _ => Err("usage: lever-forecast round <targets.json> <folder> | repeat <folder> | effects <request.json> <out.json>".into()),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn round(targets_file: &str, folder: &Path) -> Result<(), String> {
    let targets: Targets = read(Path::new(targets_file))?.ok_or("no targets file")?;
    let last: Option<Forecasts> = read(&folder.join("latest.json"))?;
    let mut done: Vec<Landed> = read(&folder.join("results.json"))?.unwrap_or_default();
    let keys_file = folder.join("keys.json");
    let mut known: BTreeSet<String> = read(&keys_file)?.unwrap_or_default();
    // the list kept beside the targets saves a first run from finding every entry one by one
    let shipped = Path::new(targets_file).with_extension("keys.json");
    known.extend(read::<BTreeSet<String>>(&shipped)?.unwrap_or_default());
    let now = now()?;
    let mut main = mainnet(&known)?;
    let ask = |main| {
        let round = Round {
            main,
            targets: &targets,
            last: last.as_ref(),
            done: &done,
            now,
        };
        round.run(4)
    };
    let mut outcomes = ask(main);
    // entries found on the way were read later than the rest: ask again on one reading of them all
    for _ in 0..3 {
        let keys = main.keys();
        if keys.len() == known.len() {
            break;
        }
        println!(
            "{} more entries were needed; reading them all together",
            keys.len() - known.len()
        );
        known = keys;
        main = mainnet(&known)?;
        outcomes = ask(main);
    }

    let mut contracts = Vec::new();
    let (mut landed, mut failed) = (0, 0);
    for o in outcomes {
        match o {
            Ok(Outcome::Waiting(f)) => contracts.push(*f),
            Ok(Outcome::Landed(l)) => {
                println!("live: {} {} {:?}", l.name, l.contract, l.verdict);
                landed += 1;
                done.push(*l);
            }
            Err((contract, e)) => {
                eprintln!("{contract}: {e}");
                failed += 1;
                // its last forecast stands, with its own time
                let old = last.iter().flat_map(|l| &l.contracts);
                contracts.extend(old.filter(|f| f.contract == contract).cloned());
            }
        }
    }
    let ledgers = [main.ledger, *main.read_until.lock().unwrap()];
    let ready = contracts
        .iter()
        .filter(|f| f.installs.as_deref() == Some(f.waiting.as_str()))
        .count();
    let same = contracts
        .iter()
        .filter(|f| f.next.is_some() && same_money(f))
        .count();
    let asked = contracts.iter().filter(|f| f.next.is_some()).count();
    let exits = contracts.iter().filter(|f| f.exit.is_some()).count();
    println!("ledgers {ledgers:?}: {} waiting, {ready} install on the copy, {asked} with money, {same} of them pay the same, {exits} exits; {landed} went live; {failed} not read", contracts.len());
    let count = |v: Verdict| done.iter().filter(|l| l.verdict == v).count();
    println!(
        "so far: {} live, {} exact, {} moved, {} missed",
        done.len(),
        count(Verdict::Exact) + count(Verdict::CodeOnly),
        count(Verdict::Moved),
        count(Verdict::Miss)
    );
    fs::create_dir_all(folder).map_err(chain::text)?;
    write(&keys_file, &main.keys())?;
    if landed > 0 {
        write(&folder.join("results.json"), &done)?;
    }
    if !contracts.is_empty() {
        write(
            &folder.join("latest.json"),
            &Forecasts {
                time: now,
                ledgers,
                contracts,
            },
        )?;
        println!(
            "sha256 {}",
            round::sha256(&fs::read(folder.join("latest.json")).map_err(chain::text)?)
        );
    }
    if failed > targets.contracts.len() / 10 {
        return Err(format!("{failed} contracts were not read"));
    }
    Ok(())
}

fn repeat(folder: &Path) -> Result<(), String> {
    let done: Vec<Landed> = read(&folder.join("results.json"))?.ok_or("nothing went live yet")?;
    let targets = Targets {
        admin: String::new(),
        contracts: done.iter().map(Landed::target).collect(),
    };
    let last = Forecasts {
        time: 0,
        ledgers: [0, 0],
        contracts: done.iter().filter_map(|l| l.forecast.clone()).collect(),
    };
    let mut known: BTreeSet<String> = read(&folder.join("keys.json"))?.unwrap_or_default();
    let now = now()?;
    let mut main = mainnet(&known)?;
    let ask = |main| {
        let round = Round {
            main,
            targets: &targets,
            last: Some(&last),
            done: &[],
            now,
        };
        round.run(4)
    };
    let mut outcomes = ask(main);
    if main.keys().len() > known.len() {
        known = main.keys();
        main = mainnet(&known)?;
        outcomes = ask(main);
    }
    let mut count = [0; 3];
    for o in outcomes {
        match o {
            Ok(Outcome::Landed(l)) if l.verdict == Verdict::Miss => {
                println!("not as forecast: {} {}", l.name, l.contract);
                count[1] += 1;
            }
            Ok(Outcome::Landed(_)) => count[0] += 1,
            Ok(Outcome::Waiting(f)) => {
                println!("runs its old code again: {} {}", f.name, f.contract);
                count[1] += 1;
            }
            Err((contract, e)) => {
                println!("{contract}: {e}");
                count[2] += 1;
            }
        }
    }
    println!(
        "ledger {}: {} as forecast, {} not, {} not read",
        main.ledger, count[0], count[1], count[2]
    );
    Ok(())
}

fn effects(request: &Path, out: &Path) -> Result<(), String> {
    let request: effects::Request = read(request)?.ok_or("no request file")?;
    let now = now()?;
    let mut main = mainnet(&BTreeSet::new())?;
    let mut items = effects::run(main, &request, now)?;
    // the first pass found out what to read; the answers come from one reading of it all
    for _ in 0..3 {
        let known = main.keys();
        main = mainnet(&known)?;
        items = effects::run(main, &request, now)?;
        if main.keys().len() == known.len() {
            break;
        }
    }
    for i in &items {
        println!(
            "{:?} {} {}",
            i.change,
            i.function,
            i.tx.as_deref().unwrap_or("")
        );
    }
    write(
        out,
        &effects::Effects {
            time: now,
            ledgers: [main.ledger, *main.read_until.lock().unwrap()],
            contract: request.contract,
            from: request.from,
            code: request.code,
            items,
        },
    )
}

fn now() -> Result<u64, String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    Ok(now.map_err(chain::text)?.as_secs())
}

/// One reading for each run of the program, so it can live as long as the program does.
fn mainnet(known: &BTreeSet<String>) -> Result<&'static Mainnet, String> {
    let url = std::env::var("MAINNET_RPC").unwrap_or(RPC.into());
    let main = Mainnet::read(&url, known)?;
    std::panic::set_hook(Box::new(|_| {}));
    Ok(Box::leak(Box::new(main)))
}

fn same_money(f: &round::Forecast) -> bool {
    match (&f.now, &f.next) {
        (Some(a), Some(b)) => (&a.swap, &a.back, &a.withdraw) == (&b.swap, &b.back, &b.withdraw),
        _ => false,
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn write(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    fs::write(path, serde_json::to_vec(value).map_err(chain::text)?)
        .map_err(|e| format!("{}: {e}", path.display()))
}
