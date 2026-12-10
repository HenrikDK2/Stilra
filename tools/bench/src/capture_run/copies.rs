//! Direct-capture scenarios of bench-capture: copy cost, rotated pairs, display compose,
//! cursor-only frames, idle cost and the HDR fallback.

use super::client::{
    CONTENTS, Rows, STDIN_STDERR, STDIN_STDOUT, VULKAN, WARMUP, capture_client, content, delivered,
    dimensions, events, last_n, micros, pointer_move, request, surface,
};

use crate::common::Result;
use crate::proc::sample;
use crate::session::Session;
use crate::umbrella::flow::send_keys;
use std::path::Path;
use std::time::{Duration, Instant};

/// One copy-cost scenario of the main table.
pub struct Copies<'a> {
    pub size: &'a str,
    pub content: &'a str,
    pub kind: &'a str,
    pub source: &'a str,
    pub vulkan: bool,
    pub per_output: bool,
}

/// Main-thread copy (and window composite) microseconds of each delivered frame.
pub fn copies(bin: &Path, case: &Copies, frames: usize) -> Result<Vec<f64>> {
    debug_assert!(CONTENTS.contains(&case.content));
    let mut env = vec![("WM_BENCH_SIZE", case.size)];
    env.extend(content(case.content));
    let mut extra = vec!["--size", case.size];

    if case.per_output {
        extra.extend(["--outputs", "2"]);
    }

    if case.vulkan {
        extra.extend(["--renderer", "vulkan"]);
        env.extend(VULKAN);
    }

    let config = case.per_output.then_some("output WM-2 {\n scale = 2\n}\n");
    let mut session = Session::start(bin, &extra, &env, Some(config.unwrap_or("")))?;

    if case.per_output {
        let (width, height) = dimensions(case.size)?;
        let space = format!("{}x{height}", width + width / 2);
        pointer_move(
            &mut session,
            bin,
            Some(&space),
            (width + width / 4, height / 4),
        )?;
    }

    let mut animated = surface(&mut session, "animate")?;
    animated.wait_stdout("enter")?;
    let mut client = capture_client(
        &mut session,
        case.kind,
        case.source,
        usize::from(case.per_output),
    )?;

    for _ in 0..frames + WARMUP {
        request(&mut client)?;
        delivered(&mut client)?;
    }

    let trace = session.finish()?;
    let rows: Rows = events(&trace, "capture-frame")
        .skip(WARMUP)
        .cloned()
        .collect();

    if rows.len() != frames {
        return Err(format!(
            "delivered {} frames, expected {frames}",
            rows.len()
        ));
    }

    if case.per_output {
        let crop = format!("crop={}", case.size);

        if !trace.iter().any(|row| row == &["output-focus", "WM-2"]) {
            return Err("pointer never focused WM-2".into());
        }

        if rows.iter().any(|row| row.get(4) != Some(&crop)) {
            return Err(format!("capture not cropped to {crop}: {rows:?}"));
        }
    }

    rows.iter().map(|row| micros(row, 5, "copy-ns=")).collect()
}

