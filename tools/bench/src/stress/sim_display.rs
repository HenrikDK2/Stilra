//! `--display sim`: the WM runs its real repaint scheduling, deadline and commit logic on the
//! simulated display (`--kms-fake clock`, 120 Hz vblank grid) with a seeded GPU-time model, and
//! `stress.md` reports the frame pacing gauges as simulated.

use crate::common::json::Json;
use std::{fs, path::Path};

/// The WM arguments of the simulated display.
pub(super) const ARGS: [&str; 8] = [
    "--planes",
    "tiled",
    "--kms-fake",
    "clock",
    "--vrr",
    "off",
    "--refresh",
    "120",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Display {
    /// `WM_TEST_SIM_GPU_MODEL`: under, near, bursty, fixed:MS, counters[:SCALE] or a file.
    pub(super) model: String,
    pub(super) seed: u64,
}

/// `--display`, `--gpu-model` and `--gpu-seed` as given, in any order.
#[derive(Default)]
pub(super) struct Flags {
    sim: bool,
    model: Option<String>,
    seed: Option<u64>,
}

impl Flags {
    /// Records `flag` when it is one of these; false for any other flag.
    pub(super) fn take(&mut self, flag: &str, value: &str) -> Result<bool, String> {
        match flag {
            "--display" if value == "sim" => self.sim = true,
            "--display" => return Err("--display takes sim".into()),
            "--gpu-model" => self.model = Some(value.to_owned()),
            "--gpu-seed" => self.seed = Some(value.parse().map_err(|e| format!("{flag}: {e}"))?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The simulated display asked for: model `under` and seed 1 unless given.
    pub(super) fn display(self) -> Result<Option<Display>, String> {
        match self {
            Self {
                sim: true,
                model,
                seed,
            } => Ok(Some(Display {
                model: model.unwrap_or_else(|| "under".into()),
                seed: seed.unwrap_or(1),
            })),
            Self {
                model: None,
                seed: None,
                ..
            } => Ok(None),
            _ => Err("--gpu-model and --gpu-seed require --display sim".into()),
        }
    }
}

impl Display {
    pub(super) fn env(&self) -> [(&'static str, String); 2] {
        [
            ("WM_TEST_SIM_GPU_MODEL", self.model.clone()),
            ("WM_TEST_SIM_GPU_SEED", self.seed.to_string()),
        ]
    }
}

/// The `stress.md` rows of a simulated-display capture's `profiler.json`; none for a real one.
pub(super) fn summary(folder: &Path) -> Vec<String> {
    let text = fs::read_to_string(folder.join("profiler.json")).unwrap_or_default();
    let Ok(json) = Json::parse(&text) else {
        return Vec::new();
    };
    let gauges = json.get("gauges");
    let (pacing, sim) = (gauges.get("frame_pacing"), gauges.get("simulated_display"));
    let Some(frames) = sim.get("frames").as_f64().filter(|frames| *frames > 0.0) else {
        return Vec::new();
    };
    let count =
        |json: &Json, key: &str| json.get(key).as_f64().map_or("-".into(), |n| n.to_string());
    let ms = |json: &Json, key: &str| {
        json.get(key)
            .as_f64()
            .map_or("-".into(), |ns| format!("{:.2}", ns / 1e6))
    };
    let slack = sim.get("render_start_slack");

    vec![
        "\nSimulated display (5120x1440-class headless output, 120 Hz vblank clock, seeded GPU model). Simulated evidence: frame time is the present interval; slack is target vblank minus render start; host-late frames rendered slower than the model.\n".into(),
        "| GPU frames | missed vblanks | judder | frame p50 ms | p99 | p99.9 | slack p50 ms | slack p1 | host-late frames |".into(),
        "|---:|---:|---:|---:|---:|---:|---:|---:|---:|".into(),
        format!(
            "| {frames} | {} | {} | {} | {} | {} | {} | {} | {} |",
            count(pacing, "missed_vblanks"),
            count(pacing, "judder"),
            ms(pacing, "p50_ns"),
            ms(pacing, "p99_ns"),
            ms(pacing, "p999_ns"),
            ms(slack, "p50_ns"),
            ms(slack, "p01_ns"),
            count(sim, "host_late_frames"),
        ),
    ]
}
