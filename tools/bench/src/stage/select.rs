//! Rows of one size and renderer: the `selected_workloads` of bench_suite.py.

use super::suite::{
    GAME_DIAGNOSTICS, GPU_GAME, NARROW, SHM_UPLOAD, Selected, WIDE, named, pick, workload_area,
    workloads,
};

use super::tables;

/// What a selection needs to know about the request.
pub struct Query<'a> {
    pub size: &'a str,
    pub renderer: &'a str,
    pub full: bool,
    pub area: Option<&'a str>,
    pub only: &'a [String],
    pub render_node: bool,
}

impl Query<'_> {
    fn has(&self, name: &str) -> bool {
        self.only.iter().any(|o| o == name)
    }

    fn is(&self, area: &str) -> bool {
        self.area == Some(area)
    }
}

fn fixed_area(query: &Query) -> Option<Vec<Selected>> {
    match query.area? {
        "shm-upload" => Some(named(&SHM_UPLOAD, query.only, "shm-upload")),
        "capture" => Some(named(
            &[
                "capture_copy",
                "capture_sealed",
                "capture_window",
                "short_idle",
            ],
            query.only,
            "capture",
        )),
        "multimonitor" => Some(named(&tables::MULTIMONITOR_RUN, query.only, "multimonitor")),
        "components" => Some(named(&tables::FRAME_SCENARIOS, query.only, "components")),
        _ => None,
    }
}

/// Rows before the generic ones; `true` means the selection is complete.
fn leading(query: &Query, out: &mut Vec<Selected>) -> bool {
    if query.is("game") && query.only.is_empty() && query.render_node {
        out.extend(GPU_GAME.iter().map(|n| pick(n, false, "game")));

        if !query.full {
            return true;
        }
    }

    if !query.only.is_empty() && matches!(query.area, None | Some("xwayland")) {
        let wanted = tables::XWAYLAND_INPUT.iter().filter(|n| query.has(n));
        out.extend(wanted.map(|n| pick(n, false, "xwayland")));
    }

    if query.is("xwayland") {
        if query.only.is_empty() {
            out.extend([
                pick("mixed_xwayland", false, "xwayland"),
                pick("xwayland_idle", false, "xwayland"),
            ]);

            if tables::on_path("vkcube") {
                out.push(pick("xwayland_cadence", false, "xwayland"));
            }
        }

        return true;
    }

    if query.is("idle") {
        out.push(pick("desktop_idle", false, "idle"));

        return true;
    }

    if query.is("color") || (query.area.is_none() && !query.only.is_empty()) {
        let wanted = tables::COLOR
            .iter()
            .filter(|n| query.only.is_empty() || query.has(n));
        out.extend(wanted.map(|n| pick(n, false, "color")));

        return query.is("color");
    }

    false
}

fn energy_idle(query: &Query) -> Vec<Selected> {
    let mut out = Vec::new();

    if query.size == NARROW && (query.only.is_empty() || query.has("idle_desktop")) {
        out.push(pick("idle_desktop", false, "energy-idle"));
    }

    if query.only.is_empty() || query.has("idle_slideshow") {
        out.push(pick("idle_slideshow", false, "energy-idle"));
    }

    out
}

