//! Performance navigation and sample selection. History is collected by the
//! sampler on both pages. Only materialize plots for the visible resource.
mod geometry;
pub(crate) mod series;
use crate::{
    App, Hit,
    metrics::{Detail, DetailPoint, gpu::GpuSample},
};
pub(crate) use geometry::Charts;
use series::Dashboard;
use std::{sync::Arc, time::Duration};
use stilra_app::{
    ScrollDriver, keymap as key,
    wl::{PointerEvent, monotonic_ns},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Metric {
    #[default]
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

impl Metric {
    pub const ALL: [Self; 5] = [
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Gpu,
    ];
}

#[derive(Default)]
pub(crate) struct Performance {
    pub line: stilra_ui::widgets::Sparkline,
    pub trends: [stilra_ui::widgets::SparklineTrend; 5],
    pub plot_damage: stilra_ui::Rect,
    pub strip_pixels: std::cell::Cell<usize>,
    pub active: bool,
    pub metric: Metric,
    pub range: usize,
    pub offset: i32,
    pub dashboard: Option<Dashboard>,
    pub inspected: Option<Duration>,
    // A keyboard-selected sample stays fixed until the pointer moves.
    pub(crate) follow_pointer: bool,
    gpu_id: Option<String>,
    driver: ScrollDriver,
}

impl Performance {
    pub fn seconds(&self) -> u64 {
        [60, 300, 900][self.range]
    }

    pub fn history<'a>(&self, detail: &'a Detail) -> &'a [Arc<DetailPoint>] {
        let start = detail
            .current
            .at
            .saturating_sub(Duration::from_secs(self.seconds()));
        &detail.history[detail.history.partition_point(|p| p.at < start)..]
    }

    /// Keep a predecessor for clipping the line at the left edge while
    /// scrolling. Inspection and keyboard navigation stay in the selected range.
    pub fn plot_history<'a>(&self, detail: &'a Detail) -> &'a [Arc<DetailPoint>] {
        // The first frame still shows the previous time window. A sample
        // arriving just late can otherwise drop its leftmost segment.
        let end = match detail.history.as_slice() {
            [.., previous, last]
                if last.at.saturating_sub(previous.at) <= Duration::from_secs(4) =>
            {
                previous.at
            }
            _ => detail.current.at,
        };
        let start = end.saturating_sub(Duration::from_secs(self.seconds()));
        let index = detail.history.partition_point(|p| p.at <= start);
        &detail.history[index.saturating_sub(1)..]
    }

    pub fn gpu<'a>(&self, detail: &'a Detail) -> Option<&'a GpuSample> {
        let gpus = &detail.current.gpus;
        gpus.iter()
            .find(|g| Some(&g.id) == self.gpu_id.as_ref())
            .or_else(|| gpus.first())
    }

    pub fn refresh(&mut self, detail: &Detail) {
        self.strip_pixels.set(0);
        if !self.active {
            self.dashboard = None;
        } else {
            self.gpu_id = self.gpu(detail).map(|g| g.id.clone());
            let history = self.history(detail);
            if self
                .inspected
                .is_some_and(|at| !history.iter().any(|p| p.at == at))
            {
                self.inspected = None;
            }
            self.dashboard = Some(Dashboard::new(
                self.metric,
                self.gpu_id.as_deref(),
                self.plot_history(detail),
            ));
        }
    }

    fn step_sample(&mut self, detail: &Detail, previous: bool) {
        let history = self.history(detail);
        let Some(last) = history.len().checked_sub(1) else {
            return;
        };
        let index = history
            .iter()
            .position(|p| Some(p.at) == self.inspected)
            .unwrap_or(last);
        let target = if previous {
            index.saturating_sub(1)
        } else {
            (index + 1).min(last)
        };
        self.inspected = Some(history[target].at);
    }
}

