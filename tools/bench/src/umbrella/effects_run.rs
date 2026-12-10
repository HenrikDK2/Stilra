//! One measured effects row: the session run and its summary.

use super::effects::{MODE_ANIMATE, MODE_OFF, MODE_VEIL, WARMUP_FRAMES};
use super::effects_client::{focus_latency_us, start_wallpaper};
pub use super::effects_opts::Options;
use super::effects_trace::{TraceSamples, collect_samples};
use super::flow::median;
use crate::client::Pipes;
use crate::common::Result;
use crate::common::json::Json;
use crate::session::Session;
use crate::stage::report::{obj, stats, text};
use crate::stage::resources::{counters, cpu_time, fields};
use std::path::Path;

const FIXED_EFFECTS_CONFIG: &str = "window {\n opacity = 75%\n blur = 24\n frost = 20%\n}\n";
const FIXED_EFFECTS_LABEL: &str = "75%/24/20%";

/// Resource counters and the trace events of one session.
type RunOutput = (Vec<(String, Json)>, Vec<Vec<String>>);

fn effects_config(options: &Options, mode: &str) -> String {
    if mode == MODE_VEIL {
        "idle {\n dim = 1s\n lock = off\n screen-off = off\n}\n".into()
    } else if options.ranking() {
        FIXED_EFFECTS_CONFIG.into()
    } else if mode == MODE_OFF {
        String::new()
    } else {
        format!(
            "window {{\n opacity = 80%\n blur = 20\n frost = {}%\n}}\n",
            options.frost
        )
    }
}

/// Drive the gated terminal client; returns the resource counters and the trace events.
fn run_frames(
    binary: &Path,
    options: &Options,
    size: &str,
    mode: &str,
    config: &str,
    slides: &Path,
) -> Result<RunOutput> {
    let content = std::env::var("WM_BENCH_CONTENT").unwrap_or_else(|_| "terminal".into());
    let mut env = vec![
        ("WM_BENCH_CONTENT", Some(content.as_str())),
        ("WM_BENCH_SIZE", Some(size)),
        ("WM_BENCH_COMPOSE", Some("1")),
    ];

    if mode == MODE_VEIL {
        env.extend([("WM_TEST_IDLE", None), ("WM_TEST_TIME_SCALE", Some("1000"))]);
    }

    // This benchmark launches its own wallpaper layer.
    let settings = format!("wallpaper = off\n{config}");
    let args = ["--size", size, "--renderer", &options.renderer];
    let mut session = Session::start_env(binary, &args, &env, Some(&settings))?;
    start_wallpaper(binary, &mut session, slides, size, mode == MODE_ANIMATE)?;
    let mut clock = None;

    if mode == MODE_VEIL {
        let pipes = Pipes {
            stdin: false,
            stdout: false,
            stderr: true,
        };

        let mut notify = session.spawn(
            &session.helper(),
            &["proto-idle-notify", "2000", "input"],
            &[],
            pipes,
        )?;
        notify.wait_stderr("idle ready")?;
        notify.wait_stderr("idle idled")?;
        clock = Some(notify);
    }

    let frames = options.frames.to_string();
    let pipes = Pipes {
        stdin: true,
        stdout: true,
        stderr: false,
    };

    let mut terminal = session.bench_tool(&["surface", "gated", &frames], pipes)?;
    terminal.wait_stdout("enter")?;
    let before = cpu_time(session.wm_pid)?;
    terminal.send("start\n")?;
    terminal.wait_stdout(&format!("{} frames", options.frames))?;
    let cpu_us = (cpu_time(session.wm_pid)? - before) as f64 / (1000.0 * options.frames as f64);
    let first = counters(session.wm_pid)?;
    let memory = fields(Path::new(&format!("/proc/{}/smaps_rollup", session.wm_pid)))?;
    let kib = |key: &str| Json::Num(memory.get(key).copied().unwrap_or(0) as f64);
    let mut resources = vec![("rss_KiB".to_owned(), kib("Rss"))];

    if options.veil() {
        let rounded = format!("{cpu_us:.2}").parse::<f64>().unwrap_or(cpu_us);
        resources.push(("cpu_us_per_frame".into(), Json::Num(rounded)));
        resources.push(("pss_KiB".into(), kib("Pss")));
    }

    if options.veil() && !options.smoke {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let wakeups = counters(session.wm_pid)?.voluntary - first.voluntary;
        resources.push(("idle_wakeups_1s".into(), Json::Num(wakeups as f64)));
    }

    drop(clock);
    let events = session.finish()?;

    Ok((resources, events))
}

fn rounded(value: f64, digits: usize) -> Json {
    Json::Num(format!("{value:.digits$}").parse().unwrap_or(value))
}

