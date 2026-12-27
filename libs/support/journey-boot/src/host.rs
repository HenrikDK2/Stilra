//! Host inputs of a case: dev-shell variables, binaries, and the per-case directory tree.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;
use stilra_sys::event::Timer;

/// What the dev shell provides, read once per run.
#[derive(Clone)]
pub struct Host {
    /// Repository root.
    pub repo: PathBuf,
    /// Built binaries (`.target/debug`).
    pub binaries: PathBuf,
    pub uid: u32,
    pub user: String,
    /// `PATH` entries inside the Nix store only (an FHS entry cannot load in the sandbox).
    pub path: String,
    /// Mesa with lavapipe (`WM_APPS_MESA`).
    pub mesa: PathBuf,
    /// Variables passed through unchanged when set.
    pub passthrough: Vec<(String, OsString)>,
    pub fonts: Option<PathBuf>,
    pub shell: PathBuf,
    pub env: PathBuf,
}

const PASSTHROUGH: &[&str] = &[
    "LD_LIBRARY_PATH",
    "FONTCONFIG_FILE",
    "XDG_DATA_DIRS",
    "XCURSOR_PATH",
    "LANG",
];

fn nix_binary(path: &str, name: &str) -> io::Result<PathBuf> {
    path.split(':')
        .map(|directory| Path::new(directory).join(name))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| io::Error::other(format!("{name} not on the Nix PATH")))
        .and_then(fs::canonicalize)
}

impl Host {
    /// Read the dev shell. `repo` is the worktree; binaries come from `repo/.target/debug`.
    pub fn from_env(repo: &Path) -> io::Result<Self> {
        let var = |key: &str| std::env::var_os(key);
        let path: String = var("PATH")
            .and_then(|path| path.into_string().ok())
            .unwrap_or_default()
            .split(':')
            .filter(|entry| entry.starts_with("/nix/store/"))
            .collect::<Vec<_>>()
            .join(":");
        let mesa = var("WM_APPS_MESA").map(PathBuf::from).ok_or_else(|| {
            io::Error::other("WM_APPS_MESA unset: run inside tools/scripts/dev/dev")
        })?;
        let uid = fs::metadata("/proc/self")?.uid();
        let user = var("USER")
            .and_then(|user| user.into_string().ok())
            .unwrap_or_else(|| {
                if uid == 0 {
                    "root".into()
                } else {
                    uid.to_string()
                }
            });

        Ok(Self {
            repo: repo.to_owned(),
            binaries: repo.join(".target/debug"),
            uid,
            user,
            shell: nix_binary(&path, "bash")?,
            env: nix_binary(&path, "env")?,
            path,
            mesa,
            passthrough: PASSTHROUGH
                .iter()
                .filter_map(|key| Some(((*key).to_owned(), var(key)?)))
                .collect(),
            fonts: var("JOURNEY_FONTS").map(PathBuf::from),
        })
    }

    /// Copy the built executables (top level and `examples/`) to `.target/journey-boot/bin-PID`
    /// and run from there until the returned guard drops. The tier-1 test build shares
    /// `.target/debug` with other features and relinks `wm`, `panel` and the rest while a gate
    /// runs; a case would then boot a binary of another build, or a profile could not symbolize
    /// its deleted executable. Copies left by gates that died are removed first.
    pub fn snapshot_binaries(&mut self) -> io::Result<BinarySnapshot> {
        self.snapshot_selected(true)
    }

    pub(crate) fn snapshot_selected(&mut self, examples: bool) -> io::Result<BinarySnapshot> {
        let parent = self.repo.join(".target/journey-boot");
        fs::create_dir_all(&parent)?;

        for entry in fs::read_dir(&parent)? {
            let entry = entry?;
            let name = entry.file_name();
            let stale = name
                .to_str()
                .and_then(|name| name.strip_prefix("bin-"))
                .and_then(|pid|pid.parse::<std::num::NonZeroU32>().ok())
                .is_some_and(|pid| matches!(fs::metadata(Path::new("/proc").join(pid.to_string())),Err(e) if e.kind()==io::ErrorKind::NotFound));

            if stale {
                fs::remove_dir_all(entry.path())?;
            }
        }

        let snapshot = parent.join(format!("bin-{}", std::process::id()));
        fs::create_dir(&snapshot)?;
        let guard = BinarySnapshot(snapshot.clone());

        for sub in ["", "examples"]
            .into_iter()
            .filter(|s| examples || s.is_empty())
        {
            copy_executables(&self.binaries.join(sub), &snapshot.join(sub), REPLACED)?;
        }

        self.binaries = snapshot;

        Ok(guard)
    }

    /// The journey-boot executable the sandbox runs as its agent.
    pub fn agent(&self) -> PathBuf {
        self.binaries.join("journey-boot")
    }

