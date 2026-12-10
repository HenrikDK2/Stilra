//! Mixed native/X11 input, window lifecycle and metadata workloads (port of bench_xwayland.py).

use super::kids::{prefixed, stop};
use super::launch::{Io, Opts};
use super::pointer::{PointerClient, parse_size};
use super::session::{Session, TraceEvent, WARMUP};
use super::xrun::{Times, XRun, alternate_focus, following, measure_keys, number, trace_times};
use super::{Ctx, Results};
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::thread::sleep;
use std::time::Duration;

/// Extra trace capacity beyond the measured iterations, for map and property events.
const TRACE_SLACK_EVENTS: usize = 50;
/// Property updates the compositor must sustain per second before the wait times out.
const PROPERTY_TIMEOUT_DIVISOR: usize = 100;
const IDLE_SETTLE: Duration = Duration::from_millis(100);
const MOTION_STEP: i64 = 8;

/// Samples of one run, by name.
#[derive(Default)]
struct Samples {
    native_key: Vec<f64>,
    x_key: Vec<f64>,
    mixed_focus_frame: Vec<f64>,
    map_frame: Vec<f64>,
    cold_connect_frame: Vec<f64>,
    configure: Vec<f64>,
    property_configure_cpu: Vec<f64>,
}

/// Scheduler CPU per property update while several X windows are visible.
fn measure_property_cpu(
    session: &mut Session,
    run: &XRun,
    samples: &mut Samples,
    properties: usize,
    windows: usize,
) -> Result<()> {
    // Each update is paced by the WM's ConfigureNotify, including the final update.
    let mut extra = Vec::new();

    for _ in 1..windows {
        extra.push(run.client(session, "keys", 0)?);
    }

    let (mut client, _) = run.client(session, "properties", properties)?;
    let schedstat = format!("/proc/{}/schedstat", run.compositor);
    let read = || -> Result<i64> {
        let text = fs::read_to_string(&schedstat).map_err(|e| e.to_string())?;

        number(text.split_whitespace().next().unwrap_or_default())
    };

    let timeout = session.timeout.max(Duration::from_secs(
        (properties / PROPERTY_TIMEOUT_DIVISOR) as u64,
    ));
    let start = read()?;
    client.write("start\n")?;
    let done = prefixed(&client, "done ", timeout)?;
    let end = read()?;
    let latencies = Json::parse(done.trim_start_matches("done "))?;

    if latencies.items().len() != properties {
        return Err("property latency count differs".into());
    }

    samples
        .property_configure_cpu
        .push(((end - start) / properties as i64) as f64);
    samples
        .configure
        .extend(latencies.items().iter().filter_map(Json::as_f64));
    drop(extra);

    Ok(())
}

/// Derive map, cold-connect and mixed-focus frame latencies from the trace.
fn record_trace_samples(
    samples: &mut Samples,
    times: &Times,
    sends: &[i64],
    cold_connect_ns: i64,
    (maps, windows): (usize, usize),
) -> Result<()> {
    let requests = &times["x_map_request"];

    if requests.len() != 1 + maps + windows {
        return Err("missing X MapRequest trace".into());
    }

    for (index, request) in requests.iter().take(maps + 1).enumerate() {
        let frame = following(times, "frame", following(times, "map", *request)?)?;

        if index == 0 {
            samples
                .cold_connect_frame
                .push((frame - cold_connect_ns) as f64);
        } else {
            samples.map_frame.push((frame - request) as f64);
        }
    }

    for sent in sends {
        let frame = following(times, "frame", following(times, "focus", *sent)?)?;
        samples.mixed_focus_frame.push((frame - sent) as f64);
    }

    Ok(())
}

fn finish(session: &mut Session, ctx: &mut Ctx) -> Result<Vec<TraceEvent>> {
    session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))
}

