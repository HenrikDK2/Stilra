use std::{fmt::Write as _, fs::File, io};

use super::{LOGGER, directory, rotation};

/// Open the append-only file for combined app output. Trim this app’s output above 2 MiB.
/// Idle cleanup handles other apps. The file remains writable after the launcher exits.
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
    open(&apps, app_id).map(Some)
}
fn open(apps: &std::path::Path, app_id: &str) -> io::Result<File> {
    rotation::create_directory(apps)?;
    rotation::open_at_launch(apps, &file_name(app_id))
}

/// Trim the output of running apps that outgrew 2 MiB since they were launched. Blocks on the
/// disk: call it off the main thread, at a moment that is awake anyway.
///
/// ```no_run
/// std::thread::spawn(stilra_log::trim_app_output);
/// ```
pub fn trim_app_output() -> io::Result<()> {
    let Some(apps) = directory().map(|logs| logs.join("apps")) else {
        return Ok(());
    };

    match rotation::trim_all(&apps) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn file_name(app_id: &str) -> String {
    let mut name = String::new();

    for byte in app_id.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');

        if safe || (byte == b'.' && !name.is_empty()) {
            name.push(char::from(byte));
        } else {
            let _ok = write!(name, "%{byte:02X}").is_ok();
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

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn launch_leaves_unrelated_rotation_for_idle() {
    let root = std::env::temp_dir().join(format!("log-launch-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let large = root.join("other.log");
    std::fs::write(&large, vec![1; 3 << 20]).unwrap();
    open(&root, "editor").unwrap();
    assert_eq!(std::fs::metadata(&large).unwrap().len(), 3 << 20);
    rotation::trim_all(&root).unwrap();
    assert_eq!(std::fs::metadata(&large).unwrap().len(), 0);
    std::fs::remove_dir_all(root).unwrap();
}
