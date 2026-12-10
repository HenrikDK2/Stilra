//! Wallpaper crossfade frame-time workload from the client's protocol log (desktop_wallpaper.py).

use crate::common::Result;
use crate::stage::launch::{Io, Opts};
use crate::stage::lines::Kid;
use crate::stage::session::{Session, WARMUP};
use crate::stage::trace::clock_ns;
use crate::stage::{Ctx, Results};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const SLIDE_COUNT: u32 = 2;
const SLIDE_SEED_BASE: u32 = 29;
const OVERALL_DEADLINE_NS: i64 = 120_000_000_000;

/// Create the slide images the wallpaper client cycles through.
fn write_slides(ctx: &Ctx, bench: &Path, folder: &Path) -> Result<()> {
    fs::create_dir(folder).map_err(|e| e.to_string())?;

    for index in 0..SLIDE_COUNT {
        let image = folder.join(format!("{index}.ppm"));

        if ctx.var("WM_BENCH_WALLPAPER") == Some("synthetic-solid") {
            let mut data = b"P6\n1 1\n255\n".to_vec();
            data.extend([(index * 140) as u8, 50, 80]);
            fs::write(&image, data).map_err(|e| e.to_string())?;
            continue;
        }

        let seed = (SLIDE_SEED_BASE + index).to_string();
        let status = Command::new(bench)
            .args(["wallpaper", &ctx.size, &seed])
            .arg(&image)
            .status()
            .map_err(|e| format!("{}: {e}", bench.display()))?;

        if !status.success() {
            return Err(format!("wm-bench wallpaper failed: {status}"));
        }
    }

    Ok(())
}

/// Stamp in seconds of a `[ 123.456] ...` protocol line.
fn stamp(line: &str) -> Option<f64> {
    let rest = line.strip_prefix('[')?;
    let (number, _) = rest.split_once(']')?;

    number.trim_start().parse().ok()
}

/// Id of the callback in `.frame(new id wl_callback#12)`.
fn frame_request(line: &str) -> Option<&str> {
    let rest = line.split_once(".frame(")?.1;
    let rest = rest.strip_prefix("new id ").unwrap_or(rest);
    let rest = rest.strip_prefix("wl_callback")?;
    let rest = rest.strip_prefix(['#', '@'])?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());

    (end > 0).then(|| &rest[..end])
}

fn callback_done(line: &str, id: &str) -> bool {
    ['#', '@']
        .iter()
        .any(|mark| line.contains(&format!("wl_callback{mark}{id}.done")))
}

/// Microseconds from each frame callback `done` to the following commit.
fn transition_samples(client: &Kid, ctx: &Ctx, count: usize) -> Result<Vec<f64>> {
    let mut samples = Vec::new();
    let mut callback: Option<String> = None;
    let mut start: Option<f64> = None;
    let deadline = clock_ns()? + OVERALL_DEADLINE_NS;

    while samples.len() < count {
        let remaining = deadline - clock_ns()?;

        if remaining <= 0 {
            return Err("wallpaper transition did not produce enough frames".into());
        }

        let limit = Duration::from_nanos(remaining as u64).min(ctx.timeout);
        let line = client.receive(None, limit)?;
        let Some(at) = stamp(&line) else {
            continue;
        };

        if let Some(id) = frame_request(&line) {
            callback = Some(id.to_owned());
        }

        if callback
            .as_deref()
            .is_some_and(|id| callback_done(&line, id))
        {
            start = Some(at);
        }

        if let (Some(begin), true) = (start, line.contains(".commit()")) {
            samples.push(((at - begin) * 1e6).round_ties_even());
            start = None;
        }
    }

    Ok(samples)
}

pub fn wallpaper(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut opts = Opts::new(0);
    opts.wallpaper = false;
    let mut session = Session::start(ctx, opts)?;
    let folder = session.path.join("slides");
    let bench = session.bench.clone();
    write_slides(ctx, &bench, &folder)?;
    let program = bench.with_file_name("wallpaper");
    let args: Vec<String> = [
        "-i",
        &folder.display().to_string(),
        "--order",
        "sorted",
        "--interval",
        "10ms",
        "--duration",
        "60s",
        "--transition",
        "fade",
    ]
    .map(String::from)
    .to_vec();
    let env = [("WAYLAND_DEBUG".to_owned(), "client".to_owned())];
    let mut client = session.spawn(&program, &args, &env, [Io::Null, Io::Pipe, Io::Merge])?;
    let samples = transition_samples(&client, ctx, count + WARMUP)?;
    let _ = Command::new("kill")
        .args(["-TERM", &client.pid().to_string()])
        .status();
    client.child.wait().map_err(|e| e.to_string())?;
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok(vec![(
        "Wallpaper transition frame".into(),
        samples.into_iter().skip(WARMUP).collect(),
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_protocol_lines() {
        let line = "[ 1234.567] wl_surface@5.frame(new id wl_callback#42)";

        assert_eq!(stamp(line), Some(1234.567));
        assert_eq!(frame_request(line), Some("42"));
        assert!(callback_done("[1.0] wl_callback#42.done(7)", "42"));
        assert!(!callback_done("[1.0] wl_callback#142.done(7)", "42"));
        assert_eq!(stamp("no stamp"), None);
    }
}
