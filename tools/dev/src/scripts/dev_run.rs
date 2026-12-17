//! Run the caller's command once the environment is ready. Quiet cargo: build-like subcommands
//! print warnings, errors and a summary; the full log is .target/last.log. Failures print
//! everything but progress lines. Exit code kept. STILRA_DEV_QUIET=0 shows raw cargo output.

use super::dev_env::Env;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

const QUIET: &[&str] = &["build", "b", "check", "c", "clippy", "doc"];
const PROGRESS: &[&str] = &[
    "Compiling",
    "Checking",
    "Fresh",
    "Downloaded",
    "Downloading",
    "Updating",
    "Locking",
    "Blocking",
    "Building",
    "Documenting",
];

/// The shell's view of a status: the exit code, or 128+N after signal N.
pub fn status_code(status: ExitStatus) -> u8 {
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
    u8::try_from(code & 0xff).unwrap_or(1)
}

fn executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// `command -v NAME` against `env`'s PATH.
pub fn which(name: &OsStr, env: &Env) -> Option<PathBuf> {
    if name.as_encoded_bytes().contains(&b'/') {
        return executable(Path::new(name)).then(|| PathBuf::from(name));
    }
    let path = env.get(OsStr::new("PATH"))?;
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|candidate| executable(candidate))
}

/// Replace this process with `command`; returns the shell's code when that fails.
pub fn exec(mut command: Command, env: &Env) -> u8 {
    let program = command.get_program().to_owned();
    let error = command.env_clear().envs(env).exec();
    eprintln!("tools/scripts/dev/dev: {}: {error}", program.display());
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        126
    } else {
        127
    }
}

/// A fresh `<dir>/<prefix>XXXXXX`, mode 0600, like mktemp.
pub fn temp(dir: &Path, prefix: &str) -> std::io::Result<(PathBuf, File)> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
        ^ (u64::from(std::process::id()) << 32);
    loop {
        let name: String = (0..6)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ALPHABET[(seed >> 33) as usize % ALPHABET.len()] as char
            })
            .collect();
        let path = dir.join(format!("{prefix}{name}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

fn guard(root: &Path, env: &Env, args: &[&OsStr]) -> Option<ExitStatus> {
    Command::new(root.join("tools/scripts/dev/dev-guard"))
        .args(args)
        .env_clear()
        .envs(env)
        .status()
        .ok()
}

pub fn run_command(root: &Path, env: &Env, command: &[String]) -> u8 {
    let cargo = command[0] == "cargo";
    let sub = command.get(1).map_or("", String::as_str);
    if cargo {
        let mut args = vec![OsStr::new("packages")];
        args.extend(command[1..].iter().map(OsStr::new));
        if guard(root, env, &args).and_then(|status| status.code()) == Some(2) {
            return 2;
        }
    }
    if cargo && sub == "nextest" && command.get(2).is_some_and(|arg| arg == "run") {
        return tee(root, env, command);
    }
    let raw = env
        .get(OsStr::new("STILRA_DEV_QUIET"))
        .is_some_and(|v| v == "0");
    let mut child = Command::new(&command[0]);
    child.args(&command[1..]);
    if !cargo || raw || !QUIET.contains(&sub) {
        return exec(child, env);
    }
    quiet(root, env, child)
}

fn spawn_failed(program: &OsStr, error: &std::io::Error) -> u8 {
    eprintln!("tools/scripts/dev/dev: {}: {error}", program.display());
    127
}

/// `cargo nextest run 2>&1 | tee`, then the zero-tests hint; the exit code is cargo's.
fn tee(root: &Path, env: &Env, command: &[String]) -> u8 {
    let tmp_dir = env
        .get(OsStr::new("TMPDIR"))
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    let Ok((path, mut copy)) = temp(&tmp_dir, "tmp.") else {
        eprintln!(
            "tools/scripts/dev/dev: cannot create a file in {}",
            tmp_dir.display()
        );
        return 1;
    };
    let spawned = std::io::pipe().and_then(|(reader, writer)| {
        let mut child = Command::new(&command[0]);
        child
            .args(&command[1..])
            .env_clear()
            .envs(env)
            .stdout(writer.try_clone()?)
            .stderr(writer);
        Ok((child.spawn()?, reader))
    });
    let (mut child, mut reader) = match spawned {
        Ok(pair) => pair,
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            return spawn_failed(OsStr::new(&command[0]), &error);
        }
    };
    let mut buffer = [0; 8192];
    let mut out = std::io::stdout();
    while let Ok(count) = reader.read(&mut buffer) {
        if count == 0 {
            break;
        }
        let _ = out.write_all(&buffer[..count]);
        let _ = out.flush();
        let _ = copy.write_all(&buffer[..count]);
    }
    let code = child.wait().map_or(1, status_code);
    let _ = guard(root, env, &[OsStr::new("zero-tests"), path.as_os_str()]);
    let _ = std::fs::remove_file(&path);
    code
}

fn quiet(root: &Path, env: &Env, mut child: Command) -> u8 {
    let log = root.join(".target/last.log");
    let _ = std::fs::create_dir_all(root.join(".target"));
    let program = child.get_program().to_owned();
    let status = File::create(&log)
        .and_then(|file| Ok((file.try_clone()?, file)))
        .and_then(|(out, err)| {
            child
                .env_clear()
                .envs(env)
                .env("CARGO_TERM_COLOR", "never")
                .stdout(out)
                .stderr(err)
                .status()
        });
    let code = match status {
        Ok(status) => status_code(status),
        Err(error) => return spawn_failed(&program, &error),
    };
    let text = std::fs::read(&log).unwrap_or_default();
    let lines: Vec<&[u8]> = text.split_inclusive(|byte| *byte == b'\n').collect();
    let mut shown = Vec::new();
    if code == 0 {
        let mut warning = false;
        for line in &lines {
            let body = line.strip_suffix(b"\n").unwrap_or(line);
            warning = (warning || body.starts_with(b"warning")) && !body.is_empty();
            if warning {
                shown.extend_from_slice(line);
            }
        }
        shown.extend_from_slice(lines.last().copied().unwrap_or_default());
    } else {
        for line in lines.iter().filter(|line| !progress(line)) {
            shown.extend_from_slice(line);
        }
    }
    let _ = std::io::stdout().write_all(&shown);
    eprintln!("full log: {}", log.display());
    code
}

/// `^ +(Compiling|Checking|...) `: a cargo progress line.
fn progress(line: &[u8]) -> bool {
    let spaces = line.iter().take_while(|byte| **byte == b' ').count();
    let rest = &line[spaces..];
    spaces > 0
        && PROGRESS.iter().any(|word| {
            rest.strip_prefix(word.as_bytes())
                .is_some_and(|tail| tail.first() == Some(&b' '))
        })
}

#[cfg(test)]
mod tests {
    use super::progress;

    #[test]
    fn progress_lines_need_leading_spaces_and_a_known_word() {
        assert!(progress(b"   Compiling stilra-dev v0.1.0\n"));
        assert!(progress(b" Fresh x\n"));
        assert!(!progress(b"Compiling x\n"));
        assert!(!progress(b"\tCompiling x\n"));
        assert!(!progress(b"   Compilingx\n"));
        assert!(!progress(b"error: Compiling x\n"));
    }
}
