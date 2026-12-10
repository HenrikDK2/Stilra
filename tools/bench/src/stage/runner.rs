//! The `bench` and `bench-stage2` commands and the capture of one snapshot's rows.

use super::Ctx;
use super::args::{Args, parse};
use super::build::{Snapshot, build_snapshot, phase};
use super::measure::{Plan, measure};
use super::report::{make_stage2_report, write_report};
use super::suite::{EXTERNAL_AREAS, MINIMAL_SAMPLES};
use crate::common::Result;
use crate::common::json::Json;
use crate::external::area::{Request, app_rows};
use crate::external::capture_apps::capture_app_rows;
use crate::slot;
use crate::umbrella;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const SAMPLES: usize = 1000;
pub const REPEATS: usize = 3;
const DIRECTORY: &str = "docs/performance/benchmarks";

/// Rows of one snapshot; `out` holds the config file and the wallpaper cache.
pub fn capture_rows(out: &Path, snapshot: &Snapshot, plan: &Plan) -> Result<Vec<Json>> {
    if let Some(area) = plan.area.filter(|area| EXTERNAL_AREAS.contains(area)) {
        let request = Request {
            release: &snapshot.directory,
            renderers: plan.renderers,
            count: plan.count,
            repeats: plan.repeats,
            full: plan.full,
            area,
            first: plan.first,
            sizes: plan.sizes,
        };

        return app_rows(&request);
    }

    let config = out.join("config");
    let mut ctx = Ctx::new(snapshot.wm_bench());
    ctx.set("WM_BENCH_CONFIG", &config.display().to_string());
    ctx.set("WM_BENCH_COMPOSE", "1");
    ctx.wallpapers = Some(out.join("wallpapers"));

    if plan.gpu_dmabuf {
        return super::gpu_dmabuf::rows(&mut ctx, &config, plan);
    }

    let mut rows = measure(&mut ctx, &config, plan)?;
    rows.extend(super::kernels::rows(out, snapshot, plan)?);

    if plan.area == Some("capture") && plan.only.is_empty() {
        let request = Request {
            release: &snapshot.directory,
            renderers: plan.renderers,
            count: plan.count,
            repeats: plan.repeats,
            full: plan.full,
            area: "capture",
            first: plan.first,
            sizes: plan.sizes,
        };

        rows.extend(capture_app_rows(&request)?);
    }

    Ok(rows)
}

pub fn claim_timed() -> Result<()> {
    eprintln!("bench pid {} waiting for slot", std::process::id());
    phase("slot wait", slot::claim)
}

pub fn renderer_list(software_only: bool) -> Vec<&'static str> {
    if software_only {
        vec!["software"]
    } else {
        vec!["software", "vulkan"]
    }
}

pub fn tempdir(prefix: &str) -> Result<PathBuf> {
    let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    Ok(dir)
}

fn report_name(args: &Args) -> String {
    let mut name = String::from("bench");

    if let Some(area) = &args.area {
        name.push('-');
        name.push_str(area);
    }

    if args.mode.as_deref() == Some("quick") {
        name.push_str("-quick");
    }

    if args.full {
        name.push_str("-full");
    }

    name
}

fn minimal(args: &Args, out: &Path) -> Result<()> {
    let snapshot = build_snapshot(
        out,
        false,
        args.release_dir.as_deref(),
        args.area.as_deref(),
        &[],
    )?;
    claim_timed()?;
    let renderers = renderer_list(args.software_only);
    let expanded = args.full && args.mode.as_deref() != Some("quick");
    let count = if expanded { SAMPLES } else { MINIMAL_SAMPLES };
    let plan = Plan {
        renderers: &renderers,
        count,
        repeats: REPEATS,
        only: &[],
        full: args.full,
        area: args.area.as_deref(),
        first: 1,
        sizes: &[],
        gpu_dmabuf: false,
    };

    let rows = capture_rows(out, &snapshot, &plan)?;
    let report = make_stage2_report(&snapshot, &renderers, count, REPEATS, rows, args.full)?;
    let default = Path::new(DIRECTORY).join(format!("{}.json", report_name(args)));

    write_report(args.output.as_deref().unwrap_or(&default), &report)
}

/// `bench` without a report mode: the minimal or area report.
pub fn run_bench(args: &Args) -> Result<()> {
    let out = tempdir("bench")?;
    let result = minimal(args, &out);
    let _ = fs::remove_dir_all(&out);

    result
}

/// The output-color and effects modes take no other option.
fn run_mode(parsed: &Args, mode: &str) -> Result<()> {
    let plain = parsed.release_dir.is_none()
        && parsed.area.is_none()
        && !parsed.full
        && parsed.output.is_none()
        && !parsed.software_only;

    if !plain {
        return Err(
            "error: --release-dir is only supported for the default and quick reports".into(),
        );
    }

    match mode {
        "output-color" => umbrella::output_color_mode(),
        "capture" => crate::capture_run::capture_mode(),
        _ => umbrella::effects_mode(),
    }
}

fn dispatch(parsed: &Args) -> Result<()> {
    let quick = matches!(parsed.mode.as_deref(), None | Some("quick"));
    let competitors_ok = parsed.full && parsed.area.is_none() && quick;

    if parsed.competitors && !competitors_ok {
        return Err("error: --competitors requires the full desktop report".into());
    }

    if let Some(mode) = parsed.mode.as_deref().filter(|_| !quick) {
        return run_mode(parsed, mode);
    }

    if parsed.full && parsed.area.is_none() {
        if parsed.output.is_some() || parsed.software_only {
            return Err(
                "error: --output and --software-only require the minimal or area report".into(),
            );
        }

        let quick_report = parsed.mode.as_deref() == Some("quick");
        let release = parsed.release_dir.as_deref();

        return umbrella::full_report(quick_report, release, parsed.competitors);
    }

    run_bench(parsed)
}

pub fn bench_command(args: &[String]) -> ExitCode {
    crate::common::finish(parse(args, false).and_then(|parsed| dispatch(&parsed)))
}

pub fn stage2_command(args: &[String]) -> ExitCode {
    crate::common::finish(parse(args, true).and_then(|parsed| super::stage2::run(&parsed)))
}
