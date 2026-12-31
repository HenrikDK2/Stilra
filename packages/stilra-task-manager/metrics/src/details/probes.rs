//! Optional topology and GPU reads can stall in the driver. Overlap the
//! initial probe with the first interval, then reuse the caches on our lane.
use super::{Hardware, hardware::Cache};
use crate::gpu::{GpuSample, GpuSampler};
use std::{
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

type Values = (Hardware, Vec<GpuSample>);

#[derive(Default)]
struct Devices {
    cpu: Cache,
    gpu: GpuSampler,
}

impl Devices {
    fn sample(&mut self) -> Values {
        let _stall = stilra_log::StallGuard::start("task-metrics", "probes", 250);
        (self.cpu.sample(), self.gpu.sample())
    }
}

#[derive(Default)]
pub(crate) struct Sampler {
    devices: Arc<Mutex<Devices>>,
    initial: Option<(Duration, JoinHandle<Values>)>,
    started: bool,
}

impl Sampler {
    pub fn shutdown_guard(&self) -> impl Drop + use<> {
        self.devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .gpu
            .shutdown_guard()
    }

    pub fn sample(&mut self, now: Duration) -> Values {
        if !self.started {
            self.started = true;
            let devices = self.devices.clone();
            self.initial = match thread::Builder::new()
                .name("task-probes".into())
                .spawn(move || devices.lock().unwrap_or_else(|e| e.into_inner()).sample())
            {
                Ok(job) => Some((now, job)),
                Err(error) => {
                    stilra_log::warn!("task-metrics", "failed to spawn probe thread: {error}");
                    None
                }
            };
            return Values::default();
        }
        if let Some((_, job)) = &self.initial
            && !job.is_finished()
        {
            return Values::default();
        }
        if let Some((start, job)) = self.initial.take() {
            let result = match job.join() {
                Ok(values) => values,
                Err(_) => {
                    stilra_log::warn!("task-metrics", "initial probe thread panicked");
                    Values::default()
                }
            };
            if now.saturating_sub(start) < Duration::from_secs(2) {
                return result;
            }
        }

        self.devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sample()
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn pending_probe_does_not_block_rates_or_invent_telemetry() {
    use std::sync::mpsc;
    let (release, wait) = mpsc::channel();
    let job = thread::spawn(move || {
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        (
            Hardware {
                logical: Some(12),
                ..Hardware::default()
            },
            vec![GpuSample::default()],
        )
    });
    let mut probes = Sampler {
        initial: Some((Duration::ZERO, job)),
        started: true,
        ..Sampler::default()
    };
    let (cpu, gpus) = probes.sample(Duration::from_millis(160));
    assert!(cpu.logical.is_none() && gpus.is_empty());
    release.send(()).unwrap();
    while !probes.initial.as_ref().unwrap().1.is_finished() {
        thread::yield_now();
    }
    let (cpu, gpus) = probes.sample(Duration::from_millis(200));
    assert_eq!(cpu.logical, Some(12));
    assert_eq!(gpus.len(), 1);
    assert!(probes.initial.is_none());
}
