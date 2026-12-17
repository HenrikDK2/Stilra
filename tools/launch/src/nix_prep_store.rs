//! Store queries and git-based filling for cloud Nix preparation.

use crate::common::Result;
use crate::common::json::Json;
use crate::nix_prep_source::{archive_source, text};
use crate::nix_prep_state::required_store_path;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Why a clone could not be added: a content mismatch may be covered by a cache substitute.
pub enum AddError {
    Mismatch(String),
    Failed(String),
}

impl AddError {
    fn message(self) -> String {
        match self {
            Self::Mismatch(message) | Self::Failed(message) => message,
        }
    }
}

/// Run to completion with captured output; with `check` a nonzero status is an error.
fn run(args: &[&str], check: bool) -> Result<(bool, String)> {
    let output = Command::new(args[0])
        .args(&args[1..])
        .output()
        .map_err(|error| format!("{}: {error}", args[0]))?;

    if check && !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);

        return Err(format!("{} failed: {}", args.join(" "), stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();

    Ok((output.status.success(), stdout))
}

pub fn store_valid(paths: &[String]) -> Result<bool> {
    let mut args = vec!["nix-store", "--check-validity"];
    args.extend(paths.iter().map(String::as_str));

    Ok(run(&args, false)?.0)
}

/// Removes the clone directory on drop.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(directory: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("git")
        .args(args)
        .current_dir(directory)
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .status()
        .map_err(|error| format!("git: {error}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("git {} failed", args.join(" ")))
    }
}

/// Clone owner/repo at rev and add it to the store as a recursive sha256 fixed-output path
/// called `name`; return the store path.
pub fn add_from_git(
    (owner, repo, rev): (&str, &str, &str),
    name: &str,
    expected: &str,
) -> std::result::Result<String, AddError> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let failed = AddError::Failed;
    required_store_path(expected).map_err(AddError::Mismatch)?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let scratch = Scratch(
        std::env::temp_dir().join(format!("stilra-nix-prep-{}-{number}", std::process::id())),
    );
    let source = scratch.0.join(name);
    fs::create_dir_all(&source)
        .map_err(|error| failed(format!("{}: {error}", source.display())))?;
    let url = format!("https://github.com/{owner}/{repo}");

    for command in [
        vec!["init", "-q"],
        vec!["fetch", "-q", "--depth", "1", &url, rev],
        vec![
            "-c",
            "advice.detachedHead=false",
            "checkout",
            "-q",
            "FETCH_HEAD",
        ],
    ] {
        git(&source, &command).map_err(failed)?;
    }

    fs::remove_dir_all(source.join(".git")).map_err(|error| failed(error.to_string()))?;
    let path = source.display().to_string();
    let (_, stdout) = run(
        &["nix-store", "--add-fixed", "--recursive", "sha256", &path],
        true,
    )
    .map_err(failed)?;
    let out = stdout.trim().to_string();
    let short = &rev[..rev.len().min(12)];

    if out != expected {
        return Err(AddError::Mismatch(format!(
            "{owner}/{repo}@{short} gave {out}, expected {expected}"
        )));
    }

    println!("added {owner}/{repo}@{short} -> {out}");

    Ok(out)
}

fn store_path_for_nar(name: &str, nar_hash: &str) -> Result<String> {
    let expression = format!(
        "builtins.unsafeDiscardStringContext (builtins.toString (derivation {{\
 name = \"{name}\"; system = \"x\"; builder = \"x\";\
 outputHashMode = \"recursive\"; outputHashAlgo = \"sha256\";\
 outputHash = \"{nar_hash}\"; }}).outPath)"
    );
    let (_, stdout) = run(&["nix", "eval", "--raw", "--expr", &expression], true)?;

    required_store_path(stdout.trim())
}

struct Locked {
    owner: String,
    repo: String,
    rev: String,
    path: String,
}

/// Every GitHub flake input of `flake.lock`, filled into the store from git when absent.
pub fn flake_inputs(root: &Path) -> Result<BTreeSet<String>> {
    let lock = fs::read_to_string(root.join("flake.lock"))
        .map_err(|error| format!("flake.lock: {error}"))?;
    let lock = Json::parse(&lock)?;
    let mut missing = Vec::new();
    let mut paths = BTreeSet::new();

    for (_, node) in lock.get("nodes").fields() {
        let locked = node.get("locked");

        if locked.get("type").as_str() != Some("github") {
            continue;
        }

        // A flake input lives at the "source" fixed-output path of its narHash.
        let path = store_path_for_nar("source", &text(locked.get("narHash"), "narHash")?)?;
        paths.insert(path.clone());

        if !store_valid(std::slice::from_ref(&path))? {
            missing.push(Locked {
                owner: text(locked.get("owner"), "owner")?,
                repo: text(locked.get("repo"), "repo")?,
                rev: text(locked.get("rev"), "rev")?,
                path,
            });
        }
    }

    // Clones are network-bound and independent: fetch the missing inputs concurrently.
    let results: Vec<Result<()>> = std::thread::scope(|scope| {
        let mut workers = Vec::new();

        for input in &missing {
            workers.push(scope.spawn(move || {
                let source = (&*input.owner, &*input.repo, &*input.rev);
                add_from_git(source, "source", &input.path)
                    .map(drop)
                    .map_err(AddError::message)
            }));
        }

        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| Err("clone panicked".into()))
            })
            .collect()
    });

    results.into_iter().collect::<Result<()>>()?;

    Ok(paths)
}

/// Every `fetchFromGitHub` source of the installable's full recursive derivation graph.
pub fn github_sources(installable: &str) -> Result<BTreeSet<String>> {
    run(
        &["nix", "build", "--dry-run", "--no-link", installable],
        true,
    )?;
    // Pending builds omit realized sources; the manifest must cover those as well.
    let (_, shown) = run(
        &["nix", "derivation", "show", "--recursive", installable],
        true,
    )?;
    let shown = Json::parse(&shown)?;
    let derivations = match shown.get("derivations") {
        Json::Null => &shown,
        nested => nested,
    };

    if !matches!(derivations, Json::Obj(fields) if !fields.is_empty()) {
        return Err(format!("Nix returned no derivations for {installable}"));
    }

    let mut paths = BTreeSet::new();

    for (_, info) in derivations.fields() {
        let Some(source) = archive_source(info)? else {
            continue;
        };

        if !store_valid(std::slice::from_ref(&source.expected))? {
            let from = (&*source.owner, &*source.repo, &*source.rev);

            match add_from_git(from, &source.name, &source.expected) {
                Ok(_) => {}
                Err(AddError::Mismatch(message)) => {
                    // A git checkout can differ from GitHub's archive (export-ignore,
                    // export-subst); a cache substitute may still cover such a source.
                    eprintln!("skipped {}: {message}", source.name);
                    continue;
                }
                Err(AddError::Failed(message)) => return Err(message),
            }
        }

        paths.insert(source.expected);
    }

    Ok(paths)
}