impl App {
    pub fn charts(&self) -> Charts {
        Charts::new(&self.layout, &self.performance, &self.snapshot.detail)
    }
    pub fn switch(&mut self, hit: Hit) {
        let detail = &self.snapshot.detail;
        let view = &mut self.performance;
        match hit {
            Hit::Processes => view.active = false,
            Hit::Performance => view.active = true,
            Hit::Card(metric) => {
                view.active = true;
                view.metric = metric;
            }
            Hit::TimeRange(i) => view.range = i,
            Hit::NextGpu => {
                let gpus = &detail.current.gpus;
                if let Some(i) = gpus
                    .iter()
                    .position(|gpu| Some(&gpu.id) == view.gpu_id.as_ref())
                {
                    view.gpu_id = Some(gpus[(i + 1) % gpus.len()].id.clone());
                    view.trends[Metric::Gpu as usize] = Default::default();
                }
            }
            _ => return,
        }
        if !matches!(hit, Hit::TimeRange(_)) {
            view.driver = ScrollDriver::default();
            view.offset = 0;
        }
        view.inspected = None;
        view.follow_pointer = false;
        view.refresh(detail);
        // Both directions return focus to a visible, stable resource button.
        self.focus = match hit {
            Hit::Performance | Hit::Processes => Hit::Card(view.metric),
            _ => hit,
        };
        self.click = None;
        self.track_pointer();
    }

    pub fn graph_key(&mut self, sym: u32) {
        let charts = self.charts();
        let max = charts.max_scroll;
        let view = &mut self.performance;
        let delta = match sym {
            key::UP => -96,
            key::DOWN => 96,
            key::HOME => -max,
            key::END => max,
            key::PAGE_UP => -charts.viewport.height,
            key::PAGE_DOWN => charts.viewport.height,
            key::LEFT | key::RIGHT => {
                view.follow_pointer = false;
                view.step_sample(&self.snapshot.detail, sym == key::LEFT);
                return;
            }
            key::ESC => {
                view.follow_pointer = false;
                if view.inspected.take().is_none() {
                    self.switch(Hit::Processes);
                }
                return;
            }
            _ => return,
        };
        let before = view.offset;
        view.driver.step(
            &mut view.offset,
            max,
            self.motion.enabled(),
            monotonic_ns(),
            f64::from(delta),
        );
        if before != view.offset && view.follow_pointer {
            self.inspect_graph();
        }
    }

    pub fn inspect_graph(&mut self) {
        if !self.performance.active {
            return;
        }
        let charts = self.charts();
        let detail = &self.snapshot.detail;
        let view = &mut self.performance;
        view.follow_pointer = self.pointer.is_some();
        self.performance.inspected = self.pointer.and_then(|(x, y)| {
            let (index, fraction) = charts.locate(x, y)?;
            let data = view.dashboard.as_ref()?;
            let series = std::iter::once(&data.main)
                .chain(&data.graphs)
                .chain(&data.extra)
                .chain(&data.sensors)
                .nth(index)?;
            let span = series.axis(view.seconds(), 0.).span;
            let target = Duration::from_secs_f64((1. - fraction) * span);
            nearest(view.history(detail), detail.current.at, target)
        });
    }

    pub fn graph_wheel(&mut self, event: PointerEvent) {
        let max = self.charts().max_scroll;
        let view = &mut self.performance;
        view.driver
            .input(&mut view.offset, max, self.motion.enabled(), event);
        if view.follow_pointer || view.inspected.is_none() {
            self.inspect_graph();
        }
    }

    pub fn tick_scroll(&mut self, now: u64) -> (bool, bool) {
        if let Some(list) = self.dialog.as_mut().and_then(|d| d.list.as_mut()) {
            return list.tick(now);
        }
        if !self.performance.active {
            return self.scroll.tick(now);
        }
        let max = self.charts().max_scroll;
        let view = &mut self.performance;
        let (moved, more) = view
            .driver
            .tick(&mut view.offset, max, self.motion.enabled(), now);
        if moved && view.follow_pointer {
            self.inspect_graph();
        }
        (moved, more)
    }
}

fn nearest(history: &[Arc<DetailPoint>], now: Duration, target: Duration) -> Option<Duration> {
    let split = history.partition_point(|p| now.saturating_sub(p.at) > target);
    let distance = |at| now.saturating_sub(at).abs_diff(target);
    history[split.saturating_sub(1)..(split + 1).min(history.len())]
        .iter()
        .map(|p| p.at)
        .min_by_key(|at| distance(*at))
        .filter(|at| distance(*at) <= Duration::from_secs(2))
}

#[test]
fn nearest_prefers_earlier_ties_and_rejects_gaps() {
    let history = [0, 2, 10].map(|t| {
        Arc::new(DetailPoint {
            at: Duration::from_secs(t),
            ..Default::default()
        })
    });
    let at = |age| nearest(&history, Duration::from_secs(10), Duration::from_secs(age));
    assert_eq!(at(9), Some(Duration::ZERO));
    assert_eq!(at(5), None);
    assert_eq!(at(0), Some(Duration::from_secs(10)));
}
