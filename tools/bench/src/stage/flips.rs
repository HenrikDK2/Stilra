//! Input to simulated KMS presentation on a fixed-refresh output (port of desktop_input.py).

use super::launch::{Io, Opts};
use super::pointer::{PointerClient, parse_size};
use super::session::{Session, TraceEvent, WARMUP};
use super::trace::clock_ns;
use super::{Ctx, Results};
use crate::common::Result;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Key,
    Click,
    Cursor,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Key => "key",
            Mode::Click => "click",
            Mode::Cursor => "cursor",
        }
    }
}

const FAKE_ENVIRONMENT: [(&str, &str); 3] = [
    ("WM_BENCH_KMS_FAKE", "clock"),
    ("WM_BENCH_DAMAGE", "cell"),
    ("WM_BENCH_CONTENT", "terminal"),
];

struct Response {
    received: i64,
    commit: i64,
    callback: i64,
}

pub fn key_to_flip(ctx: &mut Ctx, n: usize) -> Result<Results> {
    input_frames(ctx, n, Mode::Key)
}

pub fn click_to_flip(ctx: &mut Ctx, n: usize) -> Result<Results> {
    input_frames(ctx, n, Mode::Click)
}

pub fn cursor_to_flip(ctx: &mut Ctx, n: usize) -> Result<Results> {
    input_frames(ctx, n, Mode::Cursor)
}

fn input_frames(ctx: &mut Ctx, n: usize, mode: Mode) -> Result<Results> {
    let outcome = ctx.scoped(&FAKE_ENVIRONMENT, |ctx| run(ctx, n, mode));

    let (mut starts, responses, end, trace) = outcome?;
    let starts = starts.split_off(WARMUP);
    let mut boundaries = starts.clone();
    boundaries.push(end);
    let flips = presentation_spans(&trace, &boundaries, mode == Mode::Cursor)?;
    let elapsed: Vec<f64> = starts
        .iter()
        .zip(&flips)
        .map(|(s, f)| (f - s) as f64)
        .collect();

    if mode == Mode::Cursor {
        return Ok(vec![("Pointer motion to cursor flip".into(), elapsed)]);
    }

    let responses = &responses[WARMUP..];

    if responses
        .iter()
        .zip(&flips)
        .any(|(r, f)| !(r.commit <= *f && *f <= r.callback))
    {
        return Err(format!(
            "{}: flip is outside commit-to-callback span",
            mode.name()
        ));
    }

    let label = capitalized(mode.name());
    let each = |value: &dyn Fn(&Response) -> i64, sign: i64| -> Vec<f64> {
        starts
            .iter()
            .zip(responses)
            .map(|(s, r)| (sign * (value(r) - s)) as f64)
            .collect()
    };

    Ok(vec![
        (format!("{label} to client flip"), elapsed),
        (
            format!("{label} to response commit"),
            each(&|r| r.commit, 1),
        ),
        (
            format!("{label} response commit to flip"),
            flips
                .iter()
                .zip(responses)
                .map(|(f, r)| (f - r.commit) as f64)
                .collect(),
        ),
        (
            format!("{label} delivery before response"),
            each(&|r| r.received, 1),
        ),
    ])
}

fn capitalized(name: &str) -> String {
    name[..1].to_uppercase() + &name[1..]
}

type Run = (Vec<i64>, Vec<Response>, i64, Vec<TraceEvent>);

