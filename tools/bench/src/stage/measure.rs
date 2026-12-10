//! The stage-2 measurement loop: sizes x renderers x scenarios, one JSON row per operation.

use super::Ctx;
use super::report::{stats, text};
use super::resources::Window;
use super::select::{Query, selected};
use super::suite::{OUTPUT_SIZES, Selected, is_gpu_game, lookup_pick};
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::Path;
use std::time::Instant;

const STARTUP_SAMPLES: usize = 4;
const MAX_CYCLES: usize = 8;
const EFFECTS: &str = "window {\n opacity = 80%\n blur = 20\n}\n";
const KEEP_WALLPAPER_AREAS: [&str; 6] =
    ["color", "idle", "effects", "startup", "components", "video"];
const GAME_OPERATIONS: [&str; 3] = ["virtual key->flip", "commit->flip", "flip interval"];
const FIXED_GAME_CPU: [&str; 3] = [
    "Fixed game commit->flip (CPU load)",
    "Fixed game flip interval (CPU load)",
    "Fixed game virtual key->flip (CPU load)",
];
const MISSED_FLIP_NS: f64 = 8_334_000.0;

/// What one run measures.
pub struct Plan<'a> {
    pub renderers: &'a [&'a str],
    pub count: usize,
    pub repeats: usize,
    pub only: &'a [String],
    pub full: bool,
    pub area: Option<&'a str>,
    pub first: usize,
    pub sizes: &'a [String],
    pub gpu_dmabuf: bool,
}

impl Plan<'_> {
    fn expanded(&self) -> bool {
        self.full || !self.only.is_empty()
    }
}

/// One cell of the matrix: repeat, size and renderer.
struct Cell<'a> {
    run: usize,
    size: &'a str,
    renderer: &'a str,
}

type Emitted = Vec<(String, Vec<f64>, Vec<(String, Json)>)>;

fn default_game_row(operation: &str) -> bool {
    FIXED_GAME_CPU.contains(&operation)
        || GAME_OPERATIONS.iter().any(|op| {
            ["", " (CPU load)"]
                .iter()
                .any(|load| operation == format!("Fixed game {op} (GPU DMA-BUF){load}"))
        })
}

fn workload_settings(name: &str, effects: bool, owner: &str) -> String {
    let settings = if effects { EFFECTS } else { "" };

    if owner == "effects" {
        return format!("wallpaper = off\n{settings}");
    }

    // Fractional scale forces composition in the fixed scanout row.
    if owner == "shm-upload" && name != "game_fixed_loaded" {
        return format!("{settings}output {{\n scale = 1.15\n}}\n");
    }

    settings.to_owned()
}

fn num(value: usize) -> Json {
    Json::Num(value as f64)
}

/// Run one scenario inside its scoped environment and collect its operations with resources.
fn run_scenario(ctx: &mut Ctx, plan: &Plan, pick: &Selected) -> Result<Emitted> {
    let scenario =
        lookup_pick(pick).ok_or_else(|| format!("scenario {} is not ported", pick.name))?;
    ctx.window = (pick.owner != "startup").then(|| Window::new(pick.owner == "energy"));
    let mut scoped = Vec::new();
    let keep = plan.expanded() || KEEP_WALLPAPER_AREAS.contains(&pick.owner);

    if pick.owner == "shm-upload" || is_gpu_game(pick.name) || !keep {
        scoped.push("WM_BENCH_WALLPAPER");
        ctx.set("WM_BENCH_WALLPAPER", "synthetic-none");
    }

    if pick.owner == "video" {
        scoped.extend(["WM_BENCH_CONTENT", "WM_BENCH_DAMAGE"]);
        ctx.set("WM_BENCH_CONTENT", "video");
        ctx.set("WM_BENCH_DAMAGE", "full");
    }

    let start = Instant::now();
    let results = scenario(ctx, plan.count);

    for name in scoped {
        ctx.vars.remove(name);
    }

    eprintln!("bench row: {:.3}s", start.elapsed().as_secs_f64());
    let window = ctx.window.take();
    let resources = |w: &Option<Window>| w.as_ref().map(|w| w.metrics.clone()).unwrap_or_default();
    let mut emitted: Emitted = results?
        .into_iter()
        .map(|(operation, samples)| (operation, samples, resources(&window)))
        .collect();

    if let Some(window) = &window {
        let idle = window.companions.iter();
        emitted.extend(idle.map(|(n, w)| (format!("Idle {n}"), Vec::new(), w.metrics.clone())));
    }

    Ok(emitted)
}