/// Compose, copy and worker series of the same stepped surface.
pub type Series = Vec<(&'static str, Vec<f64>)>;

/// Compare the same stepped surface with and without a capture request.
pub fn rotated_copies(bin: &Path, size: &str, kind: Option<&str>, frames: usize) -> Result<Series> {
    let (width, height) = size.split_once('x').ok_or("size is not WxH")?;
    let upright = format!("{height}x{width}");
    let mut env = vec![
        ("WM_BENCH_SIZE", upright.as_str()),
        ("WM_BENCH_COMPOSE", "1"),
    ];
    env.extend(content("window"));
    let config = "output WM-1 {\n transform = 90\n}\n";
    let mut session = Session::start(bin, &["--size", size], &env, Some(config))?;
    let mut stepped = session.bench_tool(&["surface", "step"], STDIN_STDOUT)?;
    stepped.wait_stdout("shown")?;

    let mut client = match kind {
        Some(kind) => Some(capture_client(&mut session, kind, "output", 0)?),
        None => None,
    };

    for _ in 0..frames + WARMUP {
        if let Some(client) = client.as_mut() {
            request(client)?;
        }

        stepped.send("next\n")?;
        stepped.wait_stdout("shown")?;

        if let Some(client) = client.as_mut() {
            delivered(client)?;
        }
    }

    let trace = session.finish()?;

    if !trace
        .iter()
        .any(|row| row == &["output-transform", "WM-1", "90"])
    {
        return Err("output transform missing from the trace".into());
    }

    let compose: Vec<f64> = events(&trace, "compose-ns")
        .map(|row| micros(row, 1, ""))
        .collect::<Result<_>>()?;
    let compose = last_n(&compose, frames);
    let rows: Vec<&Vec<String>> = events(&trace, "capture-frame").skip(WARMUP).collect();
    let expected = if kind.is_some() { frames } else { 0 };
    let crop = format!("crop={upright}");

    if compose.len() != frames || rows.len() != expected {
        return Err(format!(
            "{} compose, {} capture rows",
            compose.len(),
            rows.len()
        ));
    }

    if rows.iter().any(|row| row.get(4) != Some(&crop)) {
        return Err(format!("capture not cropped to {crop}"));
    }

    let copy = rows
        .iter()
        .map(|row| micros(row, 5, "copy-ns="))
        .collect::<Result<_>>()?;
    let worker = rows
        .iter()
        .map(|row| micros(row, 6, "worker-ns="))
        .collect::<Result<_>>()?;

    Ok(vec![
        ("compose", compose),
        ("copy", copy),
        ("worker", worker),
    ])
}

/// Display compose microseconds of a terminal window, with or without capturing it.
pub fn display(bin: &Path, size: &str, captured: bool, frames: usize) -> Result<Vec<f64>> {
    let mut env = vec![("WM_BENCH_SIZE", size), ("WM_BENCH_COMPOSE", "1")];
    env.extend(content("window"));
    let mut session = Session::start(bin, &["--size", size], &env, Some(""))?;
    let mut animated = surface(&mut session, "animate")?;
    animated.wait_stdout("enter")?;

    if captured {
        let mut client = capture_client(&mut session, "sealed", "window", 0)?;

        for _ in 0..frames + WARMUP {
            request(&mut client)?;
            delivered(&mut client)?;
        }
    } else {
        // Uncaptured, the window animates at the output rate meanwhile.
        std::thread::sleep(Duration::from_secs(1));
    }

    let trace = session.finish()?;

    events(&trace, "compose-ns")
        .skip(WARMUP)
        .map(|row| micros(row, 1, ""))
        .collect()
}

/// Copy microseconds of cursor-only frames: pointer motion over a still surface.
pub fn cursor_only(bin: &Path, size: &str, frames: usize) -> Result<Vec<f64>> {
    let (width, height) = dimensions(size)?;
    let spots = [(width / 4, height / 4), (width / 2, height / 2)];
    let mut session = Session::start(bin, &["--size", size], &[("WM_BENCH_SIZE", size)], Some(""))?;
    let mut still = surface(&mut session, "still")?;
    still.wait_stdout("enter")?;
    let mut client = capture_client(&mut session, "cursor", "output", 0)?;
    request(&mut client)?;
    delivered(&mut client)?;

    for frame in 0..frames + WARMUP {
        request(&mut client)?;
        pointer_move(&mut session, bin, None, spots[frame % 2])?;
        delivered(&mut client)?;
    }

    let trace = session.finish()?;
    let rows: Vec<&Vec<String>> = events(&trace, "capture-frame").skip(1 + WARMUP).collect();

    if rows.len() != frames {
        return Err(format!(
            "delivered {} frames, expected {frames}",
            rows.len()
        ));
    }

    if rows
        .iter()
        .any(|row| row.get(3).map(String::as_str) != Some("rects=2"))
    {
        return Err(format!(
            "cursor frames are not two rects: {:?}",
            rows.first()
        ));
    }

    rows.iter().map(|row| micros(row, 5, "copy-ns=")).collect()
}

/// Wakeups per second and PSS (KiB) while a capture waits on static content.
pub fn idle(bin: &Path, size: &str, kind: &str) -> Result<(i64, i64)> {
    let mut session = Session::start(bin, &["--size", size], &[("WM_BENCH_SIZE", size)], Some(""))?;
    let mut still = surface(&mut session, "still")?;
    still.wait_stdout("enter")?;
    let mut client = capture_client(&mut session, kind, "output", 0)?;
    request(&mut client)?;
    delivered(&mut client)?;
    request(&mut client)?;
    let before = sample(session.wm_pid)?;
    std::thread::sleep(Duration::from_secs(1));
    let after = sample(session.wm_pid)?;
    let trace = session.finish()?;

    if !trace.iter().any(|row| row == &["capture-idle", "id=1"]) {
        return Err("capture never went idle".into());
    }

    Ok((after.voluntary - before.voluntary, after.pss_kib))
}

/// Compose and client frame microseconds of a fullscreen 10-bit PQ surface, with or without
/// capture. Frame time spans commit to frame callback: import, conversion, compose and pacing.
pub fn hdr(bin: &Path, size: &str, captured: bool, frames: usize) -> Result<(Vec<f64>, Vec<f64>)> {
    let config = "output {\n peak = 600\n}\n";
    let extra = ["--size", size, "--hdr", "on"];
    let mut session = Session::start(bin, &extra, &[("WM_BENCH_COMPOSE", "1")], Some(config))?;
    let helper = session.helper();
    let mut patch = session.spawn(&helper, &["color-patch-copy"], &[], STDIN_STDERR)?;
    patch.wait_stderr("patch shown")?;
    send_keys(&mut session, &["Super+f"])?;

    let mut client = if captured {
        Some(capture_client(&mut session, "sealed", "output", 0)?)
    } else {
        None
    };
    let mut shown = Vec::new();

    for _ in 0..frames + WARMUP {
        if let Some(client) = client.as_mut() {
            request(client)?;
        }

        let start = Instant::now();
        patch.send("frame\n")?;
        patch.wait_stderr("patch shown")?;
        shown.push(start.elapsed().as_nanos() as f64 / 1000.0);

        if let Some(client) = client.as_mut() {
            delivered(client)?;
        }
    }

    let trace = session.finish()?;

    let expected = if captured {
        "path=fallback"
    } else {
        "path=copy"
    };
    let last = events(&trace, "hdr-surface")
        .last()
        .and_then(|row| row.get(2));

    if last.map(String::as_str) != Some(expected) {
        return Err(format!("HDR surface path {last:?}, expected {expected}"));
    }

    let compose: Vec<f64> = events(&trace, "compose-ns")
        .map(|row| micros(row, 1, ""))
        .collect::<Result<_>>()?;

    Ok((last_n(&compose, frames), last_n(&shown, frames)))
}
