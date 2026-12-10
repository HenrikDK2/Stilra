//! Area and scenario selection of the stage-2 suite (port of bench_suite.py).

use super::Scenario;
use super::commit;

pub const MINIMAL_SAMPLES: usize = 8;
pub const NARROW: &str = "1920x1080";
pub const WIDE: &str = "5120x1440";
pub const OUTPUT_SIZES: [&str; 2] = [NARROW, WIDE];
pub const EXTERNAL_AREAS: [&str; 3] = ["swipe", "files", "panel"];
pub const AREA_ALIASES: [(&str, &str); 2] = [("blur", "effects"), ("icc", "color")];
pub const AREAS: [&str; 20] = [
    "game",
    "input",
    "compose",
    "video",
    "resize",
    "effects",
    "capture",
    "color",
    "startup",
    "idle",
    "xwayland",
    "components",
    "churn",
    "energy",
    "energy-idle",
    "multimonitor",
    "shm-upload",
    "swipe",
    "files",
    "panel",
];

pub fn area_name(name: &str) -> &str {
    AREA_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map_or(name, |(_, area)| area)
}

/// One selected row source: scenario name, effects mode and the area that owns it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Selected {
    pub name: &'static str,
    pub effects: bool,
    pub owner: &'static str,
}

pub const fn pick(name: &'static str, effects: bool, owner: &'static str) -> Selected {
    Selected {
        name,
        effects,
        owner,
    }
}

pub fn lookup(name: &str) -> Option<Scenario> {
    match name {
        "compose_cpu" => Some(commit::compose_cpu),
        "client_frames" => Some(commit::client_frames),
        other => super::more::lookup(other),
    }
}

/// Scenario of a selected row: the owning area disambiguates shared names.
pub fn lookup_pick(pick: &Selected) -> Option<Scenario> {
    if pick.owner == "multimonitor" {
        return super::multimonitor::lookup(pick.name);
    }

    lookup(pick.name)
}

/// The scenario list of `workloads(renderer)`.
pub fn workloads(renderer: &str) -> Vec<(&'static str, bool)> {
    let mut list = vec![
        ("idle", false),
        ("client_frames", false),
        ("client_frames", true),
        ("client_frames_scaled", false),
        ("drag_over_tile", true),
    ];

    if renderer == "software" {
        list.extend([
            ("keys", false),
            ("resize", false),
            ("resize", true),
            ("game", false),
            ("game_loaded", false),
        ]);
    }

    list.extend([
        ("game_fixed", false),
        ("game_fixed_loaded", false),
        ("game_fixed_input", false),
        ("game_input_idle", false),
        ("game_input_cell", false),
        ("game_input_cell_loaded", false),
    ]);

    list
}

pub fn workload_area(name: &str, effects: bool) -> &'static str {
    if name.starts_with("game") {
        return "game";
    }

    match name {
        "idle" => "idle",
        "client_frames" if effects => "effects",
        "client_frames" | "client_frames_scaled" => "compose",
        "drag_over_tile" => "effects",
        "keys" => "input",
        _ => "resize",
    }
}

pub const GPU_GAME: [&str; 2] = ["game_gpu_idle", "game_gpu_loaded"];
pub const GAME_DIAGNOSTICS: [&str; 4] = [
    "game_fixed_mapped_loaded",
    "game_input_mapped_loaded",
    "game_gpu_idle",
    "game_gpu_loaded",
];
pub const SHM_UPLOAD: [&str; 3] = ["compose_cpu", "game_fixed_loaded", "terminal_line"];

pub fn is_gpu_game(name: &str) -> bool {
    GPU_GAME.contains(&name)
}

/// Names of the scenarios an area accepts with `--only`.
pub fn scenario_names(area: Option<&str>) -> Vec<&'static str> {
    use super::tables;

    let mut names: Vec<&'static str> = match area {
        Some("xwayland") => tables::XWAYLAND_INPUT.to_vec(),
        Some("shm-upload") => SHM_UPLOAD.to_vec(),
        Some("multimonitor") => tables::MULTIMONITOR.to_vec(),
        Some("components") => tables::COMPONENTS.to_vec(),
        Some("color") => tables::COLOR.to_vec(),
        Some("startup") => tables::STARTUP.to_vec(),
        Some("energy-idle") => vec!["idle_desktop", "idle_slideshow"],
        _ => {
            let mut scenarios = workloads("software");
            scenarios.extend(GAME_DIAGNOSTICS.iter().map(|s| (*s, false)));
            let mut found: Vec<&'static str> = scenarios
                .iter()
                .filter(|(name, effects)| {
                    area.is_none() || area == Some(workload_area(name, *effects))
                })
                .map(|(name, _)| *name)
                .collect();

            if area.is_none() {
                found.extend(tables::COMPONENTS);
                found.extend(["idle_desktop", "idle_slideshow"]);
                found.extend(SHM_UPLOAD);
                found.extend(tables::XWAYLAND_INPUT);
            }

            found
        }
    };

    names.sort_unstable();
    names.dedup();

    names
}

pub fn area_accepts_selection(area: &str, names: &[String]) -> bool {
    let selectable = [
        "game",
        "color",
        "components",
        "energy-idle",
        "startup",
        "multimonitor",
        "shm-upload",
        "xwayland",
    ];
    let known = scenario_names(Some(area));

    selectable.contains(&area) && names.iter().all(|n| known.contains(&n.as_str()))
}

pub fn named(rows: &[&'static str], only: &[String], owner: &'static str) -> Vec<Selected> {
    rows.iter()
        .filter(|name| only.is_empty() || only.iter().any(|o| o == *name))
        .map(|name| pick(name, false, owner))
        .collect()
}
