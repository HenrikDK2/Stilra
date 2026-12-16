//! Environment of a private compositor session.

use std::path::Path;
use std::sync::OnceLock;

static OPT: OnceLock<String> = OnceLock::new();

/// Optimization mask (`STILRA_OPT` syntax) every session of this run passes to wm and clients.
/// Sessions clear the environment, so it travels as an argument (`bench-stress --opt`).
pub fn set_opt(mask: &str) {
    let _ = OPT.set(mask.to_owned());
}

/// The mask given to [`set_opt`], if any.
pub fn opt() -> Option<&'static str> {
    OPT.get().map(String::as_str)
}

pub fn base_env(path: &Path) -> Vec<(String, Option<String>)> {
    let some = |k: &str, v: String| (k.to_owned(), Some(v));
    let p = path.display();
    let mut env = vec![
        some("HOME", p.to_string()),
        some("XDG_RUNTIME_DIR", p.to_string()),
        some("WAYLAND_DISPLAY", "wm-test".into()),
        some("SHELL", "/bin/sh".into()),
        some("XDG_CONFIG_HOME", format!("{p}/config")),
        some("XDG_CACHE_HOME", format!("{p}/cache")),
        some("XDG_DATA_HOME", format!("{p}/data")),
        some("XDG_STATE_HOME", format!("{p}/state")),
        some("XDG_PICTURES_DIR", format!("{p}/pictures")),
        some(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={p}/session-bus"),
        ),
        some(
            "DBUS_SYSTEM_BUS_ADDRESS",
            format!("unix:path={p}/system-bus"),
        ),
        some("PULSE_SERVER", format!("unix:{p}/pulse")),
        some("WM_PANEL_BACKLIGHT_ROOT", format!("{p}/backlight")),
        // Flows run without wm-portal, with direct capture allowed, settled frames, no idle
        // stages and no companions unless a bench opts in.
        some("WM_PORTAL", String::new()),
        some("WM_TEST_SHARE_DIRECT", "allow".into()),
        some("WM_TEST_ANIMATIONS", "off".into()),
        some("WM_TEST_IDLE", "off".into()),
        some("WM_TEST_COMPANIONS", "off".into()),
    ];

    for name in [
        "WM_TERMINAL",
        "WM_LAUNCHER",
        "WAYLAND_DEBUG",
        "STILRA_DEFAULT_CONFIG",
        "STILRA_LOG_DIR",
    ] {
        env.push((name.into(), None));
    }

    if let Some(mask) = opt() {
        env.push(("STILRA_OPT".into(), Some(mask.into())));
    }

    env.extend(["WAYLAND_SOCKET", "DISPLAY"].map(|n| (n.to_owned(), None)));

    env
}
