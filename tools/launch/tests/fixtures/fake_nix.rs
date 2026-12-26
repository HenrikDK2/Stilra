//! Counts Nix boundary calls and supplies controlled shell environments; no Nix or network.
//!
//! Started by `fake_nix.sh` (which may first ignore SIGTERM) as `nix` or `prep`.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::time::Duration;
use stilra_tool_common::json::Json;

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

/// Appends this call to `calls.jsonl` under a lock and returns how many calls of `action` exist.
fn record(root: &Path, action: &str, args: &[String]) -> usize {
    let inherited = lock_inherited(&root.join(".target/dev-env/.environment.lock"));
    let mut stream = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(root.join("calls.jsonl"))
        .unwrap();
    stream.lock().unwrap();
    let mut content = String::new();
    stream.read_to_string(&mut content).unwrap();
    let prior = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter(|line| {
            Json::parse(line).is_ok_and(|item| item.get("action").as_str() == Some(action))
        })
        .count();
    let entry = Json::Obj(vec![
        ("action".into(), text(action)),
        ("pid".into(), text(&std::process::id().to_string())),
        (
            "cwd".into(),
            text(&std::env::current_dir().unwrap().display().to_string()),
        ),
        (
            "args".into(),
            Json::Arr(args.iter().map(|a| text(a)).collect()),
        ),
        ("lock_inherited".into(), Json::Bool(inherited)),
    ]);
    stream.seek(std::io::SeekFrom::End(0)).unwrap();
    writeln!(stream, "{}", entry.write()).unwrap();
    stream.flush().unwrap();
    prior + 1
}

fn lock_inherited(lock: &Path) -> bool {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| fs::read_link(entry.path()).is_ok_and(|target| target == lock))
}

fn after(args: &[String], flag: &str) -> usize {
    args.iter().position(|a| a == flag).expect(flag)
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(std::env::var("DEV_TEST_ROOT").unwrap());
    let name = Path::new(&argv[0])
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let action = if name == "prep" {
        "prep".to_string()
    } else {
        argv[1].clone()
    };
    let mode = std::env::var("DEV_TEST_MODE").unwrap_or_else(|_| "normal".into());
    let count = record(&root, &action, &argv[1..]);

    if action == "prep" {
        // This is the preparation lock, distinct from the wrapper's environment lock.
        let lock = OpenOptions::new()
            .append(true)
            .create(true)
            .open(root.join(".target/dev-env/.cloud-nix-prep.lock"))
            .unwrap();
        lock.lock().unwrap();
        if mode == "prep-ignore-term" {
            std::thread::sleep(Duration::from_secs(5));
        }
        exit(if mode == "prep-fails" { 7 } else { 0 });
    }
    if action == "develop" {
        let rest = &argv[after(&argv, "-c") + 1..];
        let status = Command::new(&rest[0]).args(&rest[1..]).status().unwrap();
        exit(status.code().unwrap_or(1));
    }
    if action != "print-dev-env" {
        eprintln!("unexpected fixture invocation: {argv:?}");
        exit(1);
    }

    let failed = matches!(
        mode.as_str(),
        "network-always" | "prep-fails" | "other-failure" | "prep-ignore-term"
    ) || (mode == "network-once" && count == 1);
    if failed {
        println!("export DEV_TEST_PREPARED=partial");
        eprintln!(
            "{}",
            if mode == "other-failure" {
                "evaluation fixture failed"
            } else {
                "unable to download fixture input"
            }
        );
        exit(1);
    }
    if matches!(mode.as_str(), "delay" | "hold" | "ignore-term") {
        std::thread::sleep(Duration::from_millis(if mode == "delay" {
            200
        } else {
            5000
        }));
    }
    let profile = PathBuf::from(&argv[after(&argv, "--profile") + 1]);
    if mode != "missing-profile" {
        fs::create_dir_all(profile.parent().unwrap()).unwrap();
        fs::write(&profile, "fixture GC root\n").unwrap();
    }
    if mode != "empty-success" {
        println!("export DEV_TEST_PREPARED=ready-{count}");
        if let Ok(path) = std::env::var("DEV_TEST_SHELL_PATH") {
            println!("export PATH={}", quote(&path));
        }
        if let Ok(top) = std::env::var("DEV_TEST_BUILD_TOP") {
            println!("export NIX_BUILD_TOP={}", quote(&top));
        }
    }
}