fn summary(
    size: &str,
    mode: &str,
    focus: Option<f64>,
    resources: Vec<(String, Json)>,
    samples: &TraceSamples,
) -> Result<Json> {
    let times: Vec<f64> = samples.compose_ns[WARMUP_FRAMES..]
        .iter()
        .map(|ns| *ns as f64 / 1e6)
        .collect();
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let at =
        |fraction: f64| sorted[((sorted.len() as f64 * fraction) as usize).min(sorted.len() - 1)];
    let (width, height) = size.split_once('x').ok_or("size")?;
    let megapixels = width.parse::<f64>().map_err(|e| e.to_string())?
        * height.parse::<f64>().map_err(|e| e.to_string())?
        / 1e6;
    let mut row = vec![
        ("size".to_owned(), text(size)),
        ("mode".into(), text(mode)),
        ("p50_ms".into(), rounded(median(&sorted), 3)),
        ("p95_ms".into(), rounded(at(0.95), 3)),
        ("p99_ms".into(), rounded(at(0.99), 3)),
        ("focus_us".into(), focus.map_or(Json::Null, Json::Num)),
        ("blur_events".into(), Json::Num(samples.blur_events as f64)),
    ];
    row.extend(resources);

    if let Some(cold) = samples.cold_compose_ns {
        row.push(("cold_compose_ms".into(), rounded(cold as f64 / 1e6, 3)));
    }

    if let Some(prewarm) = samples.prewarm_ns {
        row.push(("cold_prewarm_ms".into(), rounded(prewarm as f64 / 1e6, 3)));
    }

    if !samples.idle_compose_ns.is_empty() {
        row.push((
            "static_ns".into(),
            Json::Num(median(&samples.idle_compose_ns)),
        ));
    }

    if !samples.blur_ms.is_empty() {
        row.push((
            "blur_ms_per_MP".into(),
            rounded(median(&samples.blur_ms) / megapixels, 3),
        ));
        let cache = samples.blur_cache_bytes.iter().max().copied().unwrap_or(0);
        row.push(("cache_bytes".into(), Json::Num(cache as f64)));
    }

    Ok(Json::Obj(row))
}

fn ranking_row(size: &str, mode: &str, run: usize, compose: &[i64]) -> Result<Json> {
    if compose.len() <= WARMUP_FRAMES {
        return Err(format!(
            "{size} {mode}: too few effect frames ({})",
            compose.len()
        ));
    }

    let operation = if mode == MODE_ANIMATE {
        "Effects wallpaper fade"
    } else {
        "Effects redraw"
    };
    let values: Vec<f64> = compose[WARMUP_FRAMES..]
        .iter()
        .map(|ns| *ns as f64)
        .collect();
    let cold = compose[..WARMUP_FRAMES].iter().max().copied().unwrap_or(0);
    let Json::Obj(summary) = stats(&values) else {
        return Err("stats".into());
    };

    let Json::Obj(mut row) = obj(vec![
        ("operation", text(operation)),
        ("size", text(size)),
        ("effects", text(FIXED_EFFECTS_LABEL)),
        ("run", Json::Num(run as f64)),
        ("cold_max", Json::Num(cold as f64)),
    ]) else {
        return Err("row".into());
    };
    row.extend(summary);

    Ok(Json::Obj(row))
}

pub fn measure(
    binary: &Path,
    options: &Options,
    size: &str,
    mode: &str,
    run: usize,
    slides: &Path,
) -> Result<Json> {
    let config = effects_config(options, mode);
    let ranking = options.ranking();
    // wm-bench latency starts its own software compositor.
    let focus_wanted = mode != MODE_ANIMATE && !ranking && options.renderer == "software";

    let focus = if focus_wanted {
        Some(focus_latency_us(binary, size, &config)?)
    } else {
        None
    };
    let (resources, events) = run_frames(binary, options, size, mode, &config, slides)?;
    let samples = collect_samples(&events, mode, ranking, options.renderer == "vulkan");

    if ranking {
        ranking_row(size, mode, run, &samples.compose_ns)
    } else {
        summary(size, mode, focus, resources, &samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_row_reports_cold_max_and_stats() {
        let frames: Vec<i64> = (1..=9).collect();
        let row = ranking_row("640x480", "redraw", 2, &frames).unwrap();

        assert_eq!(row.get("cold_max").as_f64(), Some(5.0));
        assert_eq!(row.get("n").as_f64(), Some(4.0));
        assert_eq!(row.get("operation").as_str(), Some("Effects redraw"));
        assert!(ranking_row("s", "redraw", 1, &frames[..5]).is_err());
    }
}
