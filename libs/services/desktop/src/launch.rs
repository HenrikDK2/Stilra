//! Starting programs the way a desktop session does: clean environment, optional new session,
//! activation token, and reaping of finished children.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use stilra_sys::inherit::new_session;

use super::{AppChild, DesktopEntry};

mod document;
mod independent;

use stilra_sys::fs::find_executable;
pub use stilra_sys::fs::is_executable;

/// Tests the filename suffix used to recognize AppImages for launching and previews.
///
/// ```text
/// use std::path::Path;
/// assert!(stilra_desktop::is_app_image(Path::new("Editor.AppImage")));
/// ```
pub fn is_app_image(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("AppImage"))
}

/// Tests whether a regular file can be offered as a desktop launch.
///
/// ```
/// use std::path::Path;
/// use stilra_desktop::is_runnable_file;
/// let can_run = is_runnable_file(Path::new("/home/me/Desktop/Editor.AppImage"));
/// ```
pub fn is_runnable_file(path: &Path) -> bool {
    if is_app_image(path) {
        path.is_file()
    } else {
        is_executable(path)
    }
}

/// Returns a command path as given, or finds an executable bare name in PATH.
///
/// ```
/// use stilra_desktop::executable;
/// let editor = executable("editor");
/// ```
pub fn executable(word: &str) -> Option<PathBuf> {
    if word.contains('/') {
        return Some(PathBuf::from(word));
    }

    find_executable(
        word,
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )
}

/// Resolves a batch of commands against one PATH, searching each bare name once.
///
/// ```
/// use stilra_desktop::ExecutableSearch;
/// let mut search = ExecutableSearch::default();
/// let terminal = search.find("foot");
/// let editor = search.find("editor");
/// ```
pub struct ExecutableSearch {
    directories: Vec<PathBuf>,
    found: BTreeMap<String, Option<PathBuf>>,
}

impl Default for ExecutableSearch {
    fn default() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut directories = Vec::<PathBuf>::new();

        for dir in std::env::split_paths(&path) {
            // perf-ok: bounded by the PATH entries, a handful.
            if !directories
                .iter()
                .any(|old| old.as_os_str() == dir.as_os_str())
            {
                directories.push(dir);
            }
        }

        Self {
            directories,
            found: BTreeMap::new(),
        }
    }
}

impl ExecutableSearch {
    pub fn find(&mut self, word: &str) -> Option<PathBuf> {
        if word.contains('/') {
            return Some(PathBuf::from(word));
        }

        if let Some(path) = self.found.get(word) {
            return path.clone();
        }

        let path = find_executable(word, &self.directories);

        self.found.insert(word.to_owned(), path.clone());

        path
    }

    /// Selects the default terminal with the same lookup batch as the other commands.
    pub fn default_terminal(&mut self) -> &'static str {
        terminal_name(|word| self.find(word))
    }
}

/// Selects Alacritty from PATH, falling back to foot.
///
/// ```
/// use stilra_desktop::default_terminal;
/// let command = default_terminal();
/// ```
pub fn default_terminal() -> &'static str {
    terminal_name(executable)
}

fn terminal_name(find: impl FnOnce(&str) -> Option<PathBuf>) -> &'static str {
    if find("alacritty").is_some() {
        "alacritty"
    } else {
        "foot"
    }
}

/// Variables that belong to the launching process and must never leak into a child.
const PRIVATE_ENV: [&str; 3] = [
    "WAYLAND_SOCKET",
    "XDG_ACTIVATION_TOKEN",
    "DESKTOP_STARTUP_ID",
];

/// A program ready to start: stdin closed, the launcher's private variables removed.
///
/// `spawn` takes `&mut self`, so a stored `Launch` starts again on every shortcut.
///
/// ```no_run
/// use stilra_desktop::Launch;
///
/// let mut editor = Launch::new("editor")
///     .arg("notes.md")
///     .env("WAYLAND_DISPLAY", "wayland-1")
///     .detached()
///     .activation_token("token-from-the-compositor");
///
/// let child = editor.spawn().unwrap();
/// ```
pub struct Launch {
    command: Command,
    app_id: Option<String>,
    grant_app_image_execute: bool,
}

impl Launch {
    /// A program with no arguments, resolved through `PATH` at spawn.
    pub fn new(program: impl AsRef<OsStr>) -> Self {
        let mut command = Command::new(program);

        command.stdin(Stdio::null());

        for name in PRIVATE_ENV {
            command.env_remove(name);
        }

        Self {
            command,
            app_id: None,
            grant_app_image_execute: false,
        }
    }

    /// Runs an absolute file path in its containing directory.
    /// At spawn, a regular AppImage without any execute bits receives owner execute permission.
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use stilra_desktop::Launch;
    /// Launch::file(Path::new("/home/me/Desktop/Editor.AppImage")).spawn_independent()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn file(path: &Path) -> Self {
        let mut launch = Self::new(path);
        launch.grant_app_image_execute = is_app_image(path);

        if let Some(directory) = path.parent() {
            launch.command.current_dir(directory).env("PWD", directory);
        }

