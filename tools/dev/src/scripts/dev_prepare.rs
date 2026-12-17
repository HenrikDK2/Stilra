//! Generate and publish `.target/dev-env/<key>.sh` under the worktree environment lock.
//!
//! A download failure runs cloud-nix-prep once and retries; any other failure falls back to
//! `nix develop`. Attempt files and running children are left to a reaper process should this one
//! die from a signal (std has no handlers): the kernel drops the lock, the reaper the rest.

use super::dev_env::Env;
use super::dev_reap::Reaper;
use super::dev_run::temp;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ERROR: &str = "tools/scripts/dev/dev";

pub enum Stop {
    Exit(u8),
    /// Generation failed for a reason other than downloads: run under `nix develop`.
    Develop,
}

/// A published environment file (relative to the root) and the lock that covers sourcing it.
pub struct Prepared {
    pub file: String,
    _lock: File,
}

/// One generation attempt's output and log; removed unless published.
struct Attempt {
    tmp: PathBuf,
    log: PathBuf,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.tmp);
        let _ = fs::remove_file(&self.log);
    }
}

/// Create the attempt files and hand them to the reaper.
fn attempt(dir: &Path, reaper: &mut Reaper) -> std::io::Result<(Attempt, File, File)> {
    let (tmp, out) = temp(dir, ".new.")?;
    reaper.file(&tmp);
    let (log, err) = match temp(dir, ".log.") {
        Ok(pair) => pair,
        Err(error) => {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
    };
    reaper.file(&log);
    Ok((Attempt { tmp, log }, out, err))
}

fn fail(message: &str) -> Stop {
    eprintln!("{message}");
    Stop::Exit(1)
}

fn nonempty(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.len() > 0)
}

/// Run `command` (stdin inherited) under the reaper; false when it fails or cannot start.
fn guarded(reaper: &mut Reaper, mut command: Command, log: &Path) -> bool {
    match command.stdin(Stdio::inherit()).spawn() {
        Ok(mut child) => {
            reaper.child(child.id());
            let ok = child.wait().is_ok_and(|status| status.success());
            reaper.child_done();
            ok
        }
        Err(error) => {
            let program = command.get_program().display().to_string();
            let _ = fs::write(log, format!("{program}: {error}\n"));
            false
        }
    }
}

/// Last four lines of `log`, each cut to 300 characters, on stderr.
fn tail(log: &Path) {
    let text = fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(4)..] {
        eprintln!("{}", line.chars().take(300).collect::<String>());
    }
}

fn download_failure(log: &str) -> bool {
    log.contains("unable to download")
        || log.contains("Could not resolve")
        || log.match_indices("HTTP error 40").any(|(at, pattern)| {
            log[at + pattern.len()..]
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_digit())
        })
}

