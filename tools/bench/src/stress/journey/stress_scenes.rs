//! Owner-approved stress journeys: contention (CPU, file copy, memory pressure) and scale
//! (many windows, several outputs, HiDPI and fractional scale, HDR).
//! Each contention journey measures the same focus input idle and under load, so the report
//! shows wm latency and frame pacing side by side.

use super::load::{self, Host, Kind, Load};
use super::{Run, focus_taps};
use crate::common::Result;

/// Windows in the many-windows journey.
pub(super) const MANY_WINDOWS: usize = 60;
/// Seconds each load is held; the focus taps take about 1.2 s, so the load outlasts them.
const LOAD_SECONDS: u64 = 12;

impl Run<'_> {
    /// Baseline focus moves, then the same moves while `kind` loads the host.
    pub(super) fn contend(&mut self, kind: Kind) -> Result<()> {
        self.fillers(0, 4)?;
        self.focus("baseline")?;
        let dir = self.session.path.clone();
        let Some(bounds) = load::bounds(kind, Host::probe(&dir), LOAD_SECONDS) else {
            println!("contend {kind:?}: skipped, the host has too little headroom for a safe load");
            return Ok(());
        };
        println!("contend {kind:?}: {bounds:?}");
        self.phase("loaded", |input, _, _| {
            let _load = Load::start(kind, bounds, &dir)?;
            // Let the load reach full pressure before the input is measured.
            std::thread::sleep(std::time::Duration::from_secs(2));
            focus_taps(input)
        })?;
        self.idle("recover", 2000)
    }

    /// Many mapped windows, with focus moves across all of them.
    pub(super) fn scale_windows(&mut self) -> Result<()> {
        self.fillers(0, MANY_WINDOWS)?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }

    /// Three headless outputs side by side; focus moves cross between them.
    pub(super) fn scale_outputs(&mut self) -> Result<()> {
        self.fillers(0, 6)?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }

    /// Fractional output scale (1.5) with a scale-2 client.
    pub(super) fn scale_hidpi(&mut self) -> Result<()> {
        let env = [
            ("WM_BENCH_SIZE", "3200x1800"),
            ("WM_BENCH_BUFFER_SCALE", "2"),
            ("WM_BENCH_CONTENT", "terminal"),
        ];
        self.client(&["surface", "still", "stress"], &env, "enter")?;
        self.fillers(0, 4)?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }

    /// An HDR dma-buf client among many ordinary windows.
    pub(super) fn scale_hdr(&mut self) -> Result<()> {
        self.fillers(0, 12)?;
        self.client(&["dmabuf", "hdr"], &[], "mapped")?;
        self.focus("focus")?;
        self.idle("hold", 3000)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ALL, Journey, load};
    use super::{LOAD_SECONDS, MANY_WINDOWS};

    #[test]
    fn stress_journeys_are_selectable_and_bounded() {
        for name in [
            "contend-cpu",
            "contend-io",
            "contend-mem",
            "scale-windows",
            "scale-outputs",
            "scale-hidpi",
            "scale-hdr",
        ] {
            assert!(Journey::parse(name).is_some(), "{name}");
            assert!(ALL.iter().any(|(_, n)| *n == name));
        }
        const { assert!(MANY_WINDOWS >= 50) };
        const { assert!(LOAD_SECONDS <= load::MAX_SECONDS) };
    }
}
