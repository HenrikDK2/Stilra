//! `cloud-packages native|guest [--check]`: private Debian 13 amd64 tools. Prints the complete
//! immutable installation path; `--check` never downloads (exit 1 when not cached).

use super::env_util::{is_executable, var};
use crate::common::sha256::sha256;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const NATIVE: &[&str] = &[
    "mold",
    "libtbb12",
    "libtbbmalloc2",
    "libdisplay-info2",
    "mesa-vulkan-drivers/trixie-backports",
];
const GUEST: &[&str] = &[
    "libarchive-tools",
    "busybox-static",
    "cpio",
    "seabios",
    "qemu-system-x86",
    "qemu-system-common",
    "qemu-system-data",
    "libslirp0",
    "libcapstone5",
    "libfdt1",
    "libaio1t64",
    "liburing2",
    "libpmem1",
    "libndctl6",
    "libdaxctl1",
    "libvdeplug2t64",
    "libexecs1",
];

/// `Err` carries the exit code; the message was already printed.
type Outcome<T> = Result<T, u8>;

fn fail<T>(message: &str) -> Outcome<T> {
    eprintln!("{message}");
    Err(1)
}

/// Run a program with stdout sent to stderr (the path is the only stdout).
fn run_quiet(program: &str, args: &[String], dir: &Path) -> Outcome<()> {
    let err = std::io::stderr()
        .as_fd()
        .try_clone_to_owned()
        .map_err(|_| 1u8)?;
    let ok = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::from(err))
        .status()
        .is_ok_and(|status| status.success());

    if ok { Ok(()) } else { Err(1) }
}

/// `/etc/apt/sources.list`, then the sorted `*.list` and `*.sources` of `sources.list.d`.
fn sources() -> Vec<PathBuf> {
    let mut found = vec![PathBuf::from("/etc/apt/sources.list")];

    for extension in ["list", "sources"] {
        let mut part: Vec<PathBuf> = fs::read_dir("/etc/apt/sources.list.d")
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == extension))
            .collect();
        part.sort_unstable();
        found.extend(part);
    }

    found.into_iter().filter(|path| path.is_file()).collect()
}

fn key(mode: &str, packages: &[&str], sources: &[PathBuf]) -> String {
    let mut text = format!("{mode}: {}\n", packages.join(" "));

    for file in std::iter::once(PathBuf::from("/etc/debian_version")).chain(sources.iter().cloned())
    {
        if let Ok(bytes) = fs::read(&file) {
            let _ = writeln!(text, "{}  {}", sha256(&bytes), file.display());
        }
    }

    sha256(text.as_bytes())[..20].to_string()
}

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;

    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Match the cloud image's signed snapshot, including its timestamp.
fn backports_list(sources: &[PathBuf]) -> Vec<String> {
    let mut lines: Vec<String> = sources
        .iter()
        .filter_map(|file| fs::read_to_string(file).ok())
        .flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>())
        .filter(|line| {
            line.starts_with("deb ") && line.contains("snapshot.debian.org/archive/debian/")
        })
        .filter_map(|line| {
            line.strip_suffix(" trixie main")
                .map(|head| format!("{head} trixie-backports main"))
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

fn guest_kernel(options: &[String]) -> Outcome<String> {
    let mut args = options.to_vec();
    args.extend(["depends", "linux-image-amd64"].map(String::from));
    let text = Command::new("apt-cache")
        .args(&args)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .map_err(|_| 1u8)?;
    let kernel: Vec<&str> = text
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (first, second) = (words.next()?, words.next()?);
            (first == "Depends:"
                && second
                    .strip_prefix("linux-image-")?
                    .starts_with(char::is_numeric))
            .then_some(second)
        })
        .collect();
    let valid = kernel.len() == 1
        && kernel[0].len() > "linux-image-".len()
        && kernel[0][12..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+~-".contains(c));

    if valid {
        Ok(kernel[0].to_string())
    } else {
        fail("cloud-packages: cannot resolve the guest kernel package")
    }
}

/// Removes the temporary directory on every exit path.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(cache: &Path) -> Outcome<Scratch> {
    for attempt in 0..1000u32 {
        let path = cache.join(format!(".packages.{}.{attempt}", std::process::id()));

        if fs::DirBuilder::new().mode(0o700).create(&path).is_ok() {
            return Ok(Scratch(path));
        }
    }

    fail("cloud-packages: cannot create a temporary directory")
}

