use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// Sandboxes created by this process, so parallel tests get distinct directories.
static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A private temporary directory, removed with its contents on drop.
///
/// The name carries the process id and a counter, so parallel tests and
/// parallel test binaries never share a directory.
///
/// ```text
/// use stilra_test::Sandbox;
///
/// let sandbox = Sandbox::new("example");
/// let file = sandbox.join("note.txt");
/// std::fs::write(&file, "hello").unwrap();
/// assert!(file.starts_with(sandbox.path()));
///
/// let root = sandbox.path().to_path_buf();
/// drop(sandbox);
/// assert!(!root.exists());
/// ```
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// Creates `<temp>/<label>-<pid>-<n>` with mode 0700.
    ///
    /// A leftover directory of that name from a crashed run with a recycled
    /// process id is replaced.
    pub fn new(label: &str) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("{label}-{}-{number}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new().mode(0o700).create(&root).unwrap();

        Self { root }
    }

    /// The sandbox root.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// A path below the root. Nothing is created.
    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.root.join(relative)
    }

    /// Creates a directory (and parents) below the root and returns its path.
    pub fn create_dir(&self, relative: impl AsRef<Path>) -> PathBuf {
        let path = self.join(relative);
        fs::create_dir_all(&path).unwrap();

        path
    }

    /// Points a child's `HOME` and `XDG_*` directories into the sandbox.
    ///
    /// Creates `home`, `runtime` (mode 0700), `config`, `data`, `state` and
    /// `cache` below the root. Child only: the test process keeps its own
    /// environment.
    pub fn apply_xdg<'a>(&self, command: &'a mut Command) -> &'a mut Command {
        let runtime = self.root.join("runtime");
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&runtime)
            .unwrap();

        for (variable, directory) in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
        ] {
            command.env(variable, self.create_dir(directory));
        }

        command
            .env("XDG_RUNTIME_DIR", runtime)
            .env_remove("STILRA_LOG_DIR")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
