//! `cloud-setup`: warm a cloud container so the first test verdict of a session is a no-op build.
//!
//! Add to the cloud environment's setup script (it runs at every boot, after the clone, with
//! network but before the container proxy CA is available):
//! `cd /home/user/Stilra && { bash tools/scripts/dev/cloud-setup || true; }`
//!
//! Nix mode steps, each timed and fail-soft (a failing step logs and the rest still run, exit is
//! always 0): prep (cloud-nix-prep, no-op while the proxy CA is absent), devenv (realise the dev
//! shell once), fetch (`cargo fetch --locked`), build (flow-build of the workspace and flow-test
//! `--no-run` inside the sandbox, because the build path is part of the fingerprints), verdict
//! (`just test-crates -p stilra-wm`), nixconf (trust the proxy CA for later Nix calls, after the
//! steps because a CA path that does not exist yet breaks Nix at boot) and nixout (prebuild the
//! journey look and files-runtime outputs so `just journey` skips nix evaluation).
//! Native cloud mode reports failures via exit status. Safe to rerun. Logs:
//! `.target/logs/cloud-setup.log`; per-step seconds go to stdout.

use super::cloud_env::{self, JUST_VERSION, WILD_VERSION};
use super::env_util::{find_in, var};
use crate::common::repo;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

type Cmd = Vec<String>;

fn cmd(words: &[&str]) -> Cmd {
    words.iter().map(|word| (*word).to_string()).collect()
}

fn dev(words: &[&str]) -> Cmd {
    [&["tools/scripts/dev/dev"], words]
        .concat()
        .iter()
        .map(|w| (*w).to_string())
        .collect()
}

struct Setup {
    log: PathBuf,
    env: Vec<(String, String)>,
    failed: bool,
    start: Instant,
}

impl Setup {
    fn logfile(&self) -> File {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .expect("cloud-setup log")
    }

    /// Run the commands in order inside one time limit; true when all succeed.
    fn chain(&self, limit: u64, commands: &[Cmd]) -> i32 {
        let begin = Instant::now();

        for words in commands {
            let left = limit.saturating_sub(begin.elapsed().as_secs()).max(1);
            let (out, err) = (self.logfile(), self.logfile());
            let status = Command::new("timeout")
                .args(["-k", "10", &left.to_string()])
                .args(words)
                .envs(self.env.iter().cloned())
                .stdin(Stdio::null())
                .stdout(out)
                .stderr(err)
                .status();
            let code = status.map_or(127, |s| s.code().unwrap_or(137));

            if code != 0 {
                return code;
            }
        }

        0
    }

    fn step(&mut self, name: &str, limit: u64, commands: &[Cmd]) {
        let begin = Instant::now();
        let shown = if commands.len() == 1 {
            commands[0].join(" ")
        } else {
            name.to_string()
        };
        let _ = writeln!(self.logfile(), "== {name}: {shown}");
        let code = self.chain(limit, commands);
        self.failed |= code != 0;
        let status = if code == 0 {
            "ok".to_string()
        } else {
            format!("FAIL({code})")
        };
        println!(
            "cloud-setup {name:<8} {status} {:.1}s",
            begin.elapsed().as_secs_f64()
        );
    }

    fn total(&self, log: &str) {
        println!(
            "cloud-setup total    {:.1}s (log {log})",
            self.start.elapsed().as_secs_f64()
        );
    }
}

fn native(setup: &mut Setup, exe: &str) -> ExitCode {
    setup.step("native", 600, &[cmd(&[exe, "cloud-packages", "native"])]);

    match cloud_env::settings() {
        Ok(settings) => {
            setup.env = settings
                .into_iter()
                .filter(|s| s.exported)
                .map(|s| (s.name.into(), s.value))
                .collect()
        }
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    }

    ensure_just(setup);
    ensure_wild(setup);
    native_warm(setup, exe)
}

/// Install the pinned `just` when the one on the cloud PATH is missing, wrong or broken.
fn ensure_just(setup: &mut Setup) {
    let path = setup
        .env
        .iter()
        .find(|(name, _)| name == "PATH")
        .map_or_else(String::new, |(_, v)| v.clone());
    let just_root = format!(
        "{}/just-{JUST_VERSION}",
        var("STILRA_CLOUD_CACHE")
            .unwrap_or_else(|| format!("{}/.target/cloud", repo::root().display()))
    );
    let probe = |args: &[&str]| {
        find_in(&path, "just").and_then(|just| {
            Command::new(just)
                .args(args)
                .envs(setup.env.iter().cloned())
                .output()
                .ok()
        })
    };
    let version =
        probe(&["--version"]).map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_string());
    let listed = probe(&["--list"]).is_some_and(|o| o.status.success());

    if version.as_deref() != Some(&format!("just {JUST_VERSION}")) || !listed {
        let spec = format!("={JUST_VERSION}");
        setup.step(
            "just",
            600,
            &[cmd(&[
                "cargo",
                "install",
                "just",
                "--version",
                &spec,
                "--locked",
                "--debug",
                "--root",
                &just_root,
            ])],
        );
    }
}