fn download(mode: &str, cache: &Path, dest: &Path) -> Outcome<()> {
    let tmp = scratch(cache)?;
    let dir = &tmp.0;
    let sources = sources();
    let mut packages: Vec<String> = if mode == "native" { NATIVE } else { GUEST }
        .iter()
        .map(|name| (*name).to_string())
        .collect();

    for sub in ["lists/partial", "cache/archives/partial"] {
        fs::create_dir_all(dir.join(sub)).map_err(|_| 1u8)?;
    }

    fs::DirBuilder::new()
        .mode(0o700)
        .create(dir.join("local"))
        .map_err(|_| 1u8)?;
    let mut options: Vec<String> = [
        format!("Dir::State::lists={}/lists", dir.display()),
        format!("Dir::Cache={}/cache", dir.display()),
        "Acquire::Languages=none".into(),
        "APT::Update::Error-Mode=any".into(),
    ]
    .into_iter()
    .flat_map(|setting| ["-o".to_string(), setting])
    .collect();

    if mode == "native" {
        let mut list = backports_list(&sources);

        if !list.is_empty() {
            if let Ok(text) = fs::read_to_string("/etc/apt/sources.list") {
                list.extend(text.lines().map(str::to_string));
            }

            let path = dir.join("backports.list");
            fs::write(&path, list.join("\n") + "\n").map_err(|_| 1u8)?;
            options.extend([
                "-o".into(),
                format!("Dir::Etc::sourcelist={}", path.display()),
            ]);
        }
    }

    let apt = |extra: &[&str], tail: &[String]| {
        let mut args = options.clone();
        args.extend(extra.iter().map(|s| (*s).to_string()));
        args.extend(tail.iter().cloned());
        args
    };
    run_quiet("apt-get", &apt(&["update"], &[]), dir)?;
    let mut kernel = String::new();

    if mode == "guest" {
        kernel = guest_kernel(&options)?;
        packages.push(kernel.clone());
    }

    run_quiet("apt-get", &apt(&["download"], &packages), dir)?;
    let mut debs: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|_| 1u8)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "deb"))
        .collect();
    debs.sort_unstable();

    for deb in debs {
        let args = [
            "-x".to_string(),
            deb.display().to_string(),
            "local".to_string(),
        ];
        run_quiet("dpkg-deb", &args, dir)?;
    }

    let local = dir.join("local");
    let complete = if mode == "native" {
        is_executable(&local.join("usr/bin/mold"))
            && File::open(local.join("usr/share/vulkan/icd.d/lvp_icd.json")).is_ok()
    } else {
        is_executable(&local.join("usr/bin/bsdtar"))
            && is_executable(&local.join("usr/bin/qemu-system-x86_64"))
            && File::open(local.join(format!("boot/vmlinuz-{}", &kernel[12..]))).is_ok()
    };

    if !complete {
        return fail("cloud-packages: the downloaded package set is incomplete");
    }

    File::create(local.join(".complete")).map_err(|_| 1u8)?;
    fs::rename(&local, dest).map_err(|_| 1u8)
}

fn ready(dest: &Path) -> bool {
    dest.join(".complete").is_file()
}

fn resolve(args: &[String]) -> Outcome<()> {
    let cache = match var("STILRA_CLOUD_CACHE") {
        Some(cache) => PathBuf::from(cache),
        None => std::env::current_dir()
            .map_err(|_| 1u8)?
            .join(".target/cloud"),
    };

    if !cache.is_absolute() {
        return fail("STILRA_CLOUD_CACHE must be absolute");
    }

    let mode = match args.first().map(String::as_str) {
        Some(mode @ ("native" | "guest")) => mode,
        _ => {
            eprintln!("usage: cloud-packages native|guest [--check]");
            return Err(2);
        }
    };
    let amd64 =
        command_output("dpkg", &["--print-architecture"]).is_some_and(|t| t.trim() == "amd64");
    let debian = fs::read_to_string("/etc/debian_version").is_ok_and(|t| t.starts_with("13."));

    if !amd64 || !debian {
        return Err(1);
    }

    let packages = if mode == "native" { NATIVE } else { GUEST };
    let dest = cache.join(format!("{mode}-{}", key(mode, packages, &sources())));
    let print = || println!("{}", dest.display());

    if ready(&dest) {
        print();
        return Ok(());
    }

    if args.get(1).is_some_and(|arg| arg == "--check") {
        return Err(1);
    }

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&cache)
        .map_err(|_| 1u8)?;
    let mut lock_name = dest.clone().into_os_string();
    lock_name.push(".lock");
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_name)
        .map_err(|_| 1u8)?;
    lock.lock().map_err(|_| 1u8)?;

    if !ready(&dest) {
        download(mode, &cache, &dest)?;
    }

    print();
    let _ = std::io::stdout().flush();
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    match resolve(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => ExitCode::from(code),
    }
}

#[cfg(test)]
#[path = "cloud_packages_tests.rs"]
mod tests;