fn expected_samples(plan: &Plan, pick: &Selected, operation: &str) -> usize {
    let mut expected = if pick.name == "cold_start" {
        STARTUP_SAMPLES
    } else {
        plan.count
    };

    if pick.name == "churn" {
        expected = expected.min(MAX_CYCLES);
    }

    let single = operation.ends_with("CPU/frame")
        || operation.ends_with("CPU/event")
        || operation == "Xwayland cold connect/frame";

    if single { 1 } else { expected }
}

fn row_json(
    cell: &Cell,
    pick: &Selected,
    operation: &str,
    samples: &[f64],
    resources: Vec<(String, Json)>,
) -> Json {
    let mut fields = vec![
        ("operation".to_owned(), text(operation)),
        ("area".into(), text(pick.owner)),
        ("size".into(), text(cell.size)),
        ("renderer".into(), text(cell.renderer)),
        (
            "effects".into(),
            text(if pick.effects { "on" } else { "off" }),
        ),
        ("run".into(), num(cell.run)),
        (
            "latency_ns".into(),
            if samples.is_empty() {
                Json::Null
            } else {
                stats(samples)
            },
        ),
    ];
    fields.extend(resources);

    if operation.starts_with("Fixed game flip interval") {
        let missed = samples.iter().filter(|gap| **gap > MISSED_FLIP_NS).count();
        fields.push(("missed".into(), num(missed)));
    }

    Json::Obj(fields)
}

fn rows_of(plan: &Plan, cell: &Cell, pick: &Selected, emitted: Emitted) -> Result<Vec<Json>> {
    let mut rows = Vec::new();

    for (operation, samples, resources) in emitted {
        let idle =
            operation == "Idle" || operation == "Xwayland idle" || operation.starts_with("Idle ");
        let bad = samples.len() != expected_samples(plan, pick, &operation)
            || samples.iter().any(|s| *s < 0.0);

        if pick.owner != "energy" && !idle && bad {
            return Err(format!("{operation}: invalid sample count or latency"));
        }

        if pick.owner == "game" && !(plan.expanded() || default_game_row(&operation)) {
            continue;
        }

        rows.push(row_json(cell, pick, &operation, &samples, resources));
    }

    Ok(rows)
}

/// Every row of the plan, in measurement order.
pub fn measure(ctx: &mut Ctx, config: &Path, plan: &Plan) -> Result<Vec<Json>> {
    let mut rows = Vec::new();
    let node = Path::new("/dev/dri/renderD128").exists();
    let wanted = |size: &&&str| plan.sizes.is_empty() || plan.sizes.iter().any(|s| s == **size);

    for run in plan.first..=plan.repeats {
        for size in OUTPUT_SIZES.iter().filter(wanted) {
            ctx.size = (*size).to_owned();

            for renderer in plan.renderers {
                ctx.set("WM_BENCH_RENDERER", renderer);
                let cell = Cell {
                    run,
                    size,
                    renderer,
                };

                let query = Query {
                    size,
                    renderer,
                    full: plan.full,
                    area: plan.area,
                    only: plan.only,
                    render_node: node,
                };

                for pick in selected(&query) {
                    let on = if pick.effects { "on" } else { "off" };
                    eprintln!(
                        "{run}/{} {size} {renderer} {} {on}",
                        plan.repeats, pick.name
                    );
                    let settings = workload_settings(pick.name, pick.effects, pick.owner);
                    fs::write(config, settings).map_err(|e| e.to_string())?;
                    let emitted = run_scenario(ctx, plan, &pick)
                        .map_err(|e| format!("{e}\n({}, {size}, {renderer}, {on})", pick.name))?;
                    rows.extend(rows_of(plan, &cell, &pick, emitted)?);
                }
            }
        }
    }

    Ok(rows)
}
