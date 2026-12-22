//! bench-stress client mix: real apps (Firefox, Files, foot) plus `wm-bench surface` fillers
//! shaped like the owner's desktop at fractional scale (scale-2 buffers, so every filler has a
//! placement; half with a transparent shadow, so corner detection runs; a quarter animating).

use crate::client::Pipes;
use crate::common::Result;
use crate::session::Session;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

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
    /// A client that redraws on key and pointer input, for the input trace.
    Echo,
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
    pending: Vec<Receiver<()>>,
    budget: Duration,
    pub unconfirmed: usize,
}

impl Launcher {
    /// The directory tree the file manager lists.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn new(session: &Session, bin: &Path) -> Result<Self> {
        let page = session.join("stress.html");
        fs::write(&page, PAGE).map_err(|e| e.to_string())?;

        Ok(Self {
            bin: bin.to_owned(),
            page,
            folder: populate(&session.path)?,
            firefox: 0,
            pending: Vec::new(),
            budget: Duration::from_secs(10),
            unconfirmed: 0,
        })
    }

    /// Wait until every launched filler is on screen. Only time spent on one that never
    /// arrives comes off the budget, so a broken client costs a run ten seconds at most.
    pub fn wait_for_fillers(&mut self) {
        for ready in self.pending.drain(..) {
            let start = Instant::now();
            if ready.recv_timeout(self.budget).is_err() {
                self.unconfirmed += 1;
                self.budget = self.budget.saturating_sub(start.elapsed());
            }
        }
    }

    pub fn launch(&mut self, session: &mut Session, kind: Kind) -> Result<u32> {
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
                let args: Vec<String> = [
                    "--new-instance",
                    "--no-remote",
                    "--profile",
                    &profile.display().to_string(),
                    &self.page.display().to_string(),
                ]
                .map(str::to_owned)
                .into();
                let env: Vec<(String, String)> = [
                    ("MOZ_ENABLE_WAYLAND", "1"),
                    ("MOZ_DISABLE_CONTENT_SANDBOX", "1"),
                    ("MOZ_DISABLE_RDD_SANDBOX", "1"),
                    ("MOZ_DISABLE_GMP_SANDBOX", "1"),
                    ("MOZ_DISABLE_SOCKET_PROCESS_SANDBOX", "1"),
                    ("MOZ_CRASHREPORTER_DISABLE", "1"),
                ]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into();

                ("firefox".into(), args, env)
            }
            Kind::Files => (
                self.bin.join("stilra-files"),
                vec![self.folder.display().to_string()],
                Vec::new(),
            ),
            Kind::Terminal => ("foot".into(), Vec::new(), Vec::new()),
            Kind::Filler(index) => filler(&self.bin, index),
            Kind::Echo => echo(&self.bin),
        };

        let mut proc = session.spawn(&program, &args, &env, quiet)?;

        // Drain both streams even if focus never arrives. Only a synthetic client
        // speaks this protocol. Its keyboard enter proves that it has mapped.
        if let Some(mut out) = proc.stdout.take() {
            let ready = matches!(kind, Kind::Filler(_) | Kind::Echo).then(|| {
                let (tx, rx) = mpsc::channel();
                self.pending.push(rx);
                tx
            });
            std::thread::spawn(move || {
                if let Some(ready) = ready
                    && crate::client::wait_line(&mut out, "enter").is_ok()
                {
                    let _ = ready.send(());
                }
                let _ = std::io::copy(&mut out, &mut std::io::sink());
            });
        }
        if let Some(mut err) = proc.stderr.take() {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut err, &mut std::io::sink());
            });
        }

        Ok(proc.pid)
    }
}

const SIZES: [&str; 4] = ["1600x1000", "1200x900", "2000x1200", "900x700"];

/// What a client commits, for fixture recording: client, `WxH` (`auto` for real apps),
/// buffer scale, content and whether it has a shadow. Every first commit damages the whole buffer.
pub fn commit_shape(kind: Kind) -> [String; 5] {
    let (client, size, scale, content, shadow) = match kind {
        Kind::Firefox => ("firefox", "auto", 1, "page", false),
        Kind::Files => ("files", "auto", 1, "list", false),
        Kind::Terminal => ("foot", "auto", 1, "terminal", false),
        Kind::Echo => ("echo", "900x700", 1, "terminal", false),
        Kind::Filler(i) => (
            "filler",
            SIZES[i % SIZES.len()],
            2,
            if i.is_multiple_of(4) {
                "video"
            } else {
                "terminal"
            },
            i % 2 == 1,
        ),
    };
    [
        client,
        size,
        &scale.to_string(),
        content,
        &u8::from(shadow).to_string(),
    ]
    .map(str::to_owned)
}

/// `wm-bench surface echo`: commits for every key press and pointer motion or button.
fn echo(bin: &Path) -> (PathBuf, Vec<String>, Vec<(String, String)>) {
    (
        bin.join("wm-bench"),
        ["surface", "echo", "stress"].map(str::to_owned).into(),
        vec![
            ("WM_BENCH_SIZE".to_owned(), "900x700".to_owned()),
            ("WM_BENCH_CONTENT".to_owned(), "terminal".to_owned()),
        ],
    )
}

/// `wm-bench surface` filler `index`: sizes vary, scale-2 buffers on the fractional output.
fn filler(bin: &Path, index: usize) -> (PathBuf, Vec<String>, Vec<(String, String)>) {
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
        vec!["surface".into(), mode.into(), "stress".into()],
        env,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_missing_enter_does_not_hide_out_of_order_confirmations() {
        let (first, waiting) = mpsc::channel();
        let (last, ready) = mpsc::channel();
        last.send(()).unwrap();
        let mut launcher = Launcher {
            bin: PathBuf::new(),
            page: PathBuf::new(),
            folder: PathBuf::new(),
            firefox: 0,
            pending: vec![waiting, ready],
            budget: Duration::ZERO,
            unconfirmed: 0,
        };
        launcher.wait_for_fillers();
        assert_eq!(launcher.unconfirmed, 1);
        assert!(first.send(()).is_err());
        assert!(launcher.pending.is_empty());
    }

    /// Fillers start one after another, so a hundred slow ones take longer than the budget.
    #[test]
    fn fillers_that_arrive_do_not_use_up_the_budget() {
        let (senders, pending): (Vec<_>, Vec<_>) = (0..3).map(|_| mpsc::channel()).unzip();
        let mut launcher = Launcher {
            bin: PathBuf::new(),
            page: PathBuf::new(),
            folder: PathBuf::new(),
            firefox: 0,
            pending,
            budget: Duration::from_millis(500),
            unconfirmed: 0,
        };
        std::thread::spawn(move || {
            for sender in senders {
                std::thread::sleep(Duration::from_millis(200));
                sender.send(()).unwrap();
            }
        });
        launcher.wait_for_fillers();
        assert_eq!(launcher.unconfirmed, 0);
        assert_eq!(launcher.budget, Duration::from_millis(500));
    }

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
