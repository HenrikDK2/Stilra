//! Pieces of the sandbox command line: bwrap argument builder, host binaries, GPU and cargo
//! registry mounts, and the clean environment.

use crate::common::{Result, process::which};
use crate::host::{self, User};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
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

/// A host FHS binary cannot load inside the Nix-store-only sandbox: use the dev shell's own.
pub fn nix_binary(path: &str, name: &str) -> Result<PathBuf> {
    let real = host::resolve(Path::new(path))?;

    if real.starts_with("/nix/store/") {
        return Ok(real);
    }

    host::resolve(&which(name).unwrap_or_else(|| PathBuf::from(path)))
}

pub fn make_profile_dir(args: &mut Args, clean: &mut Vec<(String, String)>) -> Result<()> {
    let Some(raw) = std::env::var_os("WM_PROFILE") else {
        return Ok(());
    };

    let destination = host::resolve(Path::new(&raw))?;
    let err = |e: std::io::Error| format!("profile output {}: {e}", destination.display());
    fs::create_dir_all(&destination).map_err(err)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    let output =
        profile_output_dir(&destination, stamp ^ u128::from(std::process::id())).map_err(err)?;

    args.bind("--bind", &output, "/profile");
    clean.push(("WM_PROFILE".into(), "/profile".into()));
    clean.push(("STILRA_PROFILE".into(), "1".into()));
    eprintln!("Profile output: {}", output.display());

    Ok(())
}

fn profile_output_dir(destination: &Path, stamp: u128) -> io::Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);

    for n in 0u32.. {
        let output = destination.join(format!("sandbox-{stamp:x}{n}"));

        match builder.create(&output) {
            Ok(()) => return Ok(output),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Err(io::Error::other("no profile output directory"))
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
    nodes.sort_unstable();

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
    pci.sort_unstable();

    for path in ["/sys/dev/char", "/sys/class/drm"]
        .map(PathBuf::from)
        .into_iter()
        .chain(pci)
    {
        args.same("--ro-bind", path);
    }
}

pub fn shell_bind(args: &mut Args, user: &User) -> Result<String> {
    // Scripts with fixed interpreters or a minimal PATH cannot rely on the login shell.
    let interpreters = ["/bin/sh", "/bin/bash"];

    for path in interpreters {
        args.bind("--ro-bind", nix_binary(path, "bash")?, path);
    }

    let shell = user.shell.clone();

    if Path::new(&shell).is_file()
        && !shell.starts_with("/nix/store/")
        && !interpreters.contains(&shell.as_str())
    {
        // Terminals spawn the login shell; an FHS shell cannot load here either.
        let mut source = host::resolve(Path::new(&shell))?;

        if !source.starts_with("/nix/store/") {
            let name = Path::new(&shell)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bash");
            let nix_shell = which(name).or_else(|| which("bash"));
            if let Some(path) = nix_shell {
                source = host::resolve(&path)?;
            }
        }

        args.bind("--ro-bind", source, &shell);
    }

    Ok(shell)
}

/// The host registry at its host path: cargo fingerprints registry crates by source path.
pub fn cargo_registry(
    args: &mut Args,
    home: &Path,
    repo: &Path,
) -> Result<(PathBuf, Vec<PathBuf>)> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map_or_else(|| home.to_path_buf(), PathBuf::from);
    let cargo = std::env::var_os("CARGO_HOME")
        .filter(|value| !value.is_empty())
        .map_or(home.join(".cargo"), PathBuf::from);
    let configured = repo.join(cargo);
    let cargo = match fs::canonicalize(&configured) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => configured,
        Err(error) => return Err(format!("{}: {error}", configured.display())),
    };
    host::prefetch_registry(repo, &cargo)?;
    let cargo = host::resolve(&cargo)?;
    let mut mounts = Vec::new();

    for component in ["src", "cache", "index"] {
        let cache = cargo.join("registry").join(component);

        if cache.is_dir() {
            args.same("--ro-bind", &cache);
            mounts.push(cache);
        }
    }

    Ok((cargo, mounts))
}

/// The checkout at its host path, beside the short `/workspace` alias. Cargo hashes absolute paths
/// (the linker's) into every unit and `env!("CARGO_MANIFEST_DIR")` compiles them in, so a sandbox
/// that saw another path would rebuild the host's whole target, or run binaries that name a
/// directory it lacks.
pub fn mount_checkout(args: &mut Args, repo: &Path, target: &Path) {
    if repo != Path::new("/workspace") {
        args.same("--ro-bind", repo);
        args.same("--bind", target);
    }

    args.add(&["--chdir"]);
    args.0.push(repo.into());
}

/// The host's groups as the sandbox sees them. Its user namespace maps only the caller, so the
/// kernel reports the Nix store's build group as the overflow group: name that one `nixbld`, or
/// trusted-path checks refuse every tool in the store.
fn sandbox_groups(host: &str) -> String {
    host.lines()
        .map(|line| {
            let mut fields: Vec<&str> = line.split(':').collect();

            if fields[0] == "nixbld" && fields.len() == 4 {
                fields[2] = "65534";
            }

            fields.join(":") + "\n"
        })
        .collect()
}

/// `sandbox_groups` of this host as a file in `target` to bind over `/etc/group`.
pub fn group_file(target: &Path) -> Result<PathBuf> {
    let path = target.join(".sandbox-group");
    let staged = target.join(format!(".sandbox-group.{}", std::process::id()));
    let groups = fs::read_to_string("/etc/group").map_err(|e| format!("/etc/group: {e}"))?;
    fs::write(&staged, sandbox_groups(&groups))
        .and_then(|()| fs::rename(&staged, &path))
        .map_err(|e| format!("{}: {e}", path.display()))?;

    Ok(path)
}

pub fn environment(
    user: &User,
    runtime: &str,
    shell: &str,
    cargo: &Path,
    target: &Path,
) -> Vec<(String, String)> {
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
        ("TMPDIR", "/tmp"),
        // Vulkan refuses to load without it, and the unit tests then skip and count as passed.
        ("VK_LOADER_LAYERS_DISABLE", "*"),
    ];
    let mut clean: Vec<(String, String)> = fixed
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
    clean.push(("USER".into(), user.name.clone()));
    clean.push(("SHELL".into(), shell.into()));
    clean.push(("XDG_RUNTIME_DIR".into(), runtime.into()));
    clean.push(("CARGO_HOME".into(), cargo.display().to_string()));
    clean.push(("CARGO_TARGET_DIR".into(), target.display().to_string()));
    clean.push(("PATH".into(), nix_path.join(":")));

    clean
}

#[cfg(test)]
#[path = "../tests/sandbox_environment/mod.rs"]
mod tests;
