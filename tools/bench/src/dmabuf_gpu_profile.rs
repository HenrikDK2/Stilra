//! `dmabuf-gpu profile`: partial photo updates through the profile collector, with the frame
//! checked pixel for pixel against the wallpaper photo.

use super::{advance, client, copied, costly_readback, dump, exited, frame};
use crate::common::{Result, repo};
use crate::env::base_env;
use crate::proc::sample;
use crate::session::Session;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The collector (`stilra-profile`, still Python) with the session's environment.
struct Collector {
    command: Vec<String>,
    env: Vec<(String, Option<String>)>,
    folder: PathBuf,
    stopped: bool,
}

impl Collector {
    fn run(&self, verb: &[&str]) -> Command {
        let mut command = Command::new(&self.command[0]);
        command.args(&self.command[1..]).args(verb);

        for (name, value) in &self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }

        command
    }

    fn start(session: &Session, extra: &[(&str, &str)]) -> Result<Self> {
        let root = repo::root();
        let cli = profile_cli(root)?;
        let mut env = base_env(&session.path);
        env.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Some((*v).to_owned()))),
        );
        let mut collector = Self {
            command: vec![cli.display().to_string()],
            env,
            folder: PathBuf::new(),
            stopped: false,
        };

        // stderr stays inherited: the collector's worker keeps it open after `start` exits.
        let output = collector
            .run(&["start", "--no-perf"])
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err("profile start failed".into());
        }

        collector.folder = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());

        Ok(collector)
    }

    fn stop(&mut self) -> Result<()> {
        self.stopped = true;
        let status = self
            .run(&["stop"])
            .stdout(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;

        status
            .success()
            .then_some(())
            .ok_or_else(|| "profile stop failed".into())
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if !self.stopped {
            let _ = self
                .run(&["stop"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// The Rust `stilra-profile` collector CLI (STILRA_PROFILE_BIN, else the cargo target dir).
fn profile_cli(root: &Path) -> Result<PathBuf> {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or(root.join("target"), PathBuf::from);
    let cli = std::env::var_os("STILRA_PROFILE_BIN")
        .map_or(target.join("debug/stilra-profile"), PathBuf::from);

    if cli.is_file() {
        return Ok(cli);
    }

    Err(format!(
        "stilra-profile not found at {}; build it (cargo build -p stilra-profile) \
         or set STILRA_PROFILE_BIN",
        cli.display()
    ))
}

pub fn run(bin: &Path, env: &[(&str, &str)], width: usize, height: usize) -> Result<()> {
    let size = format!("{width}x{height}");
    let mut s = Session::start(bin, &["--size", &size], env, None)?;
    let photo = s.path.join("photo.ppm");
    let made = Command::new(bin.join("wm-bench"))
        .args(["wallpaper", &size, "17"])
        .arg(&photo)
        .status()
        .map_err(|e| e.to_string())?;

    if !made.success() {
        return Err("wm-bench wallpaper failed".into());
    }

    let rgb = crate::frame::Ppm::parse(&std::fs::read(&photo).map_err(|e| e.to_string())?)?.data;
    // The client scene is little-endian ARGB: B, G, R, 255 per pixel.
    let mut scene = Vec::with_capacity(width * height * 4);

    for pixel in rgb.as_chunks::<3>().0 {
        scene.extend([pixel[2], pixel[1], pixel[0], 255]);
    }

    let scene_path = s.path.join("photo.argb");
    std::fs::write(&scene_path, scene).map_err(|e| e.to_string())?;
    let copy_env = [
        ("WM_COPY_WIDTH".to_owned(), width.to_string()),
        ("WM_COPY_HEIGHT".to_owned(), height.to_string()),
        (
            "WM_COPY_PIXELS".to_owned(),
            scene_path.display().to_string(),
        ),
    ];
    let extra: Vec<(&str, &str)> = copy_env
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut collector = Collector::start(&s, &extra)?;
    let mut p = client(&mut s, "dma-gpu-profile", &copy_env)?;
    frame(&s, &mut p)?;
    let verify = |selected: bool| -> Result<()> {
        let ppm = dump(&s)?;

        // The default tiled window has a two-pixel border.
        for y in 0..height - 4 {
            let start = ((y + 2) * width + 2) * 3;
            let length = (width - 4) * 3;
            let mut row = rgb[y * width * 3..y * width * 3 + length].to_vec();

            if selected && y < height / 4 {
                row.iter_mut()
                    .step_by(3)
                    .take(width / 4)
                    .for_each(|v| *v ^= 0x80);
            }

            if ppm.data[start..start + length] != row[..] {
                return Err(format!(
                    "frame row {y} differs from the photo (selected {selected})"
                ));
            }
        }

        Ok(())
    };

    let mut samples = vec![frame(&s, &mut p)?];
    verify(true)?;

    for _ in 0..99 {
        samples.push(frame(&s, &mut p)?);
    }

    verify(false)?;
    let before = sample(s.wm_pid)?;
    std::thread::sleep(Duration::from_secs(1)); // Bench-only idle window.
    let after = sample(s.wm_pid)?;
    advance(&mut p)?;
    exited(&p)?;
    collector.stop()?;
    let (surface, readbacks) = costly_readback(&collector.folder.join("report.json"))?;
    println!(
        "Costly clients: surface #{surface}, {readbacks} readbacks, steady-state readback warning"
    );
    copied(&s.finish()?)?;
    let mut latency: Vec<f64> = samples.iter().map(|(ms, _)| *ms).collect();
    latency.sort_by(f64::total_cmp);
    let cpu = samples.iter().map(|(_, ms)| ms).sum::<f64>() / samples.len() as f64;
    println!(
        "{size} photo selection p50 {:.3} ms p99 {:.3} ms CPU {cpu:.3} ms \
            PSS {} KiB idle voluntary switches {}/s",
        latency[49],
        latency[98],
        before.pss_kib,
        after.voluntary - before.voluntary
    );

    Ok(())
}