    /// The lavapipe ICD manifest(s) of the dev shell's Mesa.
    pub fn lavapipe_icd(&self) -> String {
        let drivers = self.mesa.join("share/vulkan/icd.d");
        let mut found: Vec<String> = fs::read_dir(&drivers)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("lvp_icd"))
            })
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        found.sort_unstable();

        found.join(":")
    }
}

/// How long a listed file may be missing before the copy fails.
const REPLACED: Duration = Duration::from_secs(1);
const WAIT: Duration = Duration::from_millis(5);

/// Whether `path` was built by the crates that `just journey` leaves out: repository tools and
/// their test stand-ins. No session runs them, and only the test build beside a gate links them,
/// which can take longer than a listed file is waited for.
fn repository_tool(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy();

        name.contains("-fixture-")
            || ["stilra-bench", "stilra-dev", "stilra-launch"].contains(&&*name)
    })
}

/// Copy the executable files of `from`. The test build beside a gate replaces its own binaries
/// here, and Cargo removes the old file before it links the new one, so a listed file can be
/// gone for a moment.
fn copy_executables(from: &Path, to: &Path, patience: Duration) -> io::Result<()> {
    let at = |path: &Path, error: io::Error| {
        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    };
    fs::create_dir_all(to)?;

    for entry in fs::read_dir(from).map_err(|error| at(from, error))? {
        let path = entry?.path();

        // Cargo's dependency notes are no binaries, and a rebuild removes them until it ends.
        if path.extension().is_some_and(|extension| extension == "d") || repository_tool(&path) {
            continue;
        }

        let mut waited = Duration::ZERO;
        // The opened file stays whole when its name is replaced.
        let mut source = loop {
            match fs::File::open(&path) {
                Ok(source) => break source,
                Err(error) if error.kind() == io::ErrorKind::NotFound && waited < patience => {
                    waited += WAIT;
                    Timer::sleep(WAIT)?;
                }
                Err(error) => return Err(at(&path, error)),
            }
        };
        let meta = source.metadata()?;

        if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
            let copy = to.join(path.file_name().unwrap_or_default());
            io::copy(&mut source, &mut fs::File::create(&copy)?)?;
            fs::set_permissions(&copy, meta.permissions())?;
        }
    }

    Ok(())
}

/// The private copy of the binaries one gate runs; removed when it drops.
pub struct BinarySnapshot(PathBuf);

impl Drop for BinarySnapshot {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("remove snapshot {}: {error}", self.0.display());
        }
    }
}

struct CaseLease(fs::File);

impl Drop for CaseLease {
    fn drop(&mut self) {
        // End this owner's lease even while an unrelated child retains a descriptor
        // inherited before exec. Closing our descriptor alone can leave it locked.
        let _ = self.0.unlock();
    }
}

/// Host directories of one case under `.target/journey-boot/NAME`.
pub struct CaseDir {
    pub root: PathBuf,
    pub home: PathBuf,
    pub runtime: PathBuf,
    pub logs: PathBuf,
    _lease: CaseLease,
}

impl CaseDir {
    /// Lease a fresh tree; reject concurrent use before removing previous evidence.
    pub fn create(repo: &Path, name: &str) -> io::Result<Self> {
        if Path::new(name).file_name() != Some(OsStr::new(name)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "case name must be one nonempty path component",
            ));
        }

        // Keep the sidecar outside every removable case tree and never unlink it:
        // replacing its inode would let another process acquire a different lease.
        let locks = repo.join(".target/journey-boot-locks");
        fs::create_dir_all(&locks)?;
        let lease = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(locks.join(format!("{name}.lock")))?;
        lease.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::WouldBlock,
                format!("case {name:?} is already running in {}", repo.display()),
            ),
            fs::TryLockError::Error(error) => error,
        })?;
        let lease = CaseLease(lease);
        let root = repo.join(".target/journey-boot").join(name);

        if root.exists() {
            fs::remove_dir_all(&root)?;
        }

        let dir = Self {
            home: root.join("home"),
            runtime: root.join("run"),
            logs: root.join("logs"),
            root,
            _lease: lease,
        };

        for path in [&dir.home, &dir.runtime, &dir.logs] {
            fs::create_dir_all(path)?;
        }

        for sub in ["config/stilra", "data/applications", "state", "cache"] {
            fs::create_dir_all(dir.home.join(sub))?;
        }

        fs::set_permissions(&dir.runtime, fs::Permissions::from_mode(0o700))?;

        Ok(dir)
    }

    /// Write an executable shim into `run/shims`.
    pub fn shim(&self, name: &str, script: &str) -> io::Result<()> {
        let directory = self.runtime.join("shims");
        fs::create_dir_all(&directory)?;
        let path = directory.join(name);
        fs::write(&path, script)?;

        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
    }
}

/// 32 random bytes as 64 hex characters.
pub fn secret() -> io::Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;

    let mut text = String::with_capacity(bytes.len() * 2);

    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }

    Ok(text)
}

#[cfg(test)]
mod tests;
