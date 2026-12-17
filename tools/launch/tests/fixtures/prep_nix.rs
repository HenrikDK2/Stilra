//! Deterministic stand-in for `nix`, `nix-store` and `git` (selected by the name it is run as) in
//! the cloud Nix preparation tests; these are not real Nix store operations.
//!
//! `PREP_TEST_ROOT` holds `state.json` and `calls.jsonl`; `PREP_TEST_MODE` selects a failure.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::time::Duration;
use stilra_tool_common::json::Json;

fn store(digit: char, name: &str) -> String {
    format!("/nix/store/{}-{name}", digit.to_string().repeat(32))
}

fn text(value: &str) -> Json {
    Json::Str(value.to_string())
}

fn strings(items: &[String]) -> Json {
    Json::Arr(items.iter().map(|item| text(item)).collect())
}

/// Appends this call as a JSON array to `calls.jsonl` under a lock.
fn record(root: &Path, args: &[String]) {
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("calls.jsonl"))
        .unwrap();
    log.lock().unwrap();
    writeln!(log, "{}", strings(args).write()).unwrap();
}

/// Reads `state.json` under a lock, lets `change` edit it, and writes it back.
fn with_state<T>(root: &Path, change: impl FnOnce(&mut Vec<(String, Json)>) -> T) -> T {
    let mut handle = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("state.json"))
        .unwrap();
    handle.lock().unwrap();
    let mut content = String::new();
    handle.read_to_string(&mut content).unwrap();
    let Json::Obj(mut fields) = Json::parse(&content).unwrap() else {
        panic!("state.json is not an object");
    };
    let result = change(&mut fields);
    handle.seek(SeekFrom::Start(0)).unwrap();
    handle.set_len(0).unwrap();
    write!(handle, "{}", Json::Obj(fields).write()).unwrap();
    result
}

fn field<'a>(fields: &'a mut Vec<(String, Json)>, name: &str, empty: Json) -> &'a mut Json {
    if !fields.iter().any(|(key, _)| key == name) {
        fields.push((name.to_string(), empty));
    }
    &mut fields.iter_mut().find(|(key, _)| key == name).unwrap().1
}

fn is_valid(root: &Path, paths: &[String]) -> bool {
    with_state(root, |fields| {
        let valid = field(fields, "valid", Json::Arr(Vec::new()));
        paths
            .iter()
            .all(|path| valid.items().iter().any(|item| item.as_str() == Some(path)))
    })
}

fn add_valid(root: &Path, path: &str) {
    with_state(root, |fields| {
        if let Json::Arr(items) = field(fields, "valid", Json::Arr(Vec::new()))
            && !items.iter().any(|item| item.as_str() == Some(path))
        {
            items.push(text(path));
        }
    });
}

fn revision(root: &Path, directory: &str, set: Option<&str>) -> String {
    with_state(root, |fields| {
        let Json::Obj(revisions) = field(fields, "revisions", Json::Obj(Vec::new())) else {
            panic!("revisions is not an object");
        };
        if let Some(rev) = set {
            revisions.retain(|(key, _)| key != directory);
            revisions.push((directory.to_string(), text(rev)));
        }
        revisions
            .iter()
            .find(|(key, _)| key == directory)
            .and_then(|(_, rev)| rev.as_str().map(str::to_string))
            .unwrap_or_default()
    })
}

