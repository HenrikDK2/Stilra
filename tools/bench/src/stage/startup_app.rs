//! Program and environment of one real application launch of the startup benchmark.

use super::build::STARTUP_BINARIES;
use super::kids::which;
use super::session::Session;
use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};

pub fn env_value(session: &Session, name: &str) -> Result<String> {
    session
        .env
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .ok_or_else(|| format!("{name} is not set in the session"))
}

/// Program, arguments and extra environment of one application launch.
pub type Launch = (PathBuf, Vec<String>, Vec<(String, String)>);

pub fn application(session: &Session, command: &[&str]) -> Result<Launch> {
    let mesa = std::env::var("WM_APPS_MESA").map_err(|_| "WM_APPS_MESA is not set")?;
    let mesa = Path::new(&mesa);
    let pair = |name: &str, value: String| (name.to_owned(), value);
    let mut env = vec![
        pair("GDK_BACKEND", "wayland".into()),
        pair("QT_QPA_PLATFORM", "wayland".into()),
        pair("MOZ_ENABLE_WAYLAND", "1".into()),
        pair("NO_AT_BRIDGE", "1".into()),
        pair(
            "__EGL_VENDOR_LIBRARY_FILENAMES",
            mesa.join("share/glvnd/egl_vendor.d/50_mesa.json")
                .display()
                .to_string(),
        ),
        pair(
            "LIBGL_DRIVERS_PATH",
            mesa.join("lib/dri").display().to_string(),
        ),
    ];
    let render_nodes = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("renderD"));

    if !render_nodes {
        env.push(pair("LIBGL_ALWAYS_SOFTWARE", "1".into()));
    }

    let (executable, rest) = command.split_first().ok_or("empty command")?;
    let mut args: Vec<String> = rest.iter().map(|a| (*a).to_owned()).collect();

    let program = if STARTUP_BINARIES.contains(executable) {
        session.bench.with_file_name(executable)
    } else if *executable == "firefox" {
        let profile = Path::new(&env_value(session, "XDG_CACHE_HOME")?).join("firefox");
        fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
        fs::write(
            profile.join("user.js"),
            "user_pref(\"browser.aboutwelcome.enabled\", false);\n\
             user_pref(\"browser.shell.checkDefaultBrowser\", false);\n",
        )
        .map_err(|e| e.to_string())?;
        let page = profile.join("startup.html");
        fs::write(
            &page,
            "<body style='background: green'><h1>Startup</h1></body>",
        )
        .map_err(|e| e.to_string())?;
        args.extend([
            "--kiosk".to_owned(),
            "--profile".to_owned(),
            profile.display().to_string(),
            file_url(&page),
        ]);
        which("firefox").unwrap_or_else(|| PathBuf::from("firefox"))
    } else {
        which(executable).unwrap_or_else(|| PathBuf::from(*executable))
    };

    Ok((program, args, env))
}

const FILE_SCHEME: &str = "file://";

/// File URL of an absolute path, percent-encoded like Python's `Path.as_uri`.
fn file_url(path: &Path) -> String {
    let mut url = FILE_SCHEME.to_owned();

    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'/' | b'_' | b'.' | b'-' | b'~' => url.push(char::from(*byte)),
            byte if byte.is_ascii_alphanumeric() => url.push(char::from(*byte)),
            byte => url.push_str(&format!("%{byte:02X}")),
        }
    }

    url
}
