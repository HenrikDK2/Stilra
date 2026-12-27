//! Read a single settled frame from the opt-in headless stress fixture.

use super::{Duration, Instant, Result, Session};
use std::collections::BTreeMap;
use std::fs;

pub(super) const ROLES: &[&str] = &[
    "panel",
    "wallpaper",
    "files",
    "stilra-task-manager",
    "image-viewer",
    "stilra-seek",
    "screenshot",
    "osd-power",
    "osd",
    "osd-microphone",
    "notifications",
    "stilra-ssh-askpass",
    "terminal-fixture",
    "foot",
    "firefox",
    "firefox-esr",
    "firefox-default",
    "org.mozilla.firefox",
    "stilra-polkit",
    "wm-access",
    "wm-share",
    "stilra-network-secret",
    "stilra-keyring-prompt",
];

#[derive(Debug, PartialEq, Clone, Copy)]
pub(super) struct Window {
    pub workspace: i64,
    pub rect: [i64; 4],
    pub floating: bool,
    pub fullscreen: bool,
}

#[derive(Default, Debug)]
pub(super) struct Scene {
    pub frame: i64,
    pub workspace: i64,
    pub focus: i64,
    pub group: i64,
    pub lock: i64,
    pub private: bool,
    pub shares: i64,
    pub recording: bool,
    pub screenshot: bool,
    pub windows: BTreeMap<i64, Window>,
    pub popup: Option<i64>,
    pub panel_width: i64,
    pub visible: BTreeMap<&'static str, (i64, i64)>,
}

const DEFAULT_CONFIG: &str = "packages/stilra-wm/settings/src/config/default.conf";

pub(super) fn spec() -> Result<String> {
    let keys = desktop_keys()?;

    Ok(format!(
        "{}|{}",
        ROLES.join(","),
        keys.keys().cloned().collect::<Vec<_>>().join(",")
    ))
}

// Read fixtures from the checkout being measured, even when reusing the bench binary.
pub(super) fn defaults() -> Result<&'static str> {
    static DEFAULTS: std::sync::OnceLock<Result<String>> = std::sync::OnceLock::new();
    let read = DEFAULTS.get_or_init(|| {
        std::fs::read_to_string(crate::common::repo::root().join(DEFAULT_CONFIG))
            .map_err(|error| format!("{DEFAULT_CONFIG}: {error}"))
    });

    read.as_deref().map_err(Clone::clone)
}

pub(super) fn desktop_keys() -> Result<BTreeMap<String, &'static str>> {
    let entries = defaults()?
        .split_once("keybinds {")
        .and_then(|(_, rest)| rest.split_once('}'))
        .ok_or_else(|| format!("{DEFAULT_CONFIG}: no keybinds block"))?
        .0;

    Ok(entries
        .lines()
        .filter_map(|row| row.split_once('='))
        .map(|(combo, action)| (combo.trim().replace("Mod+", "Super+"), action.trim()))
        .chain([("Alt+Tab".into(), "window next")])
        .collect())
}

fn parse(data: &str) -> Result<Scene> {
    let mut scene = Scene::default();
    let mut bindings = false;
    for row in data.lines() {
        let (kind, fields) = row.split_once(' ').ok_or("short scene row")?;
        let values = fields
            .split_whitespace()
            .map(str::parse::<i64>)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        match (kind, values.as_slice()) {
            (
                "scene",
                &[
                    frame,
                    workspace,
                    focus,
                    group,
                    lock,
                    private,
                    shares,
                    recording,
                ],
            ) => {
                scene.frame = frame;
                scene.workspace = workspace;
                scene.focus = focus;
                scene.group = group;
                scene.lock = lock;
                scene.private = private != 0;
                scene.shares = shares;
                scene.recording = recording != 0;
            }
            ("window", &[id, workspace, x, y, w, h, floating, fullscreen]) => {
                scene.windows.insert(
                    id,
                    Window {
                        workspace,
                        rect: [x, y, w, h],
                        floating: floating != 0,
                        fullscreen: fullscreen != 0,
                    },
                );
            }
            ("visible", &[index, id, generation]) if id > 0 && generation > 0 => {
                let name = ROLES.get(index as usize).ok_or("unknown visible role")?;
                scene.visible.insert(name, (id, generation));
            }
            ("capture", &[1]) => scene.screenshot = true,
            ("panel", &[width]) => scene.panel_width = width,
            ("popup", &[id]) => scene.popup = Some(id),
            ("bindings", &[0, 0]) => bindings = true,
            ("bindings", &[missing, extra]) => {
                return Err(format!(
                    "default shortcut drift: {missing} missing, {extra} extra"
                ));
            }
            _ => return Err(format!("bad scene row {row}")),
        }
    }
    if !bindings || scene.workspace == 0 {
        return Err("missing stress scene or binding evidence".into());
    }
    Ok(scene)
}

pub(super) fn wait(session: &Session, what: &str, ready: impl Fn(&Scene) -> bool) -> Result<Scene> {
    wait_for(session, what, Duration::from_secs(8), ready)
}

pub(super) fn wait_for(
    session: &Session,
    what: &str,
    timeout: Duration,
    ready: impl Fn(&Scene) -> bool,
) -> Result<Scene> {
    let path = session.join("frame");
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        crate::frame::signal(session.wm_pid, "USR1")?;
        while !path.exists() {
            if Instant::now() >= deadline {
                return Err(format!("{what}: no settled headless dump"));
            }
            std::thread::sleep(Duration::from_micros(250));
        }
        let text =
            fs::read_to_string(&path).map_err(|e| format!("stress fixture unavailable: {e}"))?;
        let scene = parse(&text)?;
        if ready(&scene) {
            return Ok(scene);
        }
        if Instant::now() >= deadline {
            return Err(format!("{what}: last scene {scene:?}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scenes_require_registry_parity_and_committed_surfaces() {
        let scene = "scene 9 2 3 0 0 0 0 0\nvisible 2 3 1\nbindings 0 0";
        let snapshot = parse(scene).unwrap();
        assert_eq!(snapshot.visible["files"], (3, 1));
        for broken in ["bindings 0 1", "bindings 1 0", ""] {
            assert!(parse(&scene.replace("bindings 0 0", broken)).is_err());
        }
        assert!(parse(&scene.replace("visible 2 3 1", "visible 2 3 0")).is_err());
    }
}
