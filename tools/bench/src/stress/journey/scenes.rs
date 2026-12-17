//! The scripted steps of each journey.

use super::{Journey, Run, load};
use crate::common::Result;
use crate::stress::Input;
use std::time::{Duration, Instant};

/// Millisecond roundtrip of a pointer move that changes position.
fn nudge(input: &mut Input) -> Result<f64> {
    let (x, y) = input.at;
    let to = if x + 40 < input.size.0 {
        x + 40
    } else {
        x - 40
    };
    let started = Instant::now();
    input.motion(to, y)?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

impl Run<'_> {
    pub(super) fn play(&mut self, journey: Journey) -> Result<()> {
        match journey {
            Journey::Smoke => self.smoke(),
            Journey::Hdr => self.dmabuf("hdr"),
            Journey::LateFence => self.dmabuf("late"),
            Journey::ShmRefused => self.shm_refused(),
            Journey::IdleWake => self.idle_wake(),
            Journey::Scale2 => self.scale2(),
            Journey::Churn => self.churn(),
            Journey::Ux => self.ux(),
            Journey::ContendCpu => self.contend(load::Kind::Cpu),
            Journey::ContendIo => self.contend(load::Kind::Io),
            Journey::ContendMem => self.contend(load::Kind::Mem),
            Journey::ScaleWindows => self.scale_windows(),
            Journey::ScaleOutputs => self.scale_outputs(),
            Journey::ScaleHidpi => self.scale_hidpi(),
            Journey::ScaleHdr => self.scale_hdr(),
        }
    }

    /// Workspace switches, then launcher requests with a client mapping after each. The wm
    /// records a `ux-request` per key; `profiler.json` turns them into spans. Greeter, login,
    /// portal and file-manager spans need their own sessions and are not driven here.
    fn ux(&mut self) -> Result<()> {
        self.fillers(0, 2)?;
        self.phase("workspace-switch", |input, _, _| {
            for _ in 0..4 {
                input.tap("Super+2", 250)?;
                input.tap("Super+1", 250)?;
            }
            Ok(())
        })?;
        self.phase("launcher-open", |input, session, launcher| {
            for index in 2..5 {
                input.tap("Super+Space", 100)?;
                launcher.launch(session, crate::stress_load::Kind::Filler(index))?;
                launcher.wait_for_fillers();
                std::thread::sleep(Duration::from_millis(300));
            }
            Ok(())
        })?;
        self.idle("settle", 1000)
    }

    /// Four fillers, focus moves and a short idle: about ten seconds in all.
    fn smoke(&mut self) -> Result<()> {
        self.fillers(0, 4)?;
        self.focus("focus")?;
        self.idle("idle", 2000)
    }

    /// An HDR (XR30, PQ) or late-fence dma-buf client beside a filler.
    fn dmabuf(&mut self, kind: &str) -> Result<()> {
        self.fillers(0, 1)?;
        self.client(&["dmabuf", kind], &[], "mapped")?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }

    /// A shm client whose pool is never populated, so the GPU import is refused.
    fn shm_refused(&mut self) -> Result<()> {
        self.fillers(0, 1)?;
        let env = [("WM_BENCH_SIZE", "1600x1000"), ("WM_BENCH_SHM_SPARSE", "1")];
        self.client(&["surface", "still", "stress"], &env, "enter")?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }

    /// Dim after three idle seconds, wake with the pointer, and compare the first
    /// roundtrip after the wake with the awake baseline.
    fn idle_wake(&mut self) -> Result<()> {
        self.fillers(0, 2)?;
        let mut baseline = f64::MAX;
        self.phase("awake", |input, _, _| {
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(300));
                baseline = baseline.min(nudge(input)?);
            }
            Ok(())
        })?;
        self.idle("dimmed", 6000)?;
        let mut wake = 0.0;
        self.phase("wake", |input, _, _| {
            wake = nudge(input)?;
            std::thread::sleep(Duration::from_millis(500));
            Ok(())
        })?;
        println!("idle-wake: first roundtrip after wake {wake:.1} ms, awake {baseline:.1} ms");
        if wake > baseline * 5.0 + 100.0 {
            return Err(format!(
                "first roundtrip after wake took {wake:.1} ms against {baseline:.1} ms awake"
            ));
        }
        Ok(())
    }

    /// A large scale-2 client that rarely commits: idle, then a burst, then idle again.
    fn scale2(&mut self) -> Result<()> {
        let env = [
            ("WM_BENCH_SIZE", "3200x1800"),
            ("WM_BENCH_BUFFER_SCALE", "2"),
            ("WM_BENCH_CONTENT", "terminal"),
        ];
        self.client(&["surface", "still", "stress"], &env, "enter")?;
        self.idle("quiet", 3000)?;
        self.fillers(0, 1)?;
        self.focus("burst")?;
        self.idle("quiet again", 2000)
    }

    /// An idle phase, then clients connecting and disconnecting.
    fn churn(&mut self) -> Result<()> {
        self.idle("quiet", 4000)?;
        self.phase("churn", |_, session, launcher| {
            for index in 0..6 {
                let pid = launcher.launch(session, crate::stress_load::Kind::Filler(index))?;
                launcher.wait_for_fillers();
                std::thread::sleep(Duration::from_millis(300));
                session.terminate_client(pid, Duration::from_secs(5))?;
            }
            Ok(())
        })?;
        self.idle("settle", 3000)
    }
}
