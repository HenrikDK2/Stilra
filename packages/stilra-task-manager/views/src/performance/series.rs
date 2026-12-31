//! Project the selected time window once, preserving gaps and hardware identity.
mod axis;
pub use axis::Axis;
mod devices;
mod format;
#[cfg(test)]
mod tests;

use super::Metric;
use crate::{format::percent, metrics::DetailPoint};
use format::{Unit, capacity, count, number, size};
use std::sync::Arc;

pub struct Dashboard {
    pub subtitle: String,
    pub main: Series,
    pub facts: [(&'static str, String); 4],
    pub graphs: Vec<Series>,
    pub extra: Vec<Series>,
    pub sensors: Vec<Series>,
}

// This key is local to one immutable series. The same strip can be reused
// after scrolling, but pixel rounding can change its dimensions on resize.
pub type StripSize = (i32, i32, i32, i32);

pub struct Series {
    pub strip: std::cell::OnceCell<(StripSize, stilra_ui::widgets::SparklineStrip)>,
    pub title: String,
    pub samples: Vec<Option<f64>>,
    pub max: f64,
    elapsed: f64,
    unit: Unit,
    total: Option<u64>,
}

impl Dashboard {
    pub fn new(metric: Metric, gpu_id: Option<&str>, history: &[Arc<DetailPoint>]) -> Self {
        let data = Window(history);
        let empty = DetailPoint::default();
        let latest = history.last().map(Arc::as_ref).unwrap_or(&empty);
        match metric {
            Metric::Cpu => data.cpu(latest),
            Metric::Memory => data.memory(latest),
            Metric::Disk => data.disk(latest),
            Metric::Network => data.network(latest),
            Metric::Gpu => data.gpu(latest, gpu_id),
        }
    }
}

struct Window<'a>(&'a [Arc<DetailPoint>]);

impl Window<'_> {
    fn trace(
        &self,
        title: impl Into<String>,
        unit: Unit,
        get: impl Fn(&DetailPoint) -> Option<f64>,
    ) -> Series {
        let samples: Vec<_> = self
            .0
            .iter()
            .map(|point| get(point).filter(|n| n.is_finite()))
            .collect();
        self.series(title, unit, samples)
    }
    fn series(&self, title: impl Into<String>, unit: Unit, samples: Vec<Option<f64>>) -> Series {
        let peak = samples.iter().copied().flatten().fold(0., f64::max);
        let first = samples.iter().position(Option::is_some).unwrap_or(0);
        let elapsed = self.0.last().map_or(0., |latest| {
            latest.at.saturating_sub(self.0[first].at).as_secs_f64()
        });
        Series {
            elapsed,
            strip: Default::default(),
            title: title.into(),
            samples,
            max: unit.scale(peak),
            unit,
            total: None,
        }
    }

    fn cpu(&self, point: &DetailPoint) -> Dashboard {
        let hardware = &point.devices.hardware;
        let mut description = Vec::new();
        if let Some(model) = &hardware.model {
            description.push(model.as_str().to_owned());
        }
        let mut topology = Vec::new();
        if let Some(count) = hardware.sockets.filter(|&n| n > 1) {
            topology.push(format!("{count} sockets"));
        }
        if let Some(count) = hardware.cores {
            topology.push(plural(count, "core"));
        }
        if let Some(count) = hardware
            .logical
            .or_else(|| (!point.cores.is_empty()).then_some(point.cores.len()))
        {
            topology.push(plural(count, "logical processor"));
        }
        if !topology.is_empty() {
            description.push(topology.join(", "));
        }
        let mut extra = Vec::with_capacity(point.cores.len() + 4);
        for (slot, &(id, _)) in point.cores.iter().enumerate() {
            extra.push(self.trace(format!("CPU {id}"), Unit::Percent, |sample| {
                if let Some(&(core, value)) = sample.cores.get(slot)
                    && core == id
                {
                    return value;
                }
                let index = sample
                    .cores
                    .binary_search_by_key(&id, |(core, _)| *core)
                    .ok()?;
                sample.cores[index].1
            }));
        }
        extra.extend([
            self.trace("Load · 1 min", Unit::Load, |p| p.load_1),
            self.trace("Load · 5 min", Unit::Load, |p| p.load_5),
            self.trace("Load · 15 min", Unit::Load, |p| p.load_15),
            self.trace("Steal time", Unit::Share, |p| p.cpu_steal),
        ]);
        Dashboard {
            subtitle: description.join("   ·   "),
            main: self.trace("CPU usage", Unit::Percent, |p| p.summary.cpu),
            facts: [
                (
                    "CPU 0 clock",
                    number(hardware.mhz, |mhz| format!("{:.2} GHz", mhz / 1000.)),
                ),
                ("Context switches/s", count(point.context_switches)),
                ("Interrupts/s", count(point.interrupts)),
                (
                    "Load average · 1 min",
                    number(point.load_1, |n| format!("{n:.2}")),
                ),
            ],
            graphs: vec![
                self.trace("User", Unit::Percent, |p| p.cpu_user),
                self.trace("System", Unit::Percent, |p| p.cpu_system),
                self.trace("I/O wait", Unit::Share, |p| p.cpu_iowait),
            ],
            extra,
            sensors: Vec::new(),
        }
    }

    fn memory(&self, point: &DetailPoint) -> Dashboard {
        let total = point.summary.memory_total;
        let available = total.and_then(|n| n.checked_sub(point.summary.memory_used?));
        let free = point
            .swap_total
            .and_then(|n| n.checked_sub(point.swap_used?));
        let mut description = Vec::new();
        if let Some(bytes) = total {
            description.push(format!("{} total", capacity(bytes)));
        }
        if let Some(bytes) = point.swap_total {
            description.push(if bytes == 0 {
                "No swap".into()
            } else {
                format!("{} swap", capacity(bytes))
            });
        }
        Dashboard {
            subtitle: description.join("   ·   "),
            main: self
                .trace("Memory usage", Unit::Bytes, |p| {
                    p.summary.memory_used.map(|n| n as f64)
                })
                .limit(total),
            facts: [
                ("Available", size(available)),
                ("Cached", size(point.memory_cached)),
                ("Swap free", size(free)),
                ("Memory pressure", percent(point.memory_pressure)),
            ],
            graphs: vec![
                self.trace("Memory pressure", Unit::Share, |p| p.memory_pressure),
                self.trace("Swap usage", Unit::Bytes, |p| p.swap_used.map(|n| n as f64))
                    .ratio(point.swap_total),
                self.trace("Cached", Unit::Bytes, |p| p.memory_cached.map(|n| n as f64)),
            ],
            extra: Vec::new(),
            sensors: Vec::new(),
        }
    }
}

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}
