//! Run the affected tests, journeys and wm-pixels scenes with every opt! switch on and both
//! branches compared (STILRA_OPT=all STILRA_OPT_VERIFY=all); on failure bisect to the culprit.
//!
//! Without PATH the changed paths are those vs origin/dev plus the working tree. Only switches
//! with an opt!/opt_pick! site in a changed file are turned on (fast pre-push); `--all-switches`
//! turns on every switch and `--switches a,b` names them. `--profile` reads a profiler.json for
//! per-switch hit counts.
//!
//! Never used in timing runs: verify mode runs both branches.

mod exec;
mod scope;
#[cfg(test)]
mod tests;

use crate::common::{Result, shlex};
use std::process::ExitCode;

const USAGE: &str = "usage: stilra-dev opt-verify [--switches A,B] [--all-switches] [--no-pixels] [--profile FILE] [PATH...]\n\n  --switches A,B    comma list; default the switches in changed files\n  --all-switches    turn on every opt! switch\n  --no-pixels       skip the wm-pixels scenes\n  --profile FILE    profiler.json for per-switch hit counts\n  PATH              changed paths; default vs origin/dev and the tree";

#[derive(Default, Debug, PartialEq)]
struct Args {
    switches: Option<String>,
    all_switches: bool,
    no_pixels: bool,
    profile: Option<String>,
    paths: Vec<String>,
}

fn parse(args: &[String]) -> std::result::Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();

    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_owned())),
            _ => (arg.as_str(), None),
        };
        let mut value = |name: &str| {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or(format!("{name} needs a value"))
        };

        match flag {
            "--switches" => out.switches = Some(value("--switches")?),
            "--profile" => out.profile = Some(value("--profile")?),
            "--all-switches" => out.all_switches = true,
            "--no-pixels" => out.no_pixels = true,
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            _ => out.paths.push(arg.clone()),
        }
    }

    Ok(out)
}

fn pick_switches(args: &Args, paths: &[String]) -> Result<Vec<String>> {
    if let Some(list) = &args.switches {
        return Ok(list.split(',').map(str::to_owned).collect());
    }

    if args.all_switches {
        return scope::switch_names();
    }

    let known = scope::switch_names()?;
    let names: Vec<String> = scope::touched_switches(paths)
        .into_iter()
        .filter(|n| known.contains(n))
        .collect();
    let shown = if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(",")
    };
    println!("opt-verify: switches in changed files: {shown}");

    Ok(names)
}

fn verify(args: Args) -> Result<u8> {
    let env: exec::Env = std::env::vars().collect();
    println!("opt-verify: vulkan driver {}", exec::vulkan_driver(&env));
    let paths = if args.paths.is_empty() {
        scope::changed_paths()?
    } else {
        args.paths.clone()
    };

    if paths.is_empty() {
        println!("opt-verify verdict: PASS (no changed paths vs origin/dev)");
        return Ok(0);
    }

    let names = pick_switches(&args, &paths)?;

    if names.is_empty() {
        println!("opt-verify verdict: PASS (no opt! switches touched; --all-switches for all)");
        return Ok(0);
    }

    let workdir = exec::make_dir("opt-verify-", None)?;
    let mut results = Vec::new();

    for command in scope::steps(&paths, !args.no_pixels)? {
        println!("opt-verify: {}", shlex::join(&command));
        let outcome = exec::check(&mut |on| exec::run(&command, on, &workdir), &names);
        println!("opt-verify:   {}", outcome.status);
        results.push((command, outcome));
    }

    if results.is_empty() {
        println!("opt-verify verdict: PASS (no affected steps; no switch exercised)");
        return Ok(0);
    }

    report(&args, &names, &results)
}

fn report(args: &Args, names: &[String], results: &[(Vec<String>, exec::Outcome)]) -> Result<u8> {
    let passed = results.iter().filter(|(_, o)| o.status == "PASS").count();
    let baseline: Vec<bool> = results.iter().filter_map(|(_, o)| o.all_off).collect();
    println!(
        "opt-verify: switches on {passed}/{} steps pass; all off {}/{} baseline runs pass",
        results.len(),
        baseline.iter().filter(|&&b| b).count(),
        baseline.len()
    );
    let failed: Vec<String> = results
        .iter()
        .filter(|(_, o)| matches!(o.status, "FAIL" | "FLAKY"))
        .map(|(c, o)| exec::describe(c, o.status, &o.culprit, &o.log))
        .collect();
    let pre: Vec<String> = results
        .iter()
        .filter(|(_, o)| o.status == "PRE-EXISTING")
        .map(|(c, _)| shlex::join(c))
        .collect();
    let mut warnings = Vec::new();

    if !pre.is_empty() {
        warnings.push(format!(
            "{} pre-existing, also fail with all switches off: {}",
            pre.len(),
            pre.join(", ")
        ));
        println!("opt-verify: warning: {}", warnings[0]);
    }

    if let Some(profile) = &args.profile {
        let hits = scope::profile_hits(profile)?;
        let at = |n: &String| hits.get(n).copied().unwrap_or(0);
        let shown: Vec<String> = names.iter().map(|n| format!("{n}={}", at(n))).collect();
        println!("opt-verify: hits {}", shown.join(" "));
        let zero: Vec<String> = names.iter().filter(|n| at(n) == 0).cloned().collect();

        if !zero.is_empty() {
            warnings.push(format!("0 hits for {}", zero.join(",")));
            println!("opt-verify: warning: 0 hits for {}", zero.join(", "));
        }
    }

    let (code, line) = exec::verdict(&failed, &warnings, &scope::gate_only(names));
    println!("{line}");

    Ok(code)
}

pub fn run(args: &[String]) -> ExitCode {
    match parse(args) {
        Err(message) if message.is_empty() => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{USAGE}\nopt-verify: error: {message}");
            ExitCode::from(2)
        }
        Ok(parsed) => match verify(parsed) {
            Ok(code) => ExitCode::from(code),
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        },
    }
}
