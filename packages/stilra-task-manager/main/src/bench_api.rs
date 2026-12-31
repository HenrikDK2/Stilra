//! Entry points for `hot_paths` microbenchmarks and `CountingAlloc` tests.
use crate::{
    App, DEFAULT_SIZE, Hit, Key, Process, Scope, Snapshot,
    metrics::{Detail, DetailPoint, Point, process, system},
    paint,
    performance::{Metric, series::Dashboard},
};
use std::{sync::Arc, time::Duration};
use stilra_ui::{Rect, Scale, Shapes, Text, Theme, Widgets, widgets::SparklineTrend};

pub fn parse_stat(text: &str) -> Option<(Key, u64, u32)> {
    process::parse_stat_bench(text)
}

pub fn parse_status(text: &str) -> Option<(u32, u64)> {
    process::owner_and_memory(text)
}

pub fn parse_io(text: &str) -> Option<u64> {
    process::io_bytes(text)
}

pub type MeminfoReading = (Option<(u64, u64)>, Option<(u64, u64)>, Option<u64>);

pub fn parse_meminfo(text: &str) -> MeminfoReading {
    let mem = system::parse_memory(text);
    (mem.ram, mem.swap, mem.cached)
}

pub fn parse_cpus(bytes: &[u8]) -> Option<(u64, usize)> {
    let cpus = system::parse_cpus(bytes)?;
    Some((cpus.aggregate?.total, cpus.core_count()))
}

pub struct CpusBench {
    cpus: system::Cpus,
}

impl Default for CpusBench {
    fn default() -> Self {
        Self::new()
    }
}

impl CpusBench {
    pub fn new() -> Self {
        Self {
            cpus: system::Cpus::default(),
        }
    }

    pub fn parse(&mut self, bytes: &[u8]) -> Option<(u64, usize)> {
        system::parse_cpus_into(bytes, &mut self.cpus)?;
        Some((self.cpus.aggregate?.total, self.cpus.core_count()))
    }
}

pub struct DashboardBench {
    history: Vec<Arc<DetailPoint>>,
}

impl DashboardBench {
    pub fn new(samples: usize, cores: usize) -> Self {
        let mut history = Vec::with_capacity(samples);
        for i in 0..samples {
            let frac = (i as f64 / samples.max(1) as f64) * 100.0;
            history.push(Arc::new(DetailPoint {
                at: Duration::from_secs(i as u64 * 2),
                summary: Point {
                    cpu: Some(15.0 + (frac % 60.0)),
                    memory_used: Some(6_000_000_000 + (i as u64 * 16_000_000)),
                    memory_total: Some(16_000_000_000),
                    disk: Some(4_500_000.0 + (i as f64 * 50_000.0)),
                    network: Some(1_200_000.0 + (i as f64 * 10_000.0)),
                },
                cpu_user: Some(10.0 + (frac % 40.0)),
                cpu_system: Some(5.0 + (frac % 15.0)),
                cpu_iowait: Some(1.2),
                cpu_steal: Some(0.1),
                load_1: Some(1.45),
                load_5: Some(1.20),
                load_15: Some(0.95),
                context_switches: Some(42_000.0),
                interrupts: Some(18_500.0),
                memory_cached: Some(2_400_000_000),
                memory_pressure: Some(0.5),
                cores: (0..cores as u32)
                    .map(|c| (c, Some(((i + c as usize * 7) % 100) as f64)))
                    .collect(),
                swap_used: Some(512_000_000),
                swap_total: Some(4_000_000_000),
                disk_read: Some(3_000_000.0),
                disk_write: Some(1_500_000.0),
                network_receive: Some(900_000.0),
                network_send: Some(300_000.0),
                ..Default::default()
            }));
        }
        Self { history }
    }

    pub fn project_cpu(&self) -> usize {
        let dashboard = Dashboard::new(Metric::Cpu, None, &self.history);
        dashboard.main.samples.len() + dashboard.extra.len()
    }
}

pub struct SparklineBench {
    trend: SparklineTrend,
    samples: Vec<(Duration, Option<f64>)>,
    tick: u64,
}

impl SparklineBench {
    pub fn new(count: usize) -> Self {
        let samples = (0..count)
            .map(|i| {
                (
                    Duration::from_secs(i as u64 * 2),
                    Some(((i * 13) % 100) as f64 / 100.0),
                )
            })
            .collect();
        let mut bench = Self {
            trend: SparklineTrend::default(),
            samples,
            tick: 0,
        };
        bench.step();
        bench
    }

    pub fn step(&mut self) -> bool {
        self.tick = (self.tick + 1) % 60;
        let sample = self.tick as f64 / 60.0;
        self.trend
            .update(self.samples.iter().copied(), Duration::from_secs(4), sample);
        self.trend.moving()
    }
}

pub struct PaintBench {
    app: App,
    text: Text,
    shapes: Shapes,
    theme: Theme,
    pixels: Vec<u32>,
    area: Rect,
}

impl PaintBench {
    pub fn new(font_path: &str, process_count: usize, history_len: usize) -> Self {
        let mut app = App::new(DEFAULT_SIZE);
        let dash = DashboardBench::new(history_len, 8);
        let history = dash.history;
        let current = history.last().cloned().unwrap_or_default();
        let points: Vec<Point> = history.iter().map(|d| d.summary).collect();
        let processes: Vec<Process> = (0..process_count as u32)
            .map(|i| Process {
                parent_pid: if i % 4 == 0 { 1 } else { 1000 + (i / 4) * 4 },
                key: Key {
                    pid: 1000 + i,
                    start_ticks: 500 + u64::from(i),
                },
                uid: 1000,
                kernel: false,
                name: format!("worker-proc-{i:03}"),
                identity: None,
                packaged_component: false,
                leader_state: 'S',
                status: "Running",
                nice: 0,
                threads: 4 + (i % 12),
                cpu: Some(((i * 17) % 100) as f64 / 4.0),
                memory: 16_000_000 + u64::from(i) * 4_000_000,
                disk: Some(f64::from(i % 10) * 128_000.0),
                network: None,
                scope: if i % 3 == 0 {
                    Scope::Application
                } else {
                    Scope::Background
                },
            })
            .collect();
        app.filter = 0;
        app.received(Snapshot {
            current: current.summary,
            history: points,
            detail: Detail { current, history },
            processes,
            icons: Arc::default(),
            uptime_secs: Some(7200),
        });
        let area = app.layout.bounds;
        let pixels = vec![0u32; (area.width * area.height) as usize];
        Self {
            app,
            text: Text::new(font_path, font_path),
            shapes: Shapes::default(),
            theme: Theme::default(),
            pixels,
            area,
        }
    }

    pub fn set_performance_tab(&mut self, active: bool) {
        self.app.switch(if active {
            Hit::Performance
        } else {
            Hit::Processes
        });
    }

    pub fn paint_frame(&mut self) -> u32 {
        let mut widgets = Widgets::new(&mut self.text, &self.theme, &mut self.shapes);
        let _ = paint::frame(
            &mut widgets,
            &mut self.pixels,
            self.area,
            Scale::ONE,
            &mut self.app,
        );
        self.pixels[self.pixels.len() / 2]
    }
}
