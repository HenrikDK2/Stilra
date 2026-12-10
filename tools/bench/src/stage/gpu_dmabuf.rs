//! `--gpu-dmabuf` rows: device buffers stepped through a private headless compositor
//! (port of bench_stage2.measure_gpu and desktop_zero_copy.gpu_steps).

use super::Ctx;
use super::game::GPU_ENV;
use super::launch::{Io, Opts};
use super::measure::Plan;
use super::report::{obj, stats, text};
use super::resources::Window;
use super::session::{Session, TraceEvent, WARMUP};
use super::suite::OUTPUT_SIZES;
use super::trace::clock_ns;
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::Path;

const NODE: &str = "/dev/dri/renderD128";
const FAILED: [&str; 3] = [
    "dmabuf-gpu-texture-failed",
    "dmabuf-import",
    "dmabuf-copy-failed",
];

#[derive(Clone, Copy, PartialEq)]
enum Plane {
    Primary,
    Overlay,
}

/// What one operation changes about the stepped client.
#[derive(Clone, Copy)]
struct Steps {
    damage: &'static str,
    reimport: bool,
    plane: Option<Plane>,
}

const OPERATIONS: [(&str, Steps); 4] = [
    (
        "DMA-BUF fresh texture step->callback",
        Steps {
            damage: "full",
            reimport: true,
            plane: None,
        },
    ),
    (
        "DMA-BUF cached texture 25% update step->callback",
        Steps {
            damage: "25%",
            reimport: false,
            plane: None,
        },
    ),
    (
        "DMA-BUF primary plane planner",
        Steps {
            damage: "full",
            reimport: false,
            plane: Some(Plane::Primary),
        },
    ),
    (
        "DMA-BUF overlay plane planner",
        Steps {
            damage: "full",
            reimport: false,
            plane: Some(Plane::Overlay),
        },
    ),
];

fn number(value: &str) -> Option<f64> {
    value.parse().ok()
}

/// Check the trace of a measured run and pick its latency and fence samples.
fn analyse(
    trace: &[TraceEvent],
    stepped: (&[i64], &[f64]),
    count: usize,
    steps: Steps,
) -> Result<(Vec<f64>, Vec<f64>)> {
    let (starts, samples) = stepped;
    let imports: Vec<&TraceEvent> = trace
        .iter()
        .filter(|e| e.name == "dmabuf-gpu-texture")
        .collect();
    let from = starts[WARMUP];
    let measured: Vec<&TraceEvent> = trace.iter().filter(|e| e.stamp >= from).collect();

    if trace.iter().any(|e| FAILED.contains(&e.name.as_str())) || imports.is_empty() {
        return Err(format!(
            "GPU sampling path missing or fell back; imports={}",
            imports.len()
        ));
    }

    let named = |name: &str| -> Vec<f64> {
        measured
            .iter()
            .filter(|e| e.name == name)
            .filter_map(|e| number(&e.arg))
            .collect()
    };

    let Some(target) = steps.plane else {
        let fresh = imports.iter().filter(|e| e.stamp >= from).count();

        if fresh != if steps.reimport { count } else { 0 } {
            return Err("unexpected number of new GPU textures in measured steps".into());
        }

        let fences = named("gpu-compose-ns");

        if fences.len() != count {
            return Err(format!("expected {count} GPU fences, saw {}", fences.len()));
        }

        return Ok((samples[WARMUP..].to_vec(), fences));
    };

    let layouts: Vec<&str> = trace
        .iter()
        .filter(|e| e.name == "planes")
        .map(|e| e.arg.as_str())
        .collect();
    let planner = named("planes-ns");

    let prefix = if target == Plane::Primary {
        "primary=scanout:"
    } else {
        "overlays=0:"
    };
    let last = imports.last().map_or("", |e| e.arg.as_str());
    let expected = format!("{prefix}{last}");
    let found = layouts
        .last()
        .is_some_and(|plan| plan.split_whitespace().any(|word| word == expected));

    if !found || planner.len() != count {
        return Err(format!(
            "expected {count} planner samples and {expected}, saw {} and {layouts:?}",
            planner.len()
        ));
    }

    Ok((planner, Vec::new()))
}

