//! Resource counters for measured compositor windows (port of bench_resources.py, bench_stats.py).

use crate::common::Result;
use crate::common::json::Json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

/// Integer `key: value [unit]` lines of a procfs file.
pub fn fields(path: &Path) -> Result<BTreeMap<String, i64>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;

    Ok(text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            let number = value.split_whitespace().next()?.parse().ok()?;

            Some((key.to_owned(), number))
        })
        .collect())
}

#[derive(Clone, Copy, Default)]
pub struct Counters {
    pub cpu_ns: i64,
    pub voluntary: i64,
    pub involuntary: i64,
}

/// Scheduler runtime and context switches of all threads of `pid`.
pub fn counters(pid: u32) -> Result<Counters> {
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())?;
    let mut total = Counters::default();

    for task in tasks.flatten() {
        let (Ok(status), Ok(sched)) = (
            fields(&task.path().join("status")),
            fs::read_to_string(task.path().join("schedstat")),
        ) else {
            // The thread exited between listing and reading.
            continue;
        };
        total.cpu_ns += sched
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        total.voluntary += status.get("voluntary_ctxt_switches").copied().unwrap_or(0);
        total.involuntary += status
            .get("nonvoluntary_ctxt_switches")
            .copied()
            .unwrap_or(0);
    }

    Ok(total)
}

/// Total scheduler runtime of the threads of `pid`, in nanoseconds.
pub fn cpu_time(pid: u32) -> Result<i64> {
    Ok(counters(pid)?.cpu_ns)
}

fn rapl_packages() -> BTreeMap<String, (i64, i64)> {
    let mut packages = BTreeMap::new();
    let Ok(zones) = fs::read_dir("/sys/devices/virtual/powercap") else {
        return packages;
    };

    for top in zones.flatten() {
        let Ok(inner) = fs::read_dir(top.path()) else {
            continue;
        };

        for zone in inner.flatten() {
            let path = zone.path();
            let is_rapl = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("intel-rapl:"));
            let read = |name: &str| fs::read_to_string(path.join(name)).ok();

            if !is_rapl || !read("name").is_some_and(|n| n.starts_with("package-")) {
                continue;
            }

            let number = |name: &str| read(name)?.trim().parse::<i64>().ok();

            if let (Some(energy), Some(range)) =
                (number("energy_uj"), number("max_energy_range_uj"))
            {
                packages.insert(path.display().to_string(), (energy, range));
            }
        }
    }

    packages
}

/// Total DRM engine ns, counting each client/engine pair once.
fn gpu_time(pid: u32) -> BTreeMap<String, i64> {
    let mut engines = BTreeMap::new();
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fdinfo")) else {
        return engines;
    };

    for entry in entries.flatten() {
        let Ok(text) = fs::read_to_string(entry.path()) else {
            continue;
        };

        let data: BTreeMap<&str, &str> = text
            .lines()
            .filter_map(|l| l.split_once(':').map(|(k, v)| (k, v.trim())))
            .collect();
        let Some(client) = data.get("drm-client-id") else {
            continue;
        };

        for (key, value) in &data {
            if key.starts_with("drm-engine-") && value.ends_with(" ns") {
                let identity = format!("{}/{client}/{key}", data.get("drm-pdev").unwrap_or(&""));

                if let Some(ns) = value.split_whitespace().next().and_then(|v| v.parse().ok()) {
                    engines.insert(identity, ns);
                }
            }
        }
    }

    engines
}

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Start,
    End,
}

/// Counters of one process over a workload, read outside the latency samples.
#[derive(Default)]
pub struct Window {
    rapl: bool,
    before: Counters,
    started: Option<Instant>,
    gpu_before: BTreeMap<String, i64>,
    package_before: BTreeMap<String, (i64, i64)>,
    pub metrics: Vec<(String, Json)>,
    pub companions: Vec<(String, Window)>,
}

fn num(value: i64) -> Json {
    Json::Num(value as f64)
}

impl Window {
    pub fn new(rapl: bool) -> Window {
        Window {
            rapl,
            ..Window::default()
        }
    }

    pub fn sample(&mut self, pid: u32, edge: Edge, companion: bool) -> Result<()> {
        let cpu = counters(pid)?;
        let now = Instant::now();

        let gpu = if companion {
            BTreeMap::new()
        } else {
            gpu_time(pid)
        };

        if edge == Edge::Start {
            self.before = cpu;
            self.started = Some(now);
            self.gpu_before = gpu;
            self.package_before = if self.rapl {
                rapl_packages()
            } else {
                BTreeMap::new()
            };

            return Ok(());
        }

        let packages = if self.package_before.is_empty() {
            BTreeMap::new()
        } else {
            rapl_packages()
        };
        let memory = fields(Path::new(&format!("/proc/{pid}/smaps_rollup")));

        let (rss, pss) = match memory {
            Ok(m) => (m.get("Rss").copied(), m.get("Pss").copied()),
            Err(_) if companion => {
                // Authentication agents disable process dumps, including smaps access.
                let status = fields(Path::new(&format!("/proc/{pid}/status")))?;
                (status.get("VmRSS").copied(), None)
            }
            Err(error) => return Err(error),
        };

        let gpu_ns = (!gpu.is_empty() && gpu.keys().eq(self.gpu_before.keys()))
            .then(|| {
                gpu.iter()
                    .map(|(k, v)| v - self.gpu_before[k])
                    .collect::<Vec<_>>()
            })
            .filter(|delta| delta.iter().all(|d| *d >= 0))
            .map(|delta| delta.iter().sum::<i64>());
        let cpu_ns = cpu.cpu_ns - self.before.cpu_ns;
        let wakeups = cpu.voluntary - self.before.voluntary;
        let duration_ns = self
            .started
            .map_or(0, |s| now.duration_since(s).as_nanos() as i64);
        let optional = |v: Option<i64>| v.map_or(Json::Null, num);
        self.metrics = vec![
            ("cpu_ns".into(), num(cpu_ns)),
            ("rss_kib".into(), optional(rss)),
            ("pss_kib".into(), optional(pss)),
            ("wakeups".into(), num(wakeups)),
            ("gpu_ns".into(), optional(gpu_ns)),
            ("duration_ns".into(), num(duration_ns)),
            (
                "cpu_ms_per_s".into(),
                Json::Num(cpu_ns as f64 * 1000.0 / duration_ns as f64),
            ),
            (
                "wakeups_per_s".into(),
                Json::Num(wakeups as f64 * 1e9 / duration_ns as f64),
            ),
        ];

        if self.rapl {
            let energy = (!packages.is_empty() && packages.keys().eq(self.package_before.keys()))
                .then(|| {
                    packages
                        .iter()
                        .map(|(zone, (value, period))| {
                            (value - self.package_before[zone].0).rem_euclid(*period)
                        })
                        .sum::<i64>()
                });
            self.metrics
                .push(("package_energy_uj".into(), optional(energy)));
        }

        Ok(())
    }
}
