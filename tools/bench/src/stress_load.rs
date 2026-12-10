//! bench-stress client mix: real apps (Firefox, Files, foot) plus `wm-bench surface` fillers
//! shaped like the owner's desktop at fractional scale (scale-2 buffers, so every filler has a
//! placement; half with a transparent shadow, so corner detection runs; a quarter animating).

use crate::client::Pipes;
use crate::common::Result;
use crate::session::Session;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Counts of each client kind; fillers make up the rest of `windows`.
pub struct Mix {
    pub windows: usize,
    pub firefox: usize,
    pub files: usize,
    pub terminals: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Firefox,
    Files,
    Terminal,
    Filler(usize),
}

impl Mix {
    /// The clients in launch order, the real apps spread evenly between fillers.
    pub fn plan(&self) -> Vec<Kind> {
        let apps: Vec<Kind> = std::iter::repeat_n(Kind::Firefox, self.firefox)
            .chain(std::iter::repeat_n(Kind::Files, self.files))
            .chain(std::iter::repeat_n(Kind::Terminal, self.terminals))
            .collect();
        let total = self.windows.max(apps.len());
        let mut pending = apps.iter().copied().enumerate().peekable();
        let mut plan = Vec::with_capacity(total);
        let mut filler = 0;

        for slot in 0..total {
            match pending.peek() {
                Some(&(index, kind)) if index * total / apps.len() == slot => {
                    pending.next();
                    plan.push(kind);
                }
                _ => {
                    plan.push(Kind::Filler(filler));
                    filler += 1;
                }
            }
        }

        plan
    }
}

/// A page that keeps Firefox repainting a small area, with text and rounded boxes.
const PAGE: &str = "<!doctype html><title>stress</title><style>\
    body{font:16px sans-serif;margin:24px;background:#f4f4f6}\
    .card{border-radius:14px;background:#fff;padding:16px;margin:12px 0;box-shadow:0 2px 8px #0003}\
    .spin{width:48px;height:48px;border-radius:50%;border:6px solid #39f;\
    border-top-color:transparent;\
    animation:s 1s linear infinite}@keyframes s{to{transform:rotate(360deg)}}</style>\
    <div class=spin></div><div class=card><h1>Stress page</h1><p>Lorem ipsum dolor sit amet, \
    consectetur adipiscing elit. Integer nec odio. Praesent libero. Sed cursus ante dapibus \
    diam.</p></div><div class=card><p>Sed nisi. Nulla quis sem at nibh elementum imperdiet.</p>\
    </div>";

/// Files and folders for the file manager to list.
fn populate(home: &Path) -> Result<PathBuf> {
    let root = home.join("stress-files");

    for folder in 0..12 {
        let dir = root.join(format!("folder-{folder:02}"));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        for file in 0..40 {
            let name = dir.join(format!("note-{file:03}.txt"));
            fs::write(name, format!("file {file} in folder {folder}\n"))
                .map_err(|e| e.to_string())?;
        }
    }

    Ok(root)
}

/// Launches clients into the session; each kind's setup happens once.
pub struct Launcher {
    bin: PathBuf,
    page: PathBuf,
    folder: PathBuf,
    firefox: usize,
}

impl Launcher {
    pub fn new(session: &Session, bin: &Path) -> Result<Self> {
        let page = session.join("stress.html");
        fs::write(&page, PAGE).map_err(|e| e.to_string())?;

        Ok(Self {
            bin: bin.to_owned(),
            page,
            folder: populate(&session.path)?,
            firefox: 0,
        })
    }

    pub fn launch(&mut self, session: &mut Session, kind: Kind) -> Result<()> {
        let quiet = Pipes {
            stdin: false,
            stdout: true,
            stderr: true,
        };

        let (program, args, env): (PathBuf, Vec<String>, Vec<(String, String)>) = match kind {
            Kind::Firefox => {
                let profile = session.join(&format!("firefox-{}", self.firefox));
                self.firefox += 1;
                fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
                let args = [
                    "--new-instance",
                    "--no-remote",
                    "--profile",
                    &profile.display().to_string(),
                    &self.page.display().to_string(),
                ]
                .map(str::to_owned)
                .to_vec();
                let env = [
                    ("MOZ_ENABLE_WAYLAND", "1"),
                    ("MOZ_DISABLE_CONTENT_SANDBOX", "1"),
                    ("MOZ_DISABLE_RDD_SANDBOX", "1"),
                    ("MOZ_DISABLE_GMP_SANDBOX", "1"),
                    ("MOZ_DISABLE_SOCKET_PROCESS_SANDBOX", "1"),
                    ("MOZ_CRASHREPORTER_DISABLE", "1"),
                ]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .to_vec();

                ("firefox".into(), args, env)
            }
            Kind::Files => (
                self.bin.join("files"),
                vec![self.folder.display().to_string()],
                Vec::new(),
            ),
            Kind::Terminal => ("foot".into(), Vec::new(), Vec::new()),
            Kind::Filler(index) => filler(&self.bin, index),
        };

        let mut proc = session.spawn(&program, &args, &env, quiet)?;

        // Never block a client on a full pipe: drain both streams in the background.
        for stream in [
            proc.stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            proc.stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = std::io::copy(&mut stream, &mut std::io::sink());
            });
        }

        // Real apps start slowly; give each a head start so launches do not pile up.
        if !matches!(kind, Kind::Filler(_)) {
            std::thread::sleep(Duration::from_millis(400));
        }

        Ok(())
    }
}

/// `wm-bench surface` filler `index`: sizes vary, scale-2 buffers on the fractional output.
fn filler(bin: &Path, index: usize) -> (PathBuf, Vec<String>, Vec<(String, String)>) {
    const SIZES: [&str; 4] = ["1600x1000", "1200x900", "2000x1200", "900x700"];
    let animate = index.is_multiple_of(4);
    let mut env = vec![
        ("WM_BENCH_SIZE", SIZES[index % SIZES.len()]),
        ("WM_BENCH_BUFFER_SCALE", "2"),
        (
            "WM_BENCH_CONTENT",
            if animate { "video" } else { "terminal" },
        ),
    ];

    if index % 2 == 1 {
        env.push(("WM_BENCH_SHADOW", "1"));
    }

    let env = env
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let mode = if animate { "animate" } else { "still" };

    (
        bin.join("wm-bench"),
        vec!["surface".into(), mode.into()],
        env,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_spreads_apps_between_fillers() {
        let plan = Mix {
            windows: 20,
            firefox: 2,
            files: 1,
            terminals: 1,
        }
        .plan();

        assert_eq!(plan.len(), 20);
        assert_eq!(plan.iter().filter(|k| **k == Kind::Firefox).count(), 2);
        assert_eq!(
            plan.iter().filter(|k| matches!(k, Kind::Filler(_))).count(),
            16
        );
        assert_eq!(plan[0], Kind::Firefox);
        assert!(plan[1..4].iter().all(|k| matches!(k, Kind::Filler(_))));
    }
}
