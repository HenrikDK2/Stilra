//! `--persist`: `white` and `gamut` go to the per-monitor state file
//! (`$XDG_STATE_HOME/stilra/monitors/<identity>`), never to the config, which may be
//! read-only. `hdr = yes|no` still edits the `output NAME { }` block.
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use stilra_display::{MAX_STATE_BYTES, MonitorId, MonitorState};

/// `$XDG_STATE_HOME/stilra/monitors`.
pub fn directory() -> Option<PathBuf> {
    stilra_os_api::xdg::state_home().map(|home| home.join("stilra/monitors"))
}

/// State file of monitor `id`.
pub fn path(id: &MonitorId) -> Option<PathBuf> {
    directory().map(|dir| dir.join(id.as_str()))
}

/// The remembered state of `id`. A missing file is empty; a corrupt one is ignored with
/// one log line per file and process.
pub fn load(id: &MonitorId) -> MonitorState {
    let Some(path) = path(id) else {
        return MonitorState::default();
    };

    match read(&path) {
        Ok(state) => state.unwrap_or_default(),
        Err(error) => {
            static WARNED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
            let first = WARNED
                .get_or_init(Mutex::default)
                .lock()
                .is_ok_and(|mut warned| warned.insert(path.clone()));

            if first {
                stilra_log::warn!("monitor", "ignoring state {}: {error}", path.display());
            }

            MonitorState::default()
        }
    }
}

/// Failure while reading or writing a per-monitor state file.
#[derive(Debug)]
pub enum PersistError {
    MissingStateDir,
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    NotUtf8(std::string::FromUtf8Error),
    Parse(stilra_display::MonitorStateError),
}

impl std::fmt::Display for PersistError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingStateDir => {
                out.write_str("no $XDG_STATE_HOME or $HOME to keep monitor state in")
            }
            Self::Io { path, source } => write!(out, "{}: {source}", path.display()),
            Self::NotUtf8(_) => out.write_str("not UTF-8"),
            Self::Parse(source) => write!(out, "{source}"),
        }
    }
}

impl std::error::Error for PersistError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::NotUtf8(source) => Some(source),
            Self::Parse(source) => Some(source),
            Self::MissingStateDir => None,
        }
    }
}

fn read(path: &std::path::Path) -> Result<Option<MonitorState>, PersistError> {
    use std::io::Read;

    let io_error = |source| PersistError::Io {
        path: path.to_path_buf(),
        source,
    };
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(error)),
    };

    let mut bytes = Vec::new();
    file.take(MAX_STATE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;

    let text = String::from_utf8(bytes).map_err(PersistError::NotUtf8)?;

    MonitorState::parse(&text)
        .map(Some)
        .map_err(PersistError::Parse)
}

/// Read-modify-write the state of `id`; returns the file written. A corrupt file is replaced.
pub fn update(
    id: &MonitorId,
    change: impl FnOnce(&mut MonitorState),
) -> Result<PathBuf, PersistError> {
    let path = path(id).ok_or(PersistError::MissingStateDir)?;
    let _stall = stilra_log::StallGuard::start("monitor", "persist-state", 100);
    let mut state = match read(&path) {
        Ok(state) => state.unwrap_or_default(),
        Err(error) => {
            stilra_log::warn!("monitor", "replacing state {}: {error}", path.display());
            MonitorState::default()
        }
    };
    change(&mut state);
    let text = state.render();
    let failed = |source: std::io::Error| PersistError::Io {
        path: path.clone(),
        source,
    };

    std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(failed)?;
    stilra_os_api::AtomicWrite::private(&path)
        .write_with(|file| std::io::Write::write_all(file, text.as_bytes()))
        .map_err(failed)?;

    Ok(path)
}
