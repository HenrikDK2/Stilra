//! The share-real sandbox environment: rebuilt from a whitelist, every session path inside the
//! sandbox, checked before each spawn (port of share_real_sandbox.py).

use crate::common::Result;
use std::path::{Component, Path, PathBuf};

/// Variables copied from the caller; everything else is dropped or set below.
const KEEP: [&str; 12] = [
    "STILRA_PROFILE",
    "WM_PROFILE",
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "TERM",
    "LD_LIBRARY_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "PYTHONPATH",
];

/// Must never reach a sandbox process: they would point at the live session.
const FORBIDDEN: [&str; 4] = [
    "PIPEWIRE_REMOTE",
    "PULSE_SERVER",
    "WAYLAND_SOCKET",
    "DISPLAY",
];

/// Paths (or bus addresses) that must resolve inside the sandbox.
const PRIVATE: [&str; 12] = [
    "XDG_RUNTIME_DIR",
    "PIPEWIRE_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "XDG_DESKTOP_PORTAL_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "DBUS_SYSTEM_BUS_ADDRESS",
    "NOTIFY_SOCKET",
];

pub fn bus_config(root: &Path) -> String {
    let root = root.display();

    format!(
        r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={root}/bus</listen>
  <servicedir>{root}/services</servicedir>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#
    )
}

pub fn bus_path(address: &str) -> Result<String> {
    let path = address
        .strip_prefix("unix:path=")
        .ok_or_else(|| format!("not a unix:path address: {address}"))?;

    Ok(path.split(',').next().unwrap_or_default().to_owned())
}

/// `XDG_DESKTOP_PORTAL_LIBEXEC` of the dev shell: the frontend and its permission store.
pub fn portal_libexec() -> Result<PathBuf> {
    std::env::var("XDG_DESKTOP_PORTAL_LIBEXEC")
        .map(PathBuf::from)
        .map_err(|_| "XDG_DESKTOP_PORTAL_LIBEXEC unset: run inside `nix develop`".into())
}

/// `share/<name>` of the Nix package providing `program` on PATH.
fn store_share(program: &str, name: &str) -> Result<String> {
    let path = std::env::var("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| format!("{program} not on PATH: run inside `nix develop`"))?;
    let resolved = std::fs::canonicalize(&found).map_err(|e| e.to_string())?;
    let package = resolved
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| format!("{} has no package root", resolved.display()))?;

    Ok(package.join("share").join(name).display().to_string())
}

pub fn build(root: &Path, pick: &str) -> Result<Vec<(String, String)>> {
    let mut env: Vec<(String, String)> = KEEP
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), std::env::var(key).ok()?)))
        .collect();
    let at = |name: &str| root.join(name).display().to_string();
    let root_text = root.display().to_string();
    let set = [
        ("HOME", root_text.clone()),
        ("XDG_RUNTIME_DIR", at("run")),
        ("PIPEWIRE_RUNTIME_DIR", at("run")),
        ("XDG_CONFIG_HOME", at("config")),
        ("XDG_STATE_HOME", at("state")),
        ("XDG_DATA_HOME", at("data")),
        ("XDG_CACHE_HOME", at("cache")),
        ("XDG_CONFIG_DIRS", at("config-dirs")),
        ("XDG_DATA_DIRS", at("data-dirs")),
        ("XDG_DESKTOP_PORTAL_DIR", at("portals")),
        (
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={root_text}/bus"),
        ),
        // No system bus in the sandbox: rtkit, logind and BlueZ lookups fail closed.
        (
            "DBUS_SYSTEM_BUS_ADDRESS",
            format!("unix:path={root_text}/no-system-bus"),
        ),
        // Stock configs from the dev shell's store paths, never /etc.
        ("PIPEWIRE_CONFIG_DIR", store_share("pipewire", "pipewire")?),
        (
            "WIREPLUMBER_CONFIG_DIR",
            store_share("wireplumber", "wireplumber")?,
        ),
        ("XDG_CURRENT_DESKTOP", "wm".into()),
        ("XDG_SESSION_TYPE", "wayland".into()),
        ("WAYLAND_DISPLAY", "wm-real".into()),
        ("WM_TEST_PORTAL_PICK", pick.into()),
    ];

    for (key, value) in set {
        env.retain(|(name, _)| name != key);
        env.push((key.to_owned(), value));
    }

    // `SHARE_REAL_PW_DEBUG=4 just share-real`: verbose libpipewire logs in every process.
    if let Ok(level) = std::env::var("SHARE_REAL_PW_DEBUG") {
        env.push(("PIPEWIRE_DEBUG".into(), level));
    }

    Ok(env)
}

/// wm's renderer variables. Both renderers compose on lavapipe, whose ICD the sandbox's private
/// XDG_DATA_DIRS hides from the Vulkan loader, so it is named from the dev shell's Mesa.
pub fn renderer(renderer: &str) -> Result<Vec<(&'static str, String)>> {
    let Ok(mesa) = std::env::var("WM_APPS_MESA") else {
        return match renderer {
            "vulkan" => Err("WM_APPS_MESA unset: run inside `nix develop`".into()),
            _ => Ok(Vec::new()),
        };
    };

    let drivers = Path::new(&mesa).join("share/vulkan/icd.d");
    let mut icds: Vec<String> = std::fs::read_dir(&drivers)
        .map_err(|e| format!("{}: {e}", drivers.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("lvp_icd") && name.ends_with(".json")
        })
        .map(|path| path.display().to_string())
        .collect();
    icds.sort();

    if icds.is_empty() {
        return Err(format!("lavapipe ICD missing under {}", drivers.display()));
    }

    let mut env = vec![("VK_DRIVER_FILES", icds.join(":"))];

    if renderer == "vulkan" {
        env.push(("WM_VK_RENDER_NODE", "0".into()));
    }

    Ok(env)
}

/// `os.path.realpath`: resolves the existing prefix, keeps the missing rest lexically.
fn real_path(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();

    while !existing.exists() {
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_owned());
                existing = parent.to_path_buf();
            }
            _ => break,
        }
    }

    let mut resolved = std::fs::canonicalize(&existing).unwrap_or(existing);

    for name in rest.into_iter().rev() {
        resolved.push(name);
    }

    resolved
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect()
}

/// Refuses to spawn unless every session path points into this sandbox.
pub fn check(root: &Path, env: &[(String, String)]) -> Result<()> {
    let live = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .map(|dir| real_path(Path::new(&dir)));
    let get = |key: &str| env.iter().find(|(name, _)| name == key).map(|(_, v)| v);

    for key in FORBIDDEN {
        if get(key).is_some() {
            return Err(format!("{key} would leak into the sandbox"));
        }
    }

    for key in PRIVATE {
        let Some(value) = get(key) else {
            if key == "NOTIFY_SOCKET" {
                continue;
            }

            return Err(format!("{key} unset in the sandbox"));
        };

        let path = if key.starts_with("DBUS_") {
            bus_path(value)?
        } else {
            value.clone()
        };
        let resolved = real_path(Path::new(&path));

        if !resolved.starts_with(root) {
            return Err(format!("{key}={value} outside {}", root.display()));
        }

        if live.as_ref().is_some_and(|live| resolved.starts_with(live)) {
            return Err(format!("{key} in live runtime dir"));
        }
    }

    Ok(())
}
