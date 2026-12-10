//! Pieces of the sandbox command line: bwrap argument builder, host binaries, GPU and cargo
//! registry mounts, and the clean environment.

use crate::common::Result;
use crate::host::{self, User};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Args(pub Vec<OsString>);

impl Args {
    pub fn add(&mut self, words: &[&str]) {
        self.0.extend(words.iter().map(OsString::from));
    }

    pub fn bind(&mut self, flag: &str, source: impl AsRef<Path>, dest: impl AsRef<Path>) {
        self.add(&[flag]);
        self.0.push(source.as_ref().into());
        self.0.push(dest.as_ref().into());
    }

    pub fn same(&mut self, flag: &str, path: impl AsRef<Path>) {
        self.bind(flag, path.as_ref(), path.as_ref());
    }

    pub fn setenv(&mut self, key: &str, value: impl AsRef<std::ffi::OsStr>) {
        self.add(&["--setenv", key]);
        self.0.push(value.as_ref().into());
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// A host FHS binary cannot load inside the Nix-store-only sandbox: use the dev shell's own.
pub fn nix_binary(path: &str, name: &str) -> PathBuf {
    let real = host::resolve(Path::new(path));

    if real.starts_with("/nix/store/") {
        return real;
    }

    host::resolve(&which(name).unwrap_or_else(|| PathBuf::from(path)))
}

pub fn make_profile_dir(args: &mut Args, clean: &mut Vec<(String, String)>) -> Result<()> {
    let Some(raw) = std::env::var_os("WM_PROFILE") else {
        return Ok(());
    };

    let destination = host::resolve(Path::new(&raw));
    let err = |e: std::io::Error| format!("profile output {}: {e}", destination.display());
    fs::create_dir_all(&destination).map_err(err)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    let output = (0u32..)
        .map(|n| {
            destination.join(format!(
                "sandbox-{:x}{n}",
                stamp ^ u128::from(std::process::id())
            ))
        })
        .find(|path| {
            std::os::unix::fs::DirBuilderExt::mode(fs::DirBuilder::new().recursive(false), 0o700)
                .create(path)
                .is_ok()
        })
        .ok_or("no profile output directory")?;

    args.bind("--bind", &output, "/profile");
    clean.push(("WM_PROFILE".into(), "/profile".into()));
    clean.push(("STILRA_PROFILE".into(), "1".into()));
    eprintln!("Profile output: {}", output.display());

    Ok(())
}

pub fn gpu(args: &mut Args) {
    let mut nodes: Vec<PathBuf> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.strip_prefix("renderD")
                .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        })
        .collect();
    nodes.sort();

    if nodes.is_empty() || std::env::var("JOURNEY_GPU").as_deref() == Ok("cpu") {
        return;
    }

    for node in &nodes {
        args.same("--dev-bind", node);
    }

    let mut pci: Vec<PathBuf> = fs::read_dir("/sys/devices")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("pci"))
        })
        .collect();
    pci.sort();

    for path in ["/sys/dev/char", "/sys/class/drm"]
        .map(PathBuf::from)
        .into_iter()
        .chain(pci)
    {
        args.same("--ro-bind", path);
    }
}

pub fn shell_bind(args: &mut Args, user: &User) -> String {
    let shell = user.shell.clone();

    if Path::new(&shell).is_file() && !shell.starts_with("/nix/store/") && shell != "/bin/sh" {
        // Terminals spawn the login shell; an FHS shell cannot load here either.
        let mut source = host::resolve(Path::new(&shell));

        if !source.starts_with("/nix/store/") {
            let name = Path::new(&shell)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bash");
            let nix_shell = which(name).or_else(|| which("bash"));
            source = nix_shell.map_or(source, |p| host::resolve(&p));
        }

        args.bind("--ro-bind", source, &shell);
    }

    shell
}

/// The host registry at its host path: cargo fingerprints registry crates by source path.
pub fn cargo_registry(
    args: &mut Args,
    home: &Path,
    repo: &Path,
) -> Result<(PathBuf, Vec<PathBuf>)> {
    let cargo = std::env::var_os("CARGO_HOME").map_or(home.join(".cargo"), PathBuf::from);
    let in_box = host::resolve(&cargo);
    host::prefetch_registry(repo)?;
    let mut mounts = Vec::new();

    for component in ["src", "cache", "index"] {
        let cache = cargo.join("registry").join(component);

        if cache.is_dir() {
            let dest = in_box.join("registry").join(component);
            args.bind("--ro-bind", &cache, &dest);
            mounts.push(dest);
        }
    }

    Ok((in_box, mounts))
}

pub fn environment(user: &User, runtime: &str, shell: &str, cargo: &Path) -> Vec<(String, String)> {
    let nix_path: Vec<String> = std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|p| p.starts_with("/nix/store/"))
        .map(String::from)
        .collect();
    let fixed = [
        ("HOME", "/home/journey"),
        ("XDG_CONFIG_HOME", "/home/journey/.config"),
        ("XDG_DATA_HOME", "/home/journey/.local/share"),
        ("XDG_STATE_HOME", "/home/journey/.local/state"),
        ("XDG_CACHE_HOME", "/home/journey/.cache"),
        ("XDG_PICTURES_DIR", "/home/journey/Pictures"),
        ("CARGO_NET_OFFLINE", "true"),
        ("CARGO_TARGET_DIR", "/workspace/.target"),
        ("TMPDIR", "/tmp"),
    ];
    let mut clean: Vec<(String, String)> = fixed
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
    clean.push(("USER".into(), user.name.clone()));
    clean.push(("SHELL".into(), shell.into()));
    clean.push(("XDG_RUNTIME_DIR".into(), runtime.into()));
    clean.push(("CARGO_HOME".into(), cargo.display().to_string()));
    clean.push(("PATH".into(), nix_path.join(":")));

    clean
}
