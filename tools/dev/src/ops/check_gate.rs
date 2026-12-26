//! `check`: schedule the independent stages of the check gate (port of check-gate.py).

use super::check_cache::{PassedSuites, test_artifacts};
use super::gate_cache::{lint_passed, profile_requested};
use super::util::{allowed_cpus, format_cpu_list, parse_cpu_list, record_timing, uid};
use crate::common::args::Args;
use crate::common::{Result, cargo, finish, repo};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Instant;

type Cores = BTreeMap<usize, Vec<usize>>;

struct Gate {
    /// One "name seconds" entry per finished stage, printed in the closing summary line.
    summaries: Mutex<Vec<String>>,
}

struct Done {
    code: i32,
    stdout: Vec<u8>,
}

/// Keep SMT siblings together when reserving and sharing CPUs.
fn allowed_cores() -> Cores {
    let mut cores: Cores = BTreeMap::new();

    for cpu in allowed_cpus() {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list");
        let first = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| parse_cpu_list(&t).into_iter().min())
            .unwrap_or(cpu);
        cores.entry(first).or_default().push(cpu);
    }

    cores
}

fn lock_file(path: &Path) -> Result<std::fs::File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn reserve_gate(target: &Path, cores: &Cores) -> Result<(Vec<std::fs::File>, f64)> {
    std::fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let (uid, start) = (uid(), Instant::now());
    let mut held = Vec::new();
    // Older check recipes hold this file exclusively.
    let legacy = lock_file(Path::new(&format!("/tmp/wm-check-{uid}.lock")))?;
    legacy.lock_shared().map_err(|e| e.to_string())?;
    held.push(legacy);
    let artifacts = lock_file(&target.join(".stilra-check.lock"))?;
    artifacts.lock().map_err(|e| e.to_string())?;
    held.push(artifacts);

    for core in cores.keys() {
        let handle = lock_file(Path::new(&format!("/tmp/wm-check-{uid}-cpu-{core}.lock")))?;
        handle.lock().map_err(|e| e.to_string())?;
        held.push(handle);
    }

    Ok((held, start.elapsed().as_secs_f64()))
}

impl Gate {
    fn stage(
        &self,
        name: &str,
        cpus: &[usize],
        recipes: &[&str],
        capture: bool,
        deps: bool,
    ) -> Done {
        let start = Instant::now();
        let mut command = Command::new("taskset");
        command.args(["-c", &format_cpu_list(cpus), "just"]);

        if !deps {
            command.arg("--no-deps");
        }

        command.args(recipes).current_dir(repo::root());

        let outcome = if capture {
            command
                .stderr(Stdio::inherit())
                .output()
                .map(|out| (out.status, out.stdout))
        } else {
            command.status().map(|status| (status, Vec::new()))
        };

        let (code, stdout) = match outcome {
            Ok((status, stdout)) => (status.code().unwrap_or(-1), stdout),
            Err(error) => {
                eprintln!("{name}: could not run {command:?}: {error}");
                (127, Vec::new())
            }
        };

        let elapsed = start.elapsed().as_secs_f64();

        let failure = if code != 0 {
            format!(" exit {code}")
        } else {
            String::new()
        };
        self.summaries
            .lock()
            .map(|mut s| s.push(format!("{name} {elapsed:.1} s{failure}")))
            .ok();
        record_timing(&format!("check-{}", name.replace(' ', "-")), elapsed, code);

        Done { code, stdout }
    }
}

fn run_suites(
    gate: &Gate,
    cpus: &[usize],
    builds_done: &dyn Fn() -> bool,
    cache: &mut PassedSuites,
) -> i32 {
    let journey = gate.stage("journey", cpus, &["journey"], false, false);

    if journey.code != 0 {
        return journey.code;
    }

    let execution_cpus = if builds_done() {
        allowed_cpus()
    } else {
        cpus.to_vec()
    };
    let mut test_key = None;

    if cache.enabled() {
        let result = gate.stage(
            "test artifacts",
            &execution_cpus,
            &["workspace-test-artifacts"],
            true,
            false,
        );

        if result.code != 0 {
            if let Err(error) = std::io::stdout().write_all(&result.stdout) {
                eprintln!("test artifacts: could not print command output: {error}");
            }

            return result.code;
        }

        match test_artifacts(&result.stdout) {
            Err(error) => eprintln!("check cache unavailable: {error}"),
            Ok(artifacts) if !artifacts.is_empty() => {
                test_key = cache.key("workspace", &execution_cpus, &artifacts);
            }
            Ok(_) => {}
        }
    }

    if cache.hit(&test_key) {
        return 0;
    }

    let result = gate.stage(
        "workspace tests",
        &execution_cpus,
        &["workspace-tests"],
        false,
        false,
    );

    if result.code == 0 {
        cache.passed(test_key);
    }

    result.code
}

