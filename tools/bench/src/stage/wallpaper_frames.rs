//! Wallpaper crossfade frame-time workload, parsed from the client's protocol log
//! (port of desktop_wallpaper.py).

use super::components::{STAMP, dropped, finish, regex};
use super::kids::{terminate, wait_exit};
use super::launch::{Io, Opts};
use super::lines::Kid;
use super::session::{Session, WARMUP};
use super::{Ctx, Results};
use crate::common::Result;
use std::time::{Duration, Instant};

const OVERALL_DEADLINE: Duration = Duration::from_secs(120);

/// Nanoseconds from each frame callback `done` to the following commit.
fn transition_samples(client: &Kid, count: usize, timeout: Duration) -> Result<Vec<f64>> {
    let stamp = regex(STAMP)?;
    let request = regex(r"\.frame\((?:new id )?wl_callback[#@](\d+)")?;
    let mut samples = Vec::new();
    let (mut callback, mut start): (Option<String>, Option<f64>) = (None, None);
    let end = Instant::now() + OVERALL_DEADLINE;

    while samples.len() < count {
        let left = end
            .checked_duration_since(Instant::now())
            .ok_or("wallpaper transition did not produce enough frames")?;
        let line = client.receive(None, left.min(timeout))?;
        let Some(now) = stamp
            .captures(&line)
            .and_then(|c| c.get(1)?.as_str().parse::<f64>().ok())
        else {
            continue;
        };

        if let Some(found) = request.captures(&line) {
            callback = found.get(1).map(|g| g.as_str().to_owned());
        }

        if let Some(id) = &callback
            && regex(&format!(r"wl_callback[#@]{id}\.done"))?.is_match(&line)
        {
            start = Some(now);
        }

        if let Some(begin) = start.filter(|_| line.contains(".commit()")) {
            samples.push(((now - begin) * 1e6).round());
            start = None;
        }
    }

    Ok(samples)
}

pub fn wallpaper(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let opts = Opts {
        wallpaper: false,
        ..Opts::new(0)
    };

    let mut session = Session::start(ctx, opts)?;
    let folder = session.path.join("slides");
    super::wallpaper::slides(ctx, &session.bench, &folder, |error| error.to_string())?;
    let program = session.bench.with_file_name("wallpaper");
    let args = [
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
    ];
    let env = [("WAYLAND_DEBUG".to_owned(), "client".to_owned())];
    let mut client = session.spawn(&program, &args, &env, [Io::Null, Io::Pipe, Io::Merge])?;
    let samples = transition_samples(&client, count + WARMUP, ctx.timeout)?;
    terminate(&client);
    let _ = wait_exit(&mut client, ctx.timeout);
    finish(&mut session, ctx)?;

    Ok(vec![(
        "Wallpaper transition frame".into(),
        dropped(samples),
    )])
}
