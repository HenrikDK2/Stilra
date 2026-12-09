//! `--persist`: `white` and `gamut` go to the per-monitor state file
//! (`$XDG_STATE_HOME/stilra/monitors/<identity>`), never to the config, which may be
//! read-only. `hdr = yes|no` still edits the `output NAME { }` block.
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use stilra_display::{MAX_STATE_BYTES, MonitorId, MonitorState};

/// `$XDG_STATE_HOME/stilra/monitors`.
pub(crate) fn directory() -> Option<PathBuf> {
    stilra_os::xdg::state_home().map(|home| home.join("stilra/monitors"))
}

/// State file of monitor `id`.
pub(crate) fn path(id: &MonitorId) -> Option<PathBuf> {
    directory().map(|dir| dir.join(id.as_str()))
}

/// The remembered state of `id`. A missing file is empty; a corrupt one is ignored with
/// one log line per file and process.
pub(crate) fn load(id: &MonitorId) -> MonitorState {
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

fn read(path: &std::path::Path) -> Result<Option<MonitorState>, String> {
    use std::io::Read;

    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };

    let mut bytes = Vec::new();
    file.take(MAX_STATE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;

    let text = String::from_utf8(bytes).map_err(|_| "not UTF-8".to_owned())?;

    MonitorState::parse(&text).map(Some)
}

/// Read-modify-write the state of `id`; returns the file written. A corrupt file is replaced.
pub(crate) fn update(
    id: &MonitorId,
    change: impl FnOnce(&mut MonitorState),
) -> Result<PathBuf, String> {
    let path = path(id).ok_or("no $XDG_STATE_HOME or $HOME to keep monitor state in")?;
    let mut state = read(&path).ok().flatten().unwrap_or_default();
    change(&mut state);
    let text = state.render();
    let failed = |error: std::io::Error| format!("{}: {error}", path.display());

    std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(failed)?;
    stilra_os::AtomicWrite::private(&path)
        .write_with(|file| std::io::Write::write_all(file, text.as_bytes()))
        .map_err(failed)?;

    Ok(path)
}

pub(super) fn set_hdr(text: &str, output: &str, mode: wm_core::config::HdrMode) -> String {
    set(text, output, "hdr", mode.name())
}

fn set(text: &str, output: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();

    let Some(open) = lines.iter().position(|line| opens_block(line, output)) else {
        let mut out = text.to_owned();

        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }

        let head = if output.is_empty() {
            "output".to_owned()
        } else {
            format!("output {output}")
        };

        out.push_str(&format!("{head} {{\n    {name} = {value}\n}}\n"));
        return out;
    };

    let close = lines[open..]
        .iter()
        .position(|line| line.trim() == "}")
        .map_or(lines.len(), |at| open + at);

    if let Some(at) = (open + 1..close).find(|&at| key(&lines[at]) == Some(name)) {
        let indent: String = lines[at]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        lines[at] = format!("{indent}{name} = {value}");
    } else {
        lines.insert(open + 1, format!("    {name} = {value}"));
    }

    let mut out = lines.join("\n");
    out.push('\n');

    out
}

fn key(line: &str) -> Option<&str> {
    line.split('=')
        .next()
        .map(str::trim)
        .filter(|key| !key.starts_with('#'))
}

fn opens_block(line: &str, output: &str) -> bool {
    let mut words = line.split_whitespace();
    let name = if output.is_empty() { "{" } else { output };

    words.next() == Some("output")
        && words.next().map(|word| word.trim_matches('"')) == Some(name)
        && line.trim_end().ends_with('{')
}