fn run(ctx: &mut Ctx, n: usize, mode: Mode) -> Result<Run> {
    let mut session = Session::start(ctx, Opts::new(n + WARMUP))?;
    let bench = session.bench.clone();
    let kind = format!("{}-frames", mode.name());
    let mut args = vec!["surface", kind.as_str()];

    if mode != Mode::Cursor {
        args.push("fullscreen");
    }

    let client = session.spawn(&bench, &args, &[], [Io::Null, Io::Pipe, Io::Log])?;
    let mut entered = false;

    loop {
        let event = client.receive(None, ctx.timeout)?;

        if event == "shown" {
            break;
        }

        entered |= event == "pointer-enter";
    }

    let (width, height) = parse_size(&ctx.size)?;
    let (x, y) = (width / 2, height / 2);
    let mut pointer = None;

    if mode != Mode::Key {
        let mut p = PointerClient::start(&mut session, ctx.timeout)?;

        if !entered {
            p.command(&format!("move {x} {y}"))?;
            client.receive(Some("pointer-enter"), ctx.timeout)?;
        }

        pointer = Some(p);
    }

    let (mut starts, mut responses) = (Vec::new(), Vec::new());

    for index in 0..n + WARMUP {
        let start = match (&mut pointer, mode) {
            (Some(p), Mode::Cursor) => {
                p.command(&format!("move {} {y}", x + 1 + (index as i64 % 2)))?
            }
            (Some(p), _) => p.command("button left down")?,
            (None, _) => session.send("a")?,
        };

        starts.push(start);

        if mode != Mode::Cursor {
            responses.push(response(&client, ctx, mode, start)?);
        }

        client.receive(Some("shown"), ctx.timeout)?;

        if let (Some(p), Mode::Click) = (&mut pointer, mode) {
            p.command("button left up")?;
        }
    }

    let end = clock_ns()?;
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    Ok((starts, responses, end, trace))
}

fn response(client: &super::lines::Kid, ctx: &Ctx, mode: Mode, start: i64) -> Result<Response> {
    let (mut received, mut commit, mut callback) = (None, None, None);

    for _ in 0..3 {
        let line = client.receive(None, ctx.timeout)?;
        let (name, value) = line
            .split_once(' ')
            .ok_or_else(|| format!("response line {line:?}"))?;
        let value: i64 = value
            .trim()
            .parse()
            .map_err(|_| format!("response line {line:?}"))?;

        match name {
            "received" => received = Some(value),
            "commit" => commit = Some(value),
            "callback" => callback = Some(value),
            _ => return Err(format!("response line {line:?}")),
        }
    }

    let (Some(received), Some(commit), Some(callback)) = (received, commit, callback) else {
        return Err("incomplete response stamps".into());
    };

    if !(start <= received && received <= commit && commit <= callback) {
        return Err(format!(
            "{}: input response timestamps out of order",
            mode.name()
        ));
    }

    Ok(Response {
        received,
        commit,
        callback,
    })
}

/// Kernel flip stamps, one per measured span; cursor flips must follow a plane position change.
fn presentation_spans(trace: &[TraceEvent], boundaries: &[i64], cursor: bool) -> Result<Vec<i64>> {
    let (mut flips, mut positions) = (Vec::new(), Vec::new());
    let mut previous = None;

    for event in trace {
        let position = match event.name.as_str() {
            "kms-cursor-x" => event.arg.trim().parse::<i64>().ok(),
            "kms" => event
                .arg
                .split_once(" cursor#")
                .and_then(|(_, rest)| rest.split_once("CRTC_X="))
                .and_then(|(_, rest)| rest.split(',').next())
                .and_then(|text| text.trim().parse().ok()),
            "present_kernel_ns" => {
                flips.push(
                    event
                        .arg
                        .trim()
                        .parse::<i64>()
                        .map_err(|_| "present_kernel_ns")?,
                );
                continue;
            }
            _ => continue,
        };

        if position.is_some() && position != previous {
            positions.push(event.stamp);
            previous = position;
        }
    }

    let (first, last) = (boundaries[0], boundaries[boundaries.len() - 1]);
    let matched: Vec<i64> = flips
        .iter()
        .copied()
        .filter(|f| *f >= first && *f < last)
        .collect();
    let ordered = boundaries
        .windows(2)
        .zip(&matched)
        .all(|(w, f)| w[0] <= *f && *f < w[1]);

    if matched.len() != boundaries.len() - 1 || !ordered {
        let kind = if cursor { "cursor" } else { "client" };

        return Err(format!("expected one {kind} flip per measured span"));
    }

    for (start, flip) in boundaries.iter().zip(&matched) {
        // Fake DRM timestamps truncate to whole microseconds.
        let count = positions
            .iter()
            .filter(|p| **p >= *start && **p <= flip + 999)
            .count();

        if cursor && count != 1 {
            return Err("cursor flip lacked a matching cursor-plane position change".into());
        }
    }

    Ok(matched)
}
