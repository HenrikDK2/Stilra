use std::{fmt::Write as _, fs::File, io};

use super::{LOGGER, directory, rotation};

/// Open the append-only file for combined app output, rotating it at launch if
/// it exceeds 2 MiB. The file remains writable after the launcher exits.
/// Returns `None` if persistent logging is inactive.
///
/// ```no_run
/// let _logs = stilra_log::init("launcher");
/// let mut command = std::process::Command::new("editor");
/// if let Some(output) = stilra_log::capture_app_output("editor")? {
///     command.stdout(output.try_clone()?).stderr(output);
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn capture_app_output(app_id: &str) -> io::Result<Option<File>> {
    if LOGGER
        .get()
        .and_then(|logger| logger.sender.as_ref())
        .is_none()
    {
        return Ok(None);
    }

    let apps = directory()
        .ok_or_else(|| io::Error::other("no state directory"))?
        .join("apps");
    rotation::create_directory(&apps)?;

    rotation::open_at_launch(&apps, &file_name(app_id)).map(Some)
}

fn file_name(app_id: &str) -> String {
    let mut name = String::new();

    for byte in app_id.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');

        if safe || (byte == b'.' && !name.is_empty()) {
            name.push(char::from(byte));
        } else {
            let _ = write!(name, "%{byte:02X}");
        }

        if name.len() >= 240 {
            break;
        }
    }

    if name.is_empty() {
        name.push_str("app");
    }

    name
}