fn whole_area(query: &Query) -> Option<Vec<Selected>> {
    let owned = |names: &[&'static str], owner: &'static str| {
        names
            .iter()
            .map(|n| pick(n, false, owner))
            .collect::<Vec<_>>()
    };

    match query.area? {
        "churn" => Some(if query.size == NARROW {
            owned(&["churn"], "churn")
        } else {
            Vec::new()
        }),
        "energy" => Some(owned(
            &["short_idle", "cursor", "blink", "video", "typing"],
            "energy",
        )),
        "energy-idle" => Some(energy_idle(query)),
        "video" => Some(vec![
            pick("video_scaled", false, "video"),
            pick("compose_cpu", false, "video"),
            pick("compose_cpu", true, "video"),
            pick("short_idle", false, "video"),
        ]),
        "startup" => Some(named(&tables::STARTUP, query.only, "startup")),
        "input" => {
            let mut rows = vec!["keys", "motion_delivery"];
            rows.extend(tables::FLIP);
            rows.push("short_idle");

            Some(owned(&rows, "input"))
        }
        "resize" => Some(vec![
            pick("resize", false, "resize"),
            pick("resize", true, "resize"),
        ]),
        _ => None,
    }
}

/// The `only`/`--full` rows from the generic workload list.
fn listed(query: &Query, out: &mut Vec<Selected>) {
    if !query.only.is_empty() && matches!(query.area, None | Some("game")) {
        out.extend(
            GAME_DIAGNOSTICS
                .iter()
                .filter(|n| query.has(n))
                .map(|n| pick(n, false, "game")),
        );
    }

    if query.only.is_empty() && !query.full {
        return;
    }

    for (name, effects) in workloads(query.renderer) {
        let owner = workload_area(name, effects);
        let promoted = query.only.is_empty()
            && name == "client_frames"
            && (query.size == WIDE || query.renderer == "software");
        let name = if promoted { "compose_cpu" } else { name };

        if (query.only.is_empty() || query.has(name)) && (query.area.is_none() || query.is(owner)) {
            out.push(pick(name, effects, owner));
        }
    }
}

/// The software rows every default report carries.
fn default_rows(query: &Query) -> Vec<Selected> {
    let mut rows = vec![pick("compose_cpu", false, "compose")];

    if query.size == WIDE {
        rows.extend([
            pick("game_fixed_loaded", false, "game"),
            pick("game_fixed_input", false, "game"),
        ]);
    }

    if query.full || query.size == WIDE {
        rows.push(pick("capture_copy", false, "capture"));
    }

    if query.size == NARROW {
        rows.extend([
            pick("keys", false, "input"),
            pick("motion", false, "input"),
            pick("cold_start", false, "startup"),
            pick("short_idle", false, "idle"),
        ]);
    }

    if query.full && query.size == WIDE {
        rows.push(pick("cold_start", false, "startup"));
    }

    if query.is("effects") {
        rows.push(pick("compose_cpu", true, "effects"));
    }

    let legacy = [
        "game_fixed_loaded",
        "game_fixed_input",
        "keys",
        "short_idle",
    ];
    rows.retain(|row| !(query.full && (legacy.contains(&row.name) || row.name == "compose_cpu")));
    rows.retain(|row| query.area.is_none() || query.is(row.owner));

    rows
}

pub fn selected(query: &Query) -> Vec<Selected> {
    if let Some(rows) = fixed_area(query) {
        return rows;
    }

    let mut out = Vec::new();

    if leading(query, &mut out) {
        return out;
    }

    if let Some(rows) = whole_area(query) {
        return rows;
    }

    listed(query, &mut out);

    if !query.only.is_empty() {
        return out;
    }

    if query.is("effects") && !query.full {
        out.push(pick("drag_over_tile", true, "effects"));
        out.push(pick("short_idle", true, "effects"));
    }

    if query.renderer == "vulkan" {
        if query.size == WIDE && query.is("compose") && !query.full {
            out.push(pick("compose_cpu", false, "compose"));
        }

        return out;
    }

    out.extend(default_rows(query));

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(
        size: &str,
        renderer: &str,
        full: bool,
        area: Option<&str>,
    ) -> Vec<(&'static str, bool)> {
        let q = Query {
            size,
            renderer,
            full,
            area,
            only: &[],
            render_node: false,
        };

        selected(&q).iter().map(|r| (r.name, r.effects)).collect()
    }

    #[test]
    fn compose_default_runs_compose_cpu_per_size_and_renderer() {
        let compose = Some("compose");
        assert_eq!(
            rows(NARROW, "software", false, compose),
            [("compose_cpu", false)]
        );
        assert_eq!(
            rows(WIDE, "software", false, compose),
            [("compose_cpu", false)]
        );
        assert!(rows(NARROW, "vulkan", false, compose).is_empty());
        assert_eq!(
            rows(WIDE, "vulkan", false, compose),
            [("compose_cpu", false)]
        );
    }

    #[test]
    fn no_area_wide_has_every_default_row() {
        let all = rows(WIDE, "software", false, None);
        assert_eq!(all.len(), 4);
        assert_eq!(all[3].0, "capture_copy");
    }

    #[test]
    fn full_effects_runs_the_listed_rows_and_drops_the_legacy_ones() {
        let all = rows(NARROW, "software", true, Some("effects"));
        assert!(all.contains(&("compose_cpu", true)));
        assert!(all.contains(&("drag_over_tile", true)));
        assert!(!all.iter().any(|r| r.0 == "keys" || r.0 == "short_idle"));
    }

    #[test]
    fn only_lists_just_the_named_rows() {
        let only = vec!["game_fixed".to_owned()];
        let q = Query {
            size: NARROW,
            renderer: "software",
            full: false,
            area: None,
            only: &only,
            render_node: false,
        };

        let rows = selected(&q);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].owner, "game");
    }
}