pub fn prepare(root: &Path, env: &Env) -> Result<Prepared, Stop> {
    let dir = root.join(".target/dev-env");
    let lock = fs::create_dir_all(&dir)
        .and_then(|()| File::create(dir.join(".environment.lock")))
        .and_then(|file| file.lock().map(|()| file))
        .map_err(|error| fail(&format!("{ERROR}: environment lock: {error}")))?;
    let refresh = env
        .get(OsStr::new("STILRA_DEV_REFRESH"))
        .is_some_and(|v| v == "1");
    let mut prepped = env
        .get(OsStr::new("STILRA_DEV_PREPPED"))
        .is_some_and(|value| !value.is_empty());
    let mut changes = 0;
    let mut reaper = None;
    let mut profile = String::new();
    loop {
        let key = super::dev_key::key(root).map_err(|message| fail(&message))?;
        let file = format!(".target/dev-env/{key}.sh");
        profile.clear();
        profile.push_str(".target/dev-env/profile-");
        profile.push_str(&key);
        if nonempty(&root.join(&file)) && root.join(&profile).exists() && !refresh {
            return Ok(Prepared { file, _lock: lock });
        }
        let reaper = match &mut reaper {
            Some(reaper) => reaper,
            None => reaper.insert(Reaper::start(env).map_err(|e| fail(&format!("{ERROR}: {e}")))?),
        };
        let (attempt, out, err) =
            attempt(&dir, reaper).map_err(|e| fail(&format!("{ERROR}: {e}")))?;
        let mut nix = Command::new("nix");
        nix.args(["print-dev-env", "--profile", &profile])
            .arg(root)
            .current_dir(root)
            .env_clear()
            .envs(env)
            .stdout(out)
            .stderr(err);
        let ran = guarded(reaper, nix, &attempt.log);
        if ran && nonempty(&attempt.tmp) && root.join(&profile).exists() {
            let next = super::dev_key::key(root).map_err(|message| fail(&message))?;
            if next != key {
                drop(attempt);
                reaper.clear();
                changes += 1;
                if changes > 1 {
                    return Err(fail(&format!(
                        "{ERROR}: Nix inputs keep changing; retry when the checkout is stable"
                    )));
                }
                continue;
            }
            fs::rename(&attempt.tmp, root.join(&file))
                .map_err(|error| fail(&format!("{ERROR}: publish {file}: {error}")))?;
            drop(attempt);
            reaper.clear();
            remove_old(&dir, &key);
            return Ok(Prepared { file, _lock: lock });
        }
        if !nonempty(&attempt.log) {
            let _ = fs::write(
                &attempt.log,
                "nix print-dev-env did not produce a usable environment and profile\n",
            );
        }
        let logs = root.join(".target/logs");
        let _ = fs::create_dir_all(&logs);
        let _ = fs::copy(&attempt.log, logs.join("dev-env.log"));
        tail(&attempt.log);
        drop(attempt);
        reaper.clear();
        let log = fs::read(logs.join("dev-env.log")).unwrap_or_default();
        if !download_failure(&String::from_utf8_lossy(&log)) {
            eprintln!(
                "{ERROR}: nix print-dev-env failed (log .target/logs/dev-env.log); falling back to nix develop"
            );
            return Err(Stop::Develop);
        }
        if !prepped {
            prepped = true;
            eprintln!(
                "{ERROR}: nix cannot download inputs; running cloud-nix-prep (log .target/logs/cloud-nix-prep.log), then retrying once"
            );
            if prep(root, env, reaper, &logs) {
                continue;
            }
            tail(&logs.join("cloud-nix-prep.log"));
        }
        return Err(fail(&format!(
            "{ERROR}: nix cannot download inputs; inspect .target/logs/dev-env.log and .target/logs/cloud-nix-prep.log"
        )));
    }
}

fn prep(root: &Path, env: &Env, reaper: &mut Reaper, logs: &Path) -> bool {
    let program = env
        .get(OsStr::new("STILRA_NIX_PREP"))
        .filter(|value| !value.is_empty())
        .map_or_else(
            || root.join("tools/scripts/dev/cloud-nix-prep"),
            PathBuf::from,
        );
    let log = logs.join("cloud-nix-prep.log");
    let Ok((out, err)) = File::create(&log).and_then(|file| Ok((file.try_clone()?, file))) else {
        return false;
    };
    let mut command = Command::new(program);
    command
        .current_dir(root)
        .env_clear()
        .envs(env)
        .stdout(out)
        .stderr(err);
    guarded(reaper, command, &log)
}

/// Remove cache entries this tool owns under other keys.
fn remove_old(dir: &Path, key: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let linked = path.symlink_metadata().is_ok_and(|meta| meta.is_symlink());
        if !(path.is_file() || linked) {
            continue;
        }
        let name = entry.file_name();
        if owner(&name.to_string_lossy()).is_some_and(|owner| owner != key) {
            let _ = fs::remove_file(&path);
        }
    }
}

fn hex16(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The key a cache name belongs to: `<key>.sh` or `profile-<key>[-N-link|.lock]`.
fn owner(name: &str) -> Option<&str> {
    if let Some(key) = name.strip_suffix(".sh").filter(|key| hex16(key)) {
        return Some(key);
    }
    let rest = name.strip_prefix("profile-")?;
    let (key, suffix) = rest.split_at_checked(16)?;
    let generation = suffix
        .strip_prefix('-')
        .and_then(|tail| tail.strip_suffix("-link"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    (hex16(key) && (suffix.is_empty() || suffix == ".lock" || generation)).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::{download_failure, owner};

    #[test]
    fn owned_names_match_the_cache_patterns() {
        let key = "0123456789abcdef";
        assert_eq!(owner(&format!("{key}.sh")), Some(key));
        assert_eq!(owner(&format!("profile-{key}")), Some(key));
        assert_eq!(owner(&format!("profile-{key}-12-link")), Some(key));
        assert_eq!(owner(&format!("profile-{key}.lock")), Some(key));
        for name in [
            "unrelated.sh",
            "profile-manual",
            "profile-0123456789abcdef-x-link",
        ] {
            assert_eq!(owner(name), None, "{name}");
        }
    }

    #[test]
    fn download_failures_are_recognized() {
        assert!(download_failure("error: HTTP error 404 (curl)"));
        assert!(download_failure("unable to download 'x'"));
        assert!(!download_failure("HTTP error 40x"));
        assert!(!download_failure("evaluation fixture failed"));
    }
}