/// Install the pinned `wild` linker once per cache. Not packaged for Debian; without it the
/// linker script falls back to mold.
fn ensure_wild(setup: &mut Setup) {
    let wild_root = format!(
        "{}/wild-{WILD_VERSION}",
        var("STILRA_CLOUD_CACHE")
            .unwrap_or_else(|| format!("{}/.target/cloud", repo::root().display()))
    );

    if std::path::Path::new(&format!("{wild_root}/bin/wild")).is_file() {
        return;
    }

    let spec = format!("={WILD_VERSION}");
    setup.step(
        "wild",
        900,
        &[cmd(&[
            "cargo",
            "install",
            "wild-linker",
            "--version",
            &spec,
            "--locked",
            "--root",
            &wild_root,
        ])],
    );
}

fn native_warm(setup: &mut Setup, exe: &str) -> ExitCode {
    setup.step(
        "fetch",
        600,
        &[cmd(&["cargo", "fetch", "--locked", "--quiet"])],
    );
    setup.step("guest", 600, &[cmd(&[exe, "cloud-packages", "guest"])]);
    setup.step("doctor", 60, &[cmd(&[exe, "doctor"])]);

    if !setup.failed {
        let warm = var("STILRA_CLOUD_WARM").unwrap_or_else(|| "flow".into());

        match warm.as_str() {
            "flow" => setup.step(
                "flow",
                1500,
                &[cmd(&[
                    "cargo",
                    "flow-test",
                    "--locked",
                    "-p",
                    "stilra-wm",
                    "--lib",
                    "--no-run",
                ])],
            ),
            "bench-fast" | "release" => setup.step(
                "bench",
                1500,
                // Optimized builds keep per-package features, like shipped binaries.
                &[format!(
                    "env CARGO_RESOLVER_FEATURE_UNIFICATION=package \
                     cargo build --locked --profile {warm} -p stilra-wm -p wm-bench"
                )
                .split_whitespace()
                .map(String::from)
                .collect()],
            ),
            "none" => {}
            _ => {
                eprintln!("STILRA_CLOUD_WARM must be flow, bench-fast, release or none");
                return ExitCode::from(2);
            }
        }
    }

    let log = setup.log.display().to_string();
    setup.total(&log);

    if setup.failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn nix_mode(setup: &mut Setup) -> ExitCode {
    let sandbox = ["tools/scripts/dev/sandbox", "env"];
    let build = [
        dev(&[
            &sandbox[..],
            &[
                "cargo",
                "flow-build",
                "--quiet",
                "--locked",
                "--workspace",
                "--bins",
                "--example",
                "panel-fixtures",
                "--example",
                "flow-client",
            ],
        ]
        .concat()),
        dev(&[
            &sandbox[..],
            &[
                "cargo",
                "flow-test",
                "--quiet",
                "--locked",
                "--workspace",
                "--no-run",
            ],
        ]
        .concat()),
    ];
    let nix_out = |name: &str| dev(&["tools/scripts/dev/stilra-dev", "nix-out", name]);
    setup.step("prep", 600, &[cmd(&["tools/scripts/dev/cloud-nix-prep"])]);
    setup.step("devenv", 600, &[dev(&["true"])]);
    setup.step(
        "fetch",
        600,
        &[dev(&["cargo", "fetch", "--locked", "--quiet"])],
    );
    setup.step("build", 1500, &build);
    setup.step(
        "verdict",
        600,
        &[dev(&["just", "test-crates", "-p", "stilra-wm"])],
    );
    setup.step(
        "nixconf",
        60,
        &[cmd(&[
            "tools/scripts/dev/cloud-nix-prep",
            "--configure-only",
        ])],
    );
    setup.step("nixout", 1500, &[nix_out("look"), nix_out("files-runtime")]);
    setup.total(".target/logs/cloud-setup.log");

    ExitCode::SUCCESS
}

pub fn run(_args: &[String]) -> ExitCode {
    let root = repo::root();
    let _ = std::fs::create_dir_all(root.join(".target/logs"));
    let _ = std::fs::create_dir_all(root.join(".target/dev-env"));
    let log = root.join(".target/logs/cloud-setup.log");
    let _ = File::create(&log);
    let mut setup = Setup {
        log,
        env: Vec::new(),
        failed: false,
        start: Instant::now(),
    };
    let nix_missing = find_in(&std::env::var("PATH").unwrap_or_default(), "nix").is_none();

    if nix_missing {
        if !std::path::Path::new(&cloud_env::tools_dir()).is_dir() {
            eprintln!(
                "Nix missing. For native cloud builds set STILRA_CLOUD_TOOLS to the Rust tools directory."
            );
            return ExitCode::FAILURE;
        }

        let exe = std::env::current_exe()
            .unwrap_or_default()
            .display()
            .to_string();
        return native(&mut setup, &exe);
    }

    nix_mode(&mut setup)
}