        launch
    }

    /// The program is `argv[0]`; `None` for an empty vector.
    pub fn from_argv(argv: &[impl AsRef<OsStr>]) -> Option<Self> {
        let (program, rest) = argv.split_first()?;

        Some(Self::new(program).args(rest))
    }

    /// Absolute AppImage executable path, when the launch names one directly.
    pub fn app_image(&self) -> Option<&Path> {
        let path = Path::new(self.command.get_program());

        (path.is_absolute() && is_app_image(path)).then_some(path)
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.command.arg(arg);

        self
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        self.command.args(args);

        self
    }

    /// Sets a variable, overriding the inherited value.
    pub fn env(mut self, name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.command.env(name, value);

        self
    }

    pub fn envs(
        mut self,
        variables: impl IntoIterator<Item = (impl AsRef<OsStr>, impl AsRef<OsStr>)>,
    ) -> Self {
        self.command.envs(variables);

        self
    }

    pub fn env_remove(mut self, name: impl AsRef<OsStr>) -> Self {
        self.command.env_remove(name);

        self
    }

    /// Starts the child as leader of its own session, detached from the launcher's terminal and
    /// process group.
    pub fn detached(mut self) -> Self {
        new_session(&mut self.command);

        self
    }

    /// Hands the child an `xdg-activation` token so its first window can take focus.
    pub fn activation_token(self, token: &str) -> Self {
        self.env("XDG_ACTIVATION_TOKEN", token)
            .env("DESKTOP_STARTUP_ID", token)
    }

    /// The underlying command, for what a launcher cannot know: stdio, signal masks, inherited
    /// descriptors.
    pub fn command_mut(&mut self) -> &mut Command {
        &mut self.command
    }

    /// Use the desktop entry or autostart ID for diagnostics.
    pub fn app_id(mut self, id: impl Into<String>) -> Self {
        self.app_id = Some(id.into());
        self
    }

    fn prepare_file(&self) -> io::Result<()> {
        if self.grant_app_image_execute {
            let path = Path::new(self.command.get_program());
            let file = stilra_sys::fs::open_regular(path).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "Expected a regular AppImage")
            })?;
            let mut permissions = file.metadata()?.permissions();

            if permissions.mode() & 0o111 == 0 {
                permissions.set_mode(permissions.mode() | 0o100);
                file.set_permissions(permissions)?;
            }
        }

        Ok(())
    }

    /// The desktop ID, falling back to the program's basename.
    pub fn id(&self) -> &str {
        let program = self.command.get_program();
        let fallback = Path::new(program).file_name().unwrap_or(program);

        self.app_id
            .as_deref()
            .or_else(|| fallback.to_str())
            .unwrap_or("app")
    }

    /// Start an app and capture its output when the process logger is active.
    pub fn spawn(&mut self) -> io::Result<AppChild> {
        self.prepare_file()?;
        let program = self.command.get_program();
        let fallback_id = Path::new(program)
            .file_name()
            .unwrap_or(program)
            .to_string_lossy();
        let id = self.app_id.as_deref().unwrap_or(&fallback_id);
        let output = stilra_log::capture_app_output(id).and_then(|output| {
            output
                .map(|writer| Ok((writer.try_clone()?, writer)))
                .transpose()
        });

        let capture = match output {
            Ok(Some((stdout, stderr))) => {
                self.command.stdout(stdout).stderr(stderr);
                true
            }
            Ok(None) => false,
            Err(error) => {
                stilra_log::warn!("launch", app = id, "Cannot capture app output: {error}");
                false
            }
        };

        let result = self.command.spawn();

        if capture {
            // Stored commands can be launched again. Release both writer FDs now.
            self.command
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit());
        }

        Ok(AppChild::new(result?, &self.command))
    }
}

impl DesktopEntry {
    /// A launch of the entry with `targets` filling its file codes. `None` without an `Exec`.
    pub fn launch(&self, targets: &[&str]) -> Option<Launch> {
        Launch::from_argv(&self.native_command(targets)?).map(|launch| launch.app_id(&self.id))
    }
}

/// Children started by a launcher, reaped when they exit so none stays a zombie.
///
/// ```no_run
/// use stilra_desktop::{Children, Launch};
///
/// let mut children = Children::default();
/// let pid = children.spawn(&mut Launch::new("true")).unwrap();
///
/// // Each time the launcher's SIGCHLD descriptor fires:
/// children.reap();
/// ```
#[derive(Default)]
pub struct Children {
    running: Vec<AppChild>,
}

impl Children {
    /// Starts `launch` and keeps the child; returns its process ID.
    pub fn spawn(&mut self, launch: &mut Launch) -> io::Result<u32> {
        let child = launch.spawn()?;
        let pid = child.id();

        self.running.push(child);

        Ok(pid)
    }

    /// Collects every child that has exited.
    pub fn reap(&mut self) {
        self.running
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }

    pub fn len(&self) -> usize {
        self.running.len()
    }

    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn prepare_file_rejects_symlink_without_chmodding_target() {
        let dir = std::env::temp_dir().join(format!(
            "stilra-launch-sym-{}-{}",
            std::process::id(),
            stilra_sys::time::monotonic_ns()
        ));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("target.bin");
        let link = dir.join("fake.AppImage");
        std::fs::write(&target, b"not exec").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&target, &link).unwrap();

        let mut launch = Launch::new(&link);
        launch.grant_app_image_execute = true;
        let err = launch.prepare_file().unwrap_err();
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(mode, 0o600);
    }
}
