//! Owner-desktop load for bench-idle, one client mix per scenario. Shapes come from owner
//! capture 20261209T082421: Firefox's 4372x2498 buffer-scale-2 SHM toplevel with full damage,
//! its bufferless callback-loop subsurface, sampled dmabufs, a 1000 Hz mouse and the banner.

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::frame::wait_exit;
use crate::idle_scenarios::*;
use crate::session::Session;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy)]
pub struct Counts {
    pub commits: u64,
    pub cycles: u64,
    pub motion: u64,
    pub banners: u64,
}

enum Kind {
    Commit(usize),
    Motion { pointer: usize, x: u64 },
    Banner,
}

struct Task {
    period: f64,
    next: f64,
    kind: Kind,
}

/// Clients of one scenario and the periodic work that drives them.
pub struct Load {
    pub counts: Counts,
    bin: PathBuf,
    tasks: Vec<Task>,
    steps: Vec<Proc>,
    pointers: Vec<Proc>,
    loops: Vec<Arc<AtomicU64>>,
}

impl Load {
    pub fn start(name: &str, session: &mut Session, bin: &Path) -> Result<Load> {
        let mut load = Load {
            counts: Counts::default(),
            bin: bin.to_owned(),
            tasks: Vec::new(),
            steps: Vec::new(),
            pointers: Vec::new(),
            loops: Vec::new(),
        };

        let shm =
            |load: &mut Load,
             session: &mut Session,
             rate: f64,
             size: &str,
             damage: &str,
             alpha: bool| load.shm_toplevel(session, rate, size, damage, alpha);

        match name {
            "scale2-shm-2hz" => shm(&mut load, session, 2.0, SHM_SIZE, "full", false)?,
            "scale2-shm-30hz" => shm(&mut load, session, 30.0, SHM_SIZE, "full", false)?,
            "scale2-shm-4mb-30hz" => shm(&mut load, session, 30.0, SHM_SMALL, "full", false)?,
            "scale2-argb-30hz" => shm(&mut load, session, 30.0, SHM_SIZE, "full", true)?,
            "scale2-static-30hz" => shm(&mut load, session, 30.0, SHM_SIZE, "full-static", false)?,
            "scale2-argb-static-30hz" => {
                shm(&mut load, session, 30.0, SHM_SIZE, "full-static", true)?
            }
            "scale2-argb-same-30hz" => shm(&mut load, session, 30.0, SHM_SIZE, "full-same", true)?,
            "scale2-argb-line-30hz" => shm(&mut load, session, 30.0, SHM_SIZE, "line", true)?,
            // An idle repaint every 4 s: longer than the wm keeps a staging spare.
            "scale2-argb-same-idle" => shm(&mut load, session, 0.25, SHM_SIZE, "full-same", true)?,
            "callback-loop" => load.callback_loop(session)?,
            "dmabuf-sampled" => load.dmabuf_sub(session)?,
            "motion-1000hz" => load.motion(session)?,
            "animate" | "kms-frames" => load.animate(session)?,
            "banner" => load.banner(session)?,
            "desktop" => {
                load.shm_toplevel(session, 30.0, SHM_SIZE, "full", false)?;
                load.callback_loop(session)?;

                if udmabuf_available() {
                    load.dmabuf_sub(session)?;
                }

                load.motion(session)?;
                load.banner(session)?;
            }
            other => return Err(format!("unknown scenario {other}")),
        }

        Ok(load)
    }

    fn pipes(stdin: bool, stdout: bool) -> Pipes {
        Pipes {
            stdin,
            stdout,
            stderr: false,
        }
    }

    /// Firefox-like scale-2 SHM toplevel committing full damage `rate` times a second.
    fn shm_toplevel(
        &mut self,
        session: &mut Session,
        rate: f64,
        size: &str,
        damage: &str,
        alpha: bool,
    ) -> Result<()> {
        let env = [
            ("WM_BENCH_SIZE", size),
            ("WM_BENCH_BUFFER_SCALE", "2"),
            ("WM_BENCH_DAMAGE", damage),
            ("WM_BENCH_CONTENT", "video"),
            ("WM_BENCH_SHADOW", if alpha { "1" } else { "0" }),
        ];
        let mut client = tool(
            session,
            &self.bin,
            &["surface", "step"],
            &env,
            Self::pipes(true, true),
        )?;
        client.wait_stdout("shown")?;
        self.steps.push(client);
        self.tasks.push(Task {
            period: 1.0 / rate,
            next: 0.0,
            kind: Kind::Commit(self.steps.len() - 1),
        });

        Ok(())
    }

    fn callback_loop(&mut self, session: &mut Session) -> Result<()> {
        let mut client = tool(
            session,
            &self.bin,
            &["surface", "callback-loop"],
            &[("WM_BENCH_SIZE", "1600x1000")],
            Self::pipes(false, true),
        )?;
        client.wait_stdout("cycles 1")?;
        let cycles = Arc::new(AtomicU64::new(1));
        let seen = Arc::clone(&cycles);
        let mut out = client.stdout.take().ok_or("loop stdout")?;
        std::thread::spawn(move || {
            let mut text = String::new();

            while out.read_line(&mut text).is_ok_and(|n| n > 0) {
                if let Some(rest) = text.trim_end().strip_prefix("cycles ")
                    && let Ok(count) = rest.parse::<u64>()
                {
                    seen.fetch_max(count, Ordering::Relaxed);
                }

                text.clear();
            }
        });
        self.loops.push(cycles);

        Ok(())
    }