fn derivations(mode: &str) -> Json {
    let attributes = [
        ("githubBase", text("github.com")),
        ("owner", text("fixture")),
        ("repo", text("source")),
        ("rev", text("source")),
    ];
    let source = store('2', "fixture-source");
    let mut env: Vec<(String, Json)> = attributes
        .iter()
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect();
    let out = match mode {
        "env-out" => {
            env.push(("out".into(), text(&source)));
            Json::Obj(Vec::new())
        }
        "missing-output" => Json::Obj(Vec::new()),
        _ => Json::Obj(vec![("path".into(), text(&source))]),
    };
    let mut shown = vec![(
        "/nix/store/source.drv".to_string(),
        Json::Obj(vec![
            ("name".into(), text("fixture-source")),
            ("env".into(), Json::Obj(env)),
            ("outputs".into(), Json::Obj(vec![("out".into(), out)])),
        ]),
    )];
    // A complete graph also contains sources outside the existing archive preparation rules.
    let excluded = [
        ("githubBase", text("other.example")),
        ("fetchSubmodules", Json::Bool(true)),
        ("forceFetchGit", Json::Bool(true)),
        ("stripRoot", Json::Bool(false)),
    ];

    for (index, (name, value)) in excluded.into_iter().enumerate() {
        let mut env: Vec<(String, Json)> = attributes
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        env.retain(|(key, _)| key != name);
        env.push((name.to_string(), value));
        shown.push((
            format!("/nix/store/excluded-{index}.drv"),
            Json::Obj(vec![
                ("name".into(), text("excluded")),
                ("env".into(), Json::Obj(env)),
                (
                    "outputs".into(),
                    Json::Obj(vec![("out".into(), Json::Obj(Vec::new()))]),
                ),
            ]),
        ));
    }

    Json::Obj(shown)
}

/// Status, stdout and stderr of one `nix` or `nix-store` call.
fn nix(root: &Path, mode: &str, args: &[String]) -> (i32, String, String) {
    let (mut status, mut out, mut error) = (0, String::new(), String::new());
    let words: Vec<&str> = args.iter().map(String::as_str).collect();

    match words.as_slice() {
        ["nix", "eval", ..] => {
            out = if args.last().unwrap().contains("hash-b") {
                store('1', "input-b-source")
            } else {
                store('0', "input-a-source")
            };
            match mode {
                "eval-fails" => (status, out) = (1, String::new()),
                "eval-empty" => out.clear(),
                _ => {}
            }
        }
        ["nix-store", "--check-validity", paths @ ..] => {
            let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
            status = i32::from(!is_valid(root, &paths));
        }
        ["nix", "build", ..] => {
            if mode == "delay" {
                std::thread::sleep(Duration::from_millis(200));
            }
            if mode == "dry-run-fails" {
                (status, error) = (1, "error: fixture evaluation failed\n".into());
            }
        }
        ["nix", "derivation", "show", ..] => {
            out = derivations(mode).write();
            match mode {
                "query-fails" => (status, error) = (1, "fixture derivation query failed".into()),
                "query-invalid" => out = "{incomplete fixture JSON".into(),
                "query-empty" => out = "{}".into(),
                _ => {}
            }
        }
        ["nix-store", "--add-fixed", ..] => {
            let directory = fs::canonicalize(args.last().unwrap()).unwrap();
            out = match revision(root, &directory.display().to_string(), None).as_str() {
                "a" => store('0', "input-a-source"),
                "b" => store('1', "input-b-source"),
                _ => store('2', "fixture-source"),
            };
            if mode == "mismatch" {
                out = store('3', "wrong-source");
            }
            add_valid(root, &out);
        }
        _ => (status, error) = (1, format!("unexpected fixture call: {args:?}")),
    }

    (status, out, error)
}

fn git(root: &Path, args: &[String]) {
    let here = std::env::current_dir().unwrap();

    match args.get(1).map(String::as_str) {
        Some("init") => fs::create_dir(here.join(".git")).unwrap(),
        Some("fetch") => {
            revision(
                root,
                &here.display().to_string(),
                args.last().map(String::as_str),
            );
        }
        _ => {}
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let name = Path::new(&args[0])
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    args[0] = name.clone();
    let root = PathBuf::from(std::env::var("PREP_TEST_ROOT").unwrap());
    let mode = std::env::var("PREP_TEST_MODE").unwrap_or_default();
    record(&root, &args);

    if name == "git" {
        git(&root, &args);
        return;
    }

    let (status, out, error) = nix(&root, &mode, &args);
    print!("{out}");
    eprint!("{error}");
    exit(status);
}
