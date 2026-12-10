//! Helper clients of the effects benchmark: wallpaper layer and focus latency.

use crate::client::Pipes;
use crate::common::Result;
use crate::common::json::Json;
use crate::session::Session;
use crate::slot;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FOCUS_ITERATIONS: &str = "32";
const SYNTHETIC_GRADIENT: &str = "synthetic-gradient";
// Wallpaper seeds and gradients: the second slide only exists for the fade transition.
const FIRST_SLIDE: (&str, u32, [u8; 6]) = ("a.ppm", 29, [0, 31, 96, 230, 127, 81]);
const SECOND_SLIDE: (&str, u32, [u8; 6]) = ("b.ppm", 30, [70, 20, 190, 115, 217, 67]);
const FADE_OPTIONS: [&str; 8] = [
    "--order",
    "sorted",
    "--interval",
    "100ms",
    "--duration",
    "1200ms",
    "--transition",
    "fade",
];

/// Immutable wallpaper images shared by sessions of this output size.
fn write_slides(binary: &Path, folder: &Path, size: &str, animate: bool) -> Result<PathBuf> {
    let slides = if animate {
        vec![FIRST_SLIDE, SECOND_SLIDE]
    } else {
        vec![FIRST_SLIDE]
    };

    for (name, seed, gradient) in slides {
        let path = folder.join(name);

        if path.exists() {
            continue;
        }

        if std::env::var("WM_BENCH_WALLPAPER").as_deref() == Ok(SYNTHETIC_GRADIENT) {
            let data = [b"P6\n2 1\n255\n".as_slice(), &gradient].concat();
            fs::write(&path, data).map_err(|e| e.to_string())?;
        } else {
            let mut command = Command::new(binary.join("wm-bench"));
            command
                .args(["wallpaper", size, &seed.to_string()])
                .arg(&path);
            slot::mark_child(&mut command);
            let status = command.status().map_err(|e| e.to_string())?;

            if !status.success() {
                return Err(format!("wm-bench wallpaper failed: {status}"));
            }
        }
    }

    Ok(folder.join(FIRST_SLIDE.0))
}

/// Launch the wallpaper client, a static image or a fading slideshow.
pub fn start_wallpaper(
    binary: &Path,
    session: &mut Session,
    folder: &Path,
    size: &str,
    fade: bool,
) -> Result<()> {
    let image = write_slides(binary, folder, size, fade)?;
    let mut options = vec![
        "-i".to_owned(),
        (if fade { folder } else { &image }).display().to_string(),
    ];
    options.extend(["-m".into(), "stretch".into()]);

    if fade {
        options.extend(FADE_OPTIONS.map(String::from));
    }

    let env = [
        ("WAYLAND_DEBUG".to_owned(), "1".to_owned()),
        (
            "XDG_CONFIG_HOME".to_owned(),
            session.path.join("wallpaper-config").display().to_string(),
        ),
    ];
    let pipes = Pipes {
        stdin: false,
        stdout: false,
        stderr: true,
    };

    let mut proc = session.spawn(&binary.join("wallpaper"), &options, &env, pipes)?;
    let mut stderr = proc.stderr.take().ok_or("wallpaper stderr")?;
    let mut text = String::new();

    loop {
        text.clear();

        if stderr.read_line(&mut text).map_err(|e| e.to_string())? == 0 {
            return Err("wallpaper exited before entering the output".into());
        }

        if text.contains("wl_surface") && text.contains(".enter") {
            break;
        }
    }

    // Keep draining so the debug log never blocks the client.
    std::thread::spawn(move || {
        let mut sink = BufReader::new(stderr);
        let mut line = String::new();

        while sink.read_line(&mut line).is_ok_and(|n| n > 0) {
            line.clear();
        }
    });

    Ok(())
}

/// Median send-to-frame focus latency in µs with the given compositor config.
pub fn focus_latency_us(binary: &Path, size: &str, config: &str) -> Result<f64> {
    let directory = crate::stage::runner::tempdir("wm-effects-focus")?;
    let file = directory.join("config");
    fs::write(&file, config).map_err(|e| e.to_string())?;
    let mut command = Command::new(binary.join("wm-bench"));
    command
        .args([
            "latency",
            "--scenario",
            "focus",
            "--iterations",
            FOCUS_ITERATIONS,
            "--output",
        ])
        .arg(directory.join("focus.json"))
        .env("WM_BENCH_SIZE", size)
        .env("WM_BENCH_CONFIG", &file)
        .stdout(Stdio::null());
    slot::mark_child(&mut command);
    let status = command.status().map_err(|e| e.to_string())?;
    let result = fs::read_to_string(directory.join("focus.json"));
    let _ = fs::remove_dir_all(&directory);

    if !status.success() {
        return Err(format!("wm-bench latency failed: {status}"));
    }

    let parsed = Json::parse(&result.map_err(|e| e.to_string())?)?;

    parsed
        .get("metrics_ns")
        .get("send_frame")
        .get("p50")
        .as_f64()
        .map(|nanos| nanos / 1000.0)
        .ok_or_else(|| "focus: no send_frame p50".into())
}