    /// Animating udmabuf subsurface under a udmabuf parent: every frame samples dmabufs.
    fn dmabuf_sub(&mut self, session: &mut Session) -> Result<()> {
        let env = [
            ("WM_BENCH_SIZE", "1280x720"),
            ("WM_BENCH_BUFFER", "udmabuf"),
        ];
        let mut client = tool(
            session,
            &self.bin,
            &["surface", "subsurface-frames", "desync"],
            &env,
            Self::pipes(false, true),
        )?;
        client.wait_stdout("sub-callback")?;
        drain(client.stdout.take().ok_or("sub stdout")?);

        Ok(())
    }

    /// 1000 Hz pointer motion over a still window, paced by wm-bench's own sleeps.
    fn motion(&mut self, session: &mut Session) -> Result<()> {
        quiet(
            session,
            &self.bin,
            &["surface", "still"],
            &[("WM_BENCH_SIZE", "800x600")],
        )?;
        let mut pointer = tool(
            session,
            &self.bin,
            &["pointer"],
            &[],
            Self::pipes(true, true),
        )?;
        drain(pointer.stdout.take().ok_or("pointer stdout")?);
        self.pointers.push(pointer);
        let period = MOTION_BATCH as f64 / MOTION_HZ as f64;
        self.tasks.push(Task {
            period,
            next: 0.0,
            kind: Kind::Motion {
                pointer: self.pointers.len() - 1,
                x: 400,
            },
        });

        Ok(())
    }

    /// An animating scale-1 SHM window: the `banner` scenario without the banner (control).
    fn animate(&mut self, session: &mut Session) -> Result<()> {
        quiet(
            session,
            &self.bin,
            &["surface", "animate"],
            &[("WM_BENCH_SIZE", "1280x720"), ("WM_BENCH_CONTENT", "video")],
        )?;

        Ok(())
    }

    /// Keep the shortcut banner up over an animating SHM window, so frames stay composed.
    fn banner(&mut self, session: &mut Session) -> Result<()> {
        self.animate(session)?;
        self.show(session)?;
        self.tasks.push(Task {
            period: BANNER_PERIOD_S,
            next: 0.0,
            kind: Kind::Banner,
        });

        Ok(())
    }

    fn show(&mut self, session: &mut Session) -> Result<()> {
        let key = session.bench_tool(
            &["key", BANNER_KEY],
            Pipes {
                stdin: false,
                stdout: true,
                stderr: false,
            },
        )?;
        wait_exit(key.pid, Duration::from_secs(20))?;
        self.counts.banners += 1;

        Ok(())
    }

    /// Callback-loop cycles reported so far, summed over loop clients.
    fn cycles(&self) -> u64 {
        self.loops
            .iter()
            .map(|count| count.load(Ordering::Relaxed))
            .sum()
    }

    fn fire(&mut self, index: usize, session: &mut Session) -> Result<()> {
        match self.tasks[index].kind {
            Kind::Commit(client) => {
                self.steps[client].send("next\n")?;
                self.steps[client].wait_stdout("shown")?;
                self.counts.commits += 1;
            }
            Kind::Motion { pointer, x } => {
                let mut text = String::new();
                let mut x = x;

                for _ in 0..MOTION_BATCH {
                    x = 400 + (x - 400 + 3) % 2400;
                    text += &format!("move {x} 500\nsleep {}\n", 1000 / MOTION_HZ);
                }

                self.pointers[pointer].send(&text)?;
                self.counts.motion += MOTION_BATCH;
                self.tasks[index].kind = Kind::Motion { pointer, x };
            }
            Kind::Banner => self.show(session)?,
        }

        Ok(())
    }

    /// Drive the clients for the measured window and count their work.
    pub fn run(&mut self, session: &mut Session, seconds: f64) -> Result<()> {
        let start = Instant::now();
        let cycles = self.cycles();

        for task in &mut self.tasks {
            task.next = 0.0;
        }

        loop {
            let now = start.elapsed().as_secs_f64();

            if now >= seconds {
                break;
            }

            let due = (0..self.tasks.len())
                .min_by(|a, b| self.tasks[*a].next.total_cmp(&self.tasks[*b].next));

            match due {
                Some(index) if self.tasks[index].next <= now => {
                    self.fire(index, session)?;
                    let after = start.elapsed().as_secs_f64();
                    let task = &mut self.tasks[index];
                    task.next = (task.next + task.period).max(after - task.period);
                }
                other => {
                    let wake = other.map_or(seconds, |index| self.tasks[index].next.min(seconds));
                    std::thread::sleep(Duration::from_secs_f64((wake - now).max(0.0)));
                }
            }
        }

        self.counts.cycles = self.cycles() - cycles;

        Ok(())
    }
}
