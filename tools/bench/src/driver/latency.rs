//! Keyboard-to-frame latency of the focus and launch scenarios (port of driver_latency.py).

use super::analysis::{Trial, analyze};
use super::{failures_json, finish_session, num, wm_error};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::Ctx;
use crate::stage::launch::Opts;
use crate::stage::lines::{Kid, REDRAWS};
use crate::stage::pointer::{Surface, parse_size};
use crate::stage::report::obj;
use crate::stage::resources::cpu_time;
use crate::stage::session::{Session, WARMUP, WORKERS};
use crate::stage::trace::clock_ns;
use std::sync::atomic::Ordering;

// Linux evdev key codes of the injected combos, as reported by the compositor trace.
const KEY_ENTER: u32 = 28;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;

/// Combo to inject and the client event that ends the trial.
#[derive(Debug, PartialEq)]
pub struct Step {
    pub combo: &'static str,
    pub key_code: u32,
    pub other: bool,
    pub event: &'static str,
}

/// Focus alternates between two clients; launch re-injects Super+Return.
pub fn next_step(index: usize, paired: bool, size: &str) -> Result<Step> {
    if !paired {
        return Ok(Step {
            combo: "Super+Return",
            key_code: KEY_ENTER,
            other: false,
            event: "leave",
        });
    }

    let (width, height) = parse_size(size)?;
    // Ultrawide outputs use the centered layout: the second window sits right of the anchor.
    let mirrored = width >= 3 * height;
    let right = ("Super+Right", KEY_RIGHT);
    let left = ("Super+Left", KEY_LEFT);

    let (combo, key_code) = if index.is_multiple_of(2) != mirrored {
        right
    } else {
        left
    };

    Ok(Step {
        combo,
        key_code,
        other: index % 2 == 1,
        event: "enter",
    })
}

fn is_timeout(error: &str) -> bool {
    error.starts_with("timed out")
}

struct Run<'a> {
    scenario: &'a str,
    count: usize,
    load: bool,
    redraw: bool,
    cpu: bool,
}

/// One `n`-trial run on an open session; the trials of the measured part.
fn inject(
    ctx: &Ctx,
    session: &mut Session,
    anchor: &Kid,
    other: Option<&Kid>,
    run: &Run,
) -> Result<(Vec<Trial>, i64)> {
    let mut trials = Vec::new();
    let mut cpu_ns = 0;

    for index in 0..run.count + WARMUP {
        let step = next_step(index, other.is_some(), &ctx.size)?;

        let target = if step.other {
            other.unwrap_or(anchor)
        } else {
            anchor
        };
        let record = run.cpu && index >= WARMUP;

        let before = if record {
            cpu_time(session.wm.pid())?
        } else {
            0
        };
        let sent = session.send(step.combo)?;

        let timed_out = match target.receive(Some(step.event), ctx.timeout) {
            Ok(_) => false,
            Err(error) if is_timeout(&error) => true,
            Err(error) => return Err(error),
        };

        if run.redraw && !timed_out {
            // Both windows restyle: wait for each redraw's frame callback.
            for client in [Some(anchor), other].into_iter().flatten() {
                client.receive(Some("redraw"), ctx.timeout)?;
            }
        }

        let end = clock_ns()?;

        if record {
            cpu_ns += cpu_time(session.wm.pid())? - before;
        }

        if index >= WARMUP {
            trials.push(Trial {
                send_ns: sent,
                cutoff_ns: end,
                key_code: step.key_code,
                timed_out,
            });
        }

        if timed_out {
            if index < WARMUP {
                return Err(format!("warm-up timed out: {}", step.combo));
            }

            break; // lost synchronization; do not borrow the next effect
        }

        if other.is_none() {
            session.send("Super+D")?;
            anchor.receive(Some("enter"), ctx.timeout)?;
        }
    }

    Ok((trials, cpu_ns))
}

/// Run `count` measured trials (after warm-up) and return the analyzed result.
pub fn latency(ctx: &mut Ctx, scenario: &str, count: usize, load: bool, cpu: bool) -> Result<Json> {
    let mut session = Session::start(ctx, Opts::new(count + WARMUP))?;

    if load {
        session.workers()?;
    }

    let focus = scenario == "focus";
    let redraw = focus && ctx.var("WM_BENCH_FOCUS_REDRAW") == Some("1");

    let shape = if redraw {
        (Some("activate-frames"), Some("full"))
    } else {
        (None, None)
    };
    let content = redraw.then_some("browser");
    let first = Surface {
        animate: load,
        content,
        damage: shape.1,
        mode: shape.0,
        ..Surface::default()
    };

    let anchor = session.surface(ctx.timeout, first)?;
    let second = Surface {
        content: Some("browser"),
        damage: shape.1,
        mode: shape.0,
        ..Surface::default()
    };

    let other = if focus {
        Some(session.surface(ctx.timeout, second)?)
    } else {
        None
    };
    let redraws_before = REDRAWS.load(Ordering::Relaxed);

    if other.is_some() {
        anchor.receive(Some("leave"), ctx.timeout)?;
    }

    let run = Run {
        scenario,
        count,
        load,
        redraw,
        cpu,
    };

    let (trials, cpu_ns) = inject(ctx, &mut session, &anchor, other.as_ref(), &run)
        .map_err(|e| wm_error(&session, e))?;

    finish_session(ctx, &mut session)?;
    let trace = std::fs::read_to_string(session.path.join("trace")).map_err(|e| e.to_string())?;
    let result = analyze(&trace, &trials, scenario);
    let mut fields = vec![
        ("scenario", Json::Str(run.scenario.to_owned())),
        ("requested", num(count)),
        ("load", Json::Bool(run.load)),
        ("workers", num(if load { WORKERS } else { 0 })),
        ("animated_surfaces", num(usize::from(load))),
        ("pacing", Json::Str("keyboard focus events".into())),
        ("warmup", num(WARMUP)),
    ];

    if cpu {
        let per_frame = cpu_ns as f64 / count as f64;
        fields.push(("wm_cpu_ns_per_frame", Json::Num(per_frame)));
    }

    if redraw {
        let seen = REDRAWS.load(Ordering::Relaxed) - redraws_before;
        let per_focus = seen as f64 / (count + WARMUP) as f64;
        eprintln!("client_redraws_per_focus {per_focus}");
        fields.push(("client_redraws_per_focus", Json::Num(per_focus)));
    }

    fields.extend([
        ("metrics_ns", result.metrics),
        ("failures", failures_json(&result.failures)),
        ("malformed_lines", num(result.malformed)),
        ("attempted", num(result.attempted)),
    ]);

    Ok(obj(fields))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_alternates_and_launch_repeats() {
        let step = |index, paired, size| next_step(index, paired, size).unwrap();

        assert_eq!(step(0, true, "800x600").combo, "Super+Right");
        assert_eq!(step(1, true, "800x600").combo, "Super+Left");
        assert!(step(1, true, "800x600").other);
        assert_eq!(step(0, true, "3600x1200").combo, "Super+Left");
        assert_eq!(step(0, false, "800x600").combo, "Super+Return");
        assert!(next_step(0, true, "wide").is_err());
    }
}
