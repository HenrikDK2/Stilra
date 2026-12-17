//! Run the reviewed desktop smoke cases, checking their real journey catalog first.
//!
//!   de-smoke [--list] [--logs DIR] [--shard I/N]
//!
//! `--list` shows the plan without running; `--shard I/N` runs plan cases I, I+N, I+2N... (1-based),
//! so all N shards cover every case once.

mod exec;
mod plan;
#[cfg(test)]
mod tests;

use crate::common::{Result, json::Json, process};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: stilra-dev de-smoke [--list] [--logs DIR] [--shard I/N]";

struct Args {
    list: bool,
    logs: PathBuf,
    shard: String,
}

fn parse(args: &[String]) -> std::result::Result<Args, String> {
    let mut out = Args {
        list: false,
        logs: ".target/logs/de-smoke".into(),
        shard: "1/1".into(),
    };
    let mut it = args.iter();

    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_owned())),
            _ => (arg.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or(format!("{flag} needs a value"))
        };

        match flag {
            "--list" => out.list = true,
            "--logs" => out.logs = value()?.into(),
            "--shard" => out.shard = value()?,
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unexpected argument {other}")),
        }
    }

    Ok(out)
}

/// `I/N` with `1 <= I <= N`.
fn shard(text: &str) -> Result<(usize, usize)> {
    let bad = || format!("invalid shard {text}");
    let (index, count) = text.split_once('/').ok_or_else(bad)?;
    let (index, count): (usize, usize) = (
        index.parse().map_err(|_| bad())?,
        count.parse().map_err(|_| bad())?,
    );

    if (1..=count).contains(&index) {
        Ok((index, count))
    } else {
        Err(bad())
    }
}

fn go(args: Args) -> Result<()> {
    let (index, count) = shard(&args.shard)?;
    let metadata = process::stdout(
        "cargo",
        &[
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ],
    )?;
    let plan = plan::resolve(
        &Json::parse(&String::from_utf8_lossy(&metadata))?,
        &plan::CASES,
    )?;

    for (case, package, target) in &plan {
        println!("{case} {package} {target}");
    }

    if args.list {
        return Ok(());
    }

    let mine: Vec<_> = plan.into_iter().skip(index - 1).step_by(count).collect();
    let jobs = std::thread::available_parallelism().map_or(1, usize::from);

    let driver = exec::first_icd()?;

    exec::execute(
        &mut exec::Process::default(),
        crate::common::repo::root(),
        &mine,
        &args.logs,
        &driver,
        jobs,
    )
}

pub fn run(args: &[String]) -> ExitCode {
    match parse(args) {
        Err(message) if message.is_empty() => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{USAGE}\nde-smoke: error: {message}");
            ExitCode::from(2)
        }
        Ok(parsed) => crate::common::finish(go(parsed)),
    }
}