fn run_gate(gate: &Gate, target: &Path, cores: &Cores, cache: &mut PassedSuites) -> i32 {
    // Reserve two physical cores for paced flows while Cargo compiles on the other cores.
    // A single physical core cannot run timed fixtures beside a compiler.
    let count = (cores.len() / 2).min(2);
    let groups: Vec<&Vec<usize>> = cores.values().collect();
    let build_cpus: Vec<usize> = groups[count..]
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect();
    let mut test_cpus: Vec<usize> = groups[..count]
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect();

    if test_cpus.is_empty() {
        test_cpus.clone_from(&build_cpus);
    }

    // `just gate` already ran lint-preflight on this exact clean tree: do not repeat it.
    let linted = cache.enabled() && lint_passed(target.join("gate-cache"));

    let recipes: &[&str] = if linted {
        &["lint-format", "check-packages"]
    } else {
        &["check-preflight"]
    };
    let jobs: [(&str, &[&str], bool); 3] = [
        ("release", &["build"], true),
        ("preflight", recipes, !linted),
        ("Clippy", &["lint-clippy"], false),
    ];
    let outcomes: Vec<AtomicI32> = jobs.iter().map(|_| AtomicI32::new(0)).collect();
    let finished: Vec<AtomicBool> = jobs.iter().map(|_| AtomicBool::new(false)).collect();

    let suites = std::thread::scope(|scope| {
        let run = |index: usize| {
            let (name, recipes, deps) = jobs[index];
            outcomes[index].store(
                gate.stage(name, &build_cpus, recipes, false, deps).code,
                Ordering::SeqCst,
            );
            finished[index].store(true, Ordering::SeqCst);
        };

        if count == 0 {
            (0..jobs.len()).for_each(run);
        } else {
            for index in 0..jobs.len() {
                scope.spawn(move || run(index));
            }
        }

        let done = || finished.iter().all(|f| f.load(Ordering::SeqCst));

        run_suites(gate, &test_cpus, &done, cache)
    });
    let mut statuses: Vec<i32> = outcomes.iter().map(|c| c.load(Ordering::SeqCst)).collect();
    statuses.push(suites);

    statuses.into_iter().find(|s| *s != 0).unwrap_or(0)
}

fn check(args: &[String]) -> Result<i32> {
    let start = Instant::now();
    let parsed = Args::parse(args, &[], &["--local"])?;
    let local = parsed.flag("--local");
    let metadata = cargo::metadata()?;
    let target = PathBuf::from(
        metadata
            .get("target_directory")
            .as_str()
            .ok_or("no target_directory")?,
    );
    let cores = allowed_cores();
    let gate = Gate {
        summaries: Mutex::new(Vec::new()),
    };

    let mut held = Vec::new();

    if !local {
        let (files, waited) = reserve_gate(&target, &cores)?;
        held = files;
        gate.summaries
            .lock()
            .map(|mut s| s.push(format!("queue {waited:.1} s")))
            .ok();
    }

    let mut cache = PassedSuites::new(&target, !local && !profile_requested());
    let status = run_gate(&gate, &target, &cores, &mut cache);
    gate.summaries
        .lock()
        .map(|mut s| s.extend(cache.outcomes.clone()))
        .ok();

    if status == 0 {
        cache.commit();
    }

    drop(held);

    // One line replaces a line per stage: stage timings, then the total and exit status.
    let verdict = if status == 0 {
        "ok".to_string()
    } else {
        format!("FAILED (exit {status})")
    };
    let summaries = gate
        .summaries
        .lock()
        .map(|s| s.join(", "))
        .unwrap_or_default();
    eprintln!(
        "check {verdict}: {:.1} s; {summaries}",
        start.elapsed().as_secs_f64()
    );

    Ok(status)
}

pub fn run(args: &[String]) -> ExitCode {
    match check(args) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(message) => finish(Err(message)),
    }
}