/// Step device buffers through a private headless compositor; returns the samples and fences.
fn gpu_steps(ctx: &mut Ctx, count: usize, steps: Steps) -> Result<(Vec<f64>, Vec<f64>)> {
    let mut vars = vec![
        GPU_ENV,
        ("WM_BENCH_BUFFER", "gpu"),
        ("WM_BENCH_CONTENT", "video"),
        ("WM_BENCH_DAMAGE", steps.damage),
    ];

    if steps.reimport {
        vars.push(("WM_BENCH_GPU_REIMPORT", "1"));
    }

    if steps.plane.is_some() {
        vars.push(("WM_BENCH_PLANES", "default,tiled"));
    }

    ctx.scoped(&vars, |ctx| {
        let mut opts = Opts::new(count + WARMUP);
        opts.wallpaper = false;
        let mut session = Session::start(ctx, opts)?;
        let bench = session.bench.clone();
        let shm = [("WM_BENCH_BUFFER".to_owned(), "shm".to_owned())];

        if steps.plane == Some(Plane::Overlay) {
            for _ in 0..2 {
                let neighbour = session.spawn(
                    &bench,
                    &["surface", "ready-keys"],
                    &shm,
                    [Io::Null, Io::Pipe, Io::Log],
                )?;
                neighbour.receive(Some("shown"), ctx.timeout)?;
            }
        }

        let mut args = vec!["surface", "step"];

        if steps.plane == Some(Plane::Primary) {
            args.push("tearing");
        }

        let mut client = session.spawn(&bench, &args, &[], [Io::Pipe, Io::Pipe, Io::Log])?;
        client.receive(Some("shown"), ctx.timeout)?;
        let (mut starts, mut samples) = (Vec::new(), Vec::new());

        for _ in 0..count + WARMUP {
            starts.push(clock_ns()?);
            client.write("next\n")?;
            client.receive(Some("shown"), ctx.timeout)?;
            samples.push((clock_ns()? - starts[starts.len() - 1]) as f64);
        }

        let trace = session
            .finish(ctx)
            .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

        analyse(&trace, (&starts, &samples), count, steps)
    })
}

/// The rows of every run, size and operation.
pub fn rows(ctx: &mut Ctx, config: &Path, plan: &Plan) -> Result<Vec<Json>> {
    fs::write(config, "").map_err(|e| e.to_string())?;
    ctx.set("WM_BENCH_RENDERER", "vulkan");
    ctx.set("WM_VK_RENDER_NODE", NODE);
    ctx.vars.remove("WM_COPY_FLOW_NODE");
    let mut rows = Vec::new();

    for run in 1..=plan.repeats {
        for size in OUTPUT_SIZES
            .iter()
            .filter(|size| plan.sizes.is_empty() || plan.sizes.iter().any(|s| s == **size))
        {
            ctx.size = (*size).to_owned();

            for (operation, steps) in OPERATIONS {
                eprintln!("{run}/{} {size} {operation}", plan.repeats);
                ctx.window = Some(Window::new(false));
                let result = gpu_steps(ctx, plan.count, steps);
                let window = ctx.window.take();
                let (samples, fences) = result?;

                let fence = if fences.is_empty() {
                    Json::Null
                } else {
                    stats(&fences)
                };
                let head = vec![
                    ("operation", text(operation)),
                    ("size", text(size)),
                    ("renderer", text("vulkan")),
                    ("effects", text("off")),
                    ("run", Json::Num(run as f64)),
                    ("latency_ns", stats(&samples)),
                    ("gpu_record_to_fence_ns", fence),
                ];
                let Json::Obj(mut row) = obj(head) else {
                    continue;
                };

                row.extend(window.map(|w| w.metrics).unwrap_or_default());
                rows.push(Json::Obj(row));
            }
        }
    }

    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(stamp: i64, name: &str, arg: &str) -> TraceEvent {
        TraceEvent {
            stamp,
            name: name.into(),
            arg: arg.into(),
        }
    }

    #[test]
    fn fresh_textures_need_one_import_per_measured_step() {
        let steps = OPERATIONS[0].1;
        let starts: Vec<i64> = (0..=WARMUP as i64 + 1).map(|i| i * 10).collect();
        let samples: Vec<f64> = starts.iter().map(|_| 5.0).collect();
        let from = starts[WARMUP];
        let trace = [
            event(1, "dmabuf-gpu-texture", "a"),
            event(from, "dmabuf-gpu-texture", "b"),
            event(from + 1, "gpu-compose-ns", "700"),
        ];

        let (latency, fences) = analyse(&trace, (&starts, &samples), 1, steps).expect("analysed");

        assert_eq!(fences, [700.0]);
        assert_eq!(latency.len(), samples.len() - WARMUP);
        assert!(analyse(&trace, (&starts, &samples), 2, steps).is_err());
    }

    #[test]
    fn a_failed_import_is_an_error() {
        let steps = OPERATIONS[1].1;
        let starts: Vec<i64> = (0..=WARMUP as i64 + 1).map(|i| i * 10).collect();
        let samples: Vec<f64> = starts.iter().map(|_| 5.0).collect();
        let trace = [
            event(1, "dmabuf-gpu-texture", "a"),
            event(2, "dmabuf-import", "x"),
        ];

        assert!(analyse(&trace, (&starts, &samples), 1, steps).is_err());
    }
}
