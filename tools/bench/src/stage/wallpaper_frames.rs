//! Wallpaper crossfade frame-time workload, parsed from the client's protocol log
//! (port of desktop_wallpaper.py).

use super::components::{STAMP, dropped, finish, regex};
use super::kids::{terminate, wait_exit};
use super::launch::{Io, Opts};
use super::lines::Kid;
use super::session::{Session, WARMUP};
use super::{Ctx, Results};
use crate::common::Result;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

const SLIDE_COUNT: usize = 2;
const SLIDE_SEED_BASE: usize = 29;
const OVERALL_DEADLINE: Duration = Duration::from_secs(120);

/// Create the slide images the wallpaper client cycles through.
fn write_slides(ctx: &Ctx, session: &Session, folder: &Path) -> Result<()> {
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
        let status = std::process::Command::new(&session.bench)
            .args(["wallpaper", &ctx.size, &seed])
            .arg(&image)
            .status()
            .map_err(|e| e.to_string())?;

        if !status.success() {
            return Err(format!("wm-bench wallpaper failed: {status}"));
        }
    }

    Ok(())
}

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
    write_slides(ctx, &session, &folder)?;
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