/// Client receipt timestamps, compositor trace spans and private wm scheduler CPU.
pub fn mixed_xwayland(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (maps, properties, windows) = (count, count, 2);
    let mut samples = Samples::default();
    let (width, height) = parse_size(&ctx.size)?;
    // The second window sits to the right in the default ultrawide layout.
    let (left, right) = ("Super+Left", "Super+Right");

    let (to_native, to_x11) = if width >= 3 * height {
        (right, left)
    } else {
        (left, right)
    };
    let mut session = Session::start(ctx, Opts::new(count + maps + windows + TRACE_SLACK_EVENTS))?;
    let run = XRun::new(&session)?;
    let (anchor, cold_connect_ns) = run.client(&mut session, "keys", 0)?;

    for _ in 0..maps {
        let (mut client, _) = run.client(&mut session, "keys", 0)?;
        stop(&mut client);
        anchor.receive(Some("enter"), ctx.timeout)?;
    }

    let bench = session.bench.clone();
    let native = session.spawn(
        &bench,
        &["surface", "keys"],
        &[],
        [Io::Null, Io::Pipe, Io::Log],
    )?;
    native.receive(Some("enter"), ctx.timeout)?;
    samples.native_key = measure_keys(&mut session, &native, count)?;
    session.send(to_x11)?;
    anchor.receive(Some("enter"), ctx.timeout)?;
    samples.x_key = measure_keys(&mut session, &anchor, count)?;
    let sends = alternate_focus(&mut session, [&native, &anchor], [to_native, to_x11], count)?;
    measure_property_cpu(&mut session, &run, &mut samples, properties, windows)?;
    let trace = finish(&mut session, ctx)?;
    let times = trace_times(&trace);
    record_trace_samples(
        &mut samples,
        &times,
        &sends,
        cold_connect_ns,
        (maps, windows),
    )?;

    Ok(vec![
        ("Xwayland key".into(), samples.x_key),
        ("Xwayland focus/frame".into(), samples.mixed_focus_frame),
        ("Xwayland map/frame".into(), samples.map_frame),
        (
            "Xwayland cold connect/frame".into(),
            samples.cold_connect_frame,
        ),
        ("Xwayland configure".into(), samples.configure),
        (
            "Xwayland property/configure CPU/event".into(),
            samples.property_configure_cpu,
        ),
    ])
}

/// Compositor frame intervals for a FIFO Vulkan XCB client.
pub fn xwayland_cadence(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let frames = 2 * (count + WARMUP + 1);
    let mut session = Session::start(ctx, Opts::new(frames))?;
    let run = XRun::new(&session)?;
    run.run_cube(&mut session, frames)?;
    let trace = finish(&mut session, ctx)?;
    let times = trace_times(&trace);

    let [mapped] = times["map"][..] else {
        return Err("expected exactly one map event".into());
    };

    let start = times["frame"].partition_point(|at| *at <= mapped) + WARMUP;
    let stamps: Vec<i64> = times["frame"]
        .iter()
        .copied()
        .skip(start)
        .take(count + 1)
        .collect();
    let gaps = stamps
        .windows(2)
        .map(|pair| (pair[1] - pair[0]) as f64)
        .collect();

    Ok(vec![("Xwayland Vulkan XCB frame interval".into(), gaps)])
}

/// One virtual press through Xwayland to its client's KeyPress.
pub fn xwayland_key_delivery(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let run = XRun::new(&session)?;
    let (target, _) = run.client(&mut session, "keys", 0)?;
    let samples = measure_keys(&mut session, &target, count)?;
    finish(&mut session, ctx)?;

    Ok(vec![("Xwayland key delivery".into(), samples)])
}

/// One virtual move through Xwayland to its client's MotionNotify.
pub fn xwayland_motion_delivery(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let run = XRun::new(&session)?;
    let (target, _) = run.client(&mut session, "motion", 0)?;
    let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
    let (width, height) = parse_size(&ctx.size)?;
    let (center_x, y) = (width / 2, height / 2);
    pointer.command(&format!("move {center_x} {y}"))?;
    let mut spans = Vec::new();

    for index in 0..count + WARMUP {
        let x = center_x
            + if index % 2 == 0 {
                MOTION_STEP
            } else {
                -MOTION_STEP
            };
        let sent = pointer.command(&format!("move {x} {y}"))?;

        loop {
            let line = prefixed(&target, "motion ", ctx.timeout)?;
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [_, stamp, root_x, root_y] = parts[..] else {
                return Err(format!("bad motion line {line:?}"));
            };

            let received = number(stamp)?;

            if received >= sent && (number(root_x)?, number(root_y)?) == (x, y) {
                spans.push((received - sent) as f64);
                break;
            }
        }
    }

    finish(&mut session, ctx)?;

    Ok(vec![(
        "Xwayland pointer motion delivery".into(),
        spans.into_iter().skip(WARMUP).collect(),
    )])
}

/// A settled X11 client with no input or updates.
pub fn xwayland_idle(ctx: &mut Ctx, _count: usize) -> Result<Results> {
    let mut session = Session::start(ctx, Opts::new(0))?;
    let run = XRun::new(&session)?;
    let _client = run.client(&mut session, "keys", 0)?;
    // The first callback can reach the client before startup has drained.
    sleep(IDLE_SETTLE);
    ctx.observe(session.wm.pid(), super::resources::Edge::Start)?;
    sleep(Duration::from_secs(1));
    finish(&mut session, ctx)?;

    Ok(vec![("Xwayland idle".into(), Vec::new())])
}
