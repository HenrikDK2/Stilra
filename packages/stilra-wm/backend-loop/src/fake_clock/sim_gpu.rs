//! The simulated display's GPU: every full frame of `--kms-fake clock` completes the time a
//! seeded `GpuModel` gives after compose, and its flip lands on the next vblank after that.

use super::{Clock, Timer, Wake};
use std::io;
use wm_backend_kms::frame_trace;
use wm_kms_timing::gpu_model::{GpuModel, NAMES};

pub(super) struct Sim {
    model: GpuModel,
    /// The legacy `WM_TEST_GPU_LATENCY_MS` fixture: only a software renderer waits on it.
    software_only: bool,
    /// The full frame awaiting its simulated fence: render start, compose end, target vblank.
    frame: Option<[u64; 3]>,
    done: Option<(u64, [u64; 3])>,
}

impl Sim {
    /// `WM_TEST_SIM_GPU_MODEL` (`GpuModel` spec) seeded by `WM_TEST_SIM_GPU_SEED` (default 1),
    /// else `WM_TEST_GPU_LATENCY_MS` as a fixed time; a bad spec stops the session.
    pub(super) fn from_env(refresh_mhz: i32) -> Option<Self> {
        let period = 1_000_000_000_000 / u64::try_from(refresh_mhz.max(1)).unwrap_or(1);
        let (spec, software_only) = match stilra_sys::test_string!("WM_TEST_SIM_GPU_MODEL") {
            Some(spec) => (spec, false),
            None => {
                let millis = stilra_sys::test_string!("WM_TEST_GPU_LATENCY_MS")?
                    .parse::<u64>()
                    .ok()
                    .filter(|millis| *millis != 0)?;
                (format!("fixed:{millis}"), true)
            }
        };
        let seed = stilra_sys::test_string!("WM_TEST_SIM_GPU_SEED")
            .and_then(|seed| seed.parse().ok())
            .unwrap_or(1);
        let model = GpuModel::new(&spec, seed, period)
            .unwrap_or_else(|error| panic!("GPU model {spec:?}: {error}; expected {NAMES}"));

        Some(Self {
            model,
            software_only,
            frame: None,
            done: None,
        })
    }
}

impl Clock {
    /// A full frame started rendering at `start` and finished compose at `composed`.
    pub(super) fn sim_frame(&mut self, start: u64, composed: u64) {
        let target = self.timing.next_vblank(start);
        if let Some(sim) = &mut self.sim {
            sim.frame = Some([start, composed, target]);
        }
    }

    /// Replaces the frame's real fence at `real` with the model's; true when the flip now waits
    /// for the simulated fence (`Wake::TestGpu`).
    pub(super) fn sim_wait(
        &mut self,
        sequence: u64,
        timer: &Timer,
        real: u64,
        gpu: bool,
    ) -> io::Result<bool> {
        let Some(sim) = self.sim.as_mut().filter(|sim| gpu || sim.software_only) else {
            return Ok(false);
        };
        let Some(frame @ [start, composed, _]) = sim.frame.take() else {
            return Ok(false);
        };
        let work = real.saturating_sub(if real > composed { composed } else { start });
        let Some(gpu_ns) = sim.model.next(gpu.then_some(work)) else {
            return Ok(false);
        };
        let planned = composed + gpu_ns;

        if real > planned {
            // The host itself rendered slower than the model: the frame keeps its real time.
            stilra_trace::profile::instant!("sim-gpu-late", [sequence, planned, real, 0]);
        }

        let done = planned.max(real);
        sim.done = Some((done, frame));
        timer.set_at(done)?;
        self.wake = Some(Wake::TestGpu(sequence));
        Ok(true)
    }

    /// The simulated fence signalled; false when this frame had none.
    pub(super) fn sim_ready(&mut self, sequence: u64, timer: &Timer) -> io::Result<bool> {
        let Some((done, [start, _, target])) = self.sim.as_mut().and_then(|sim| sim.done.take())
        else {
            return Ok(false);
        };

        stilra_trace::profile::instant!("frame-fence-signalled", [sequence, done, 0, 0]);
        stilra_trace::profile::instant!("sim-gpu-frame", [sequence, start, done, target]);
        self.timing.gpu_done(done);
        frame_trace::atomic(sequence, false, || self.arm_flip(timer, true, done))?;
        Ok(true)
    }
}
