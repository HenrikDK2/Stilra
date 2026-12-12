use super::{Metric, Performance};
use crate::{Hit, Layout, metrics::Detail};
use stilra_ui::Rect;
pub(crate) struct Charts {
    pub rail: Rect,
    pub resources: [Rect; 5],
    pub heading: Rect,
    pub subtitle: Rect,
    pub ranges: [Rect; 3],
    pub viewport: Rect,
    pub hero: Rect,
    pub facts: [Rect; 4],
    pub sections: Vec<Section>,
    pub max_scroll: i32,
    pub multiple_gpus: bool,
}

pub(crate) struct Section {
    pub area: Rect,
    pub title: &'static str,
    pub first: usize,
    pub count: usize,
    pub columns: usize,
    pub height: i32,
    pub timeline: bool,
}

impl Section {
    pub fn cell(&self, index: usize) -> Rect {
        let col = (index % self.columns) as i32;
        let row = (index / self.columns) as i32;
        let gap = if self.area.width > 700 { 32 } else { 20 };
        let edge = |i| self.area.x + i * (self.area.width + gap) / self.columns as i32;
        let top = self.area.y + if self.first == 0 { 76 } else { 82 } + row * self.height;
        Rect::from_edges(
            edge(col),
            top,
            edge(col + 1) - gap,
            top + self.height - if self.timeline { 64 } else { 24 },
        )
    }
}

impl Charts {
    pub fn new(layout: &Layout, view: &Performance, detail: &Detail) -> Self {
        let top = layout.search.center().1 * 2;
        let width = layout.bounds.width;
        let tall = layout.footer.y - top >= 516;
        let side = width >= 828 && tall;
        let edge = if width >= 1040 { 24 } else { 16 };
        let rail = if side {
            Rect::new(0, top, 248, layout.footer.y - top)
        } else {
            Rect::new(0, top, width, 48)
        };
        let resources = std::array::from_fn(|i| {
            if side {
                Rect::new(16, top + 16 + i as i32 * 98, 216, 92)
            } else {
                let step = (width - 16) / 5;
                Rect::new(8 + step * i as i32, top + 8, step, 32)
            }
        });
        let left = if side { rail.right() + edge } else { edge };
        let span = width - left - edge;
        let y = if side { top + 20 } else { rail.bottom() + 4 };
        let heading = Rect::new(left, y, span, 44);
        let ranges = std::array::from_fn(|i| {
            Rect::new(heading.right() - 192 + i as i32 * 64, y + 6, 64, 32)
        });
        let compact = span < 760;
        let start = match view.metric {
            Metric::Memory | Metric::Network => 120,
            _ => 68,
        };
        let subtitle = if compact {
            Rect::new(left, heading.bottom(), span, 28)
        } else {
            Rect::from_edges(left + start, y, ranges[0].x - 8, heading.bottom())
        };
        let viewport = Rect::from_edges(
            left,
            subtitle.bottom() + if compact { 4 } else { 16 },
            width - edge,
            layout.footer.y,
        );
        let main_height = (viewport.height * 2 / 5).clamp(168, 380);
        let hero = Rect::new(left, viewport.y - view.offset + 76, span - 72, main_height);
        let fact_cols = if span < 700 { 2 } else { 4 };
        let facts = std::array::from_fn(|i| {
            let x = i as i32 % fact_cols;
            Rect::new(
                left + x * (span + 32) / fact_cols,
                hero.bottom() + 70 + i as i32 / fact_cols * 68,
                (span + 32) / fact_cols - 32,
                56,
            )
        });
        let body = Rect::new(left, facts[3].bottom() + 22, span, 0);
        let sections = sections(view, detail, body);
        let bottom = sections.last().map_or(body.y, |s| s.area.bottom());
        let max_scroll = (bottom + view.offset - viewport.bottom()).max(0);
        let multiple_gpus = view.metric == Metric::Gpu && detail.current.gpus.len() > 1;
        Self {
            rail,
            resources,
            heading,
            subtitle,
            ranges,
            viewport,
            hero,
            facts,
            sections,
            max_scroll,
            multiple_gpus,
        }
    }

    pub fn controls(&self) -> impl Iterator<Item = (Hit, Rect)> {
        Metric::ALL
            .into_iter()
            .zip(self.resources)
            .map(|(metric, rect)| (Hit::Card(metric), rect))
            .chain(self.multiple_gpus.then_some((Hit::NextGpu, self.subtitle)))
            .chain(
                self.ranges
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| (Hit::TimeRange(i), r)),
            )
    }

    pub fn locate(&self, x: i32, y: i32) -> Option<f64> {
        if !self.viewport.contains(x, y) {
            return None;
        }
        let mut plots = std::iter::once(self.hero).chain(
            self.sections
                .iter()
                .flat_map(|s| (0..s.count).map(|i| Self::plot(s.cell(i)))),
        );
        let plot = plots.find(|r| r.contains(x, y))?;
        Some(f64::from(x - plot.x) / f64::from(plot.width))
    }

    pub fn plot(cell: Rect) -> Rect {
        Rect::new(cell.x, cell.y + 40, cell.width, cell.height - 42)
    }
}

fn sections(view: &Performance, detail: &Detail, mut body: Rect) -> Vec<Section> {
    use Metric::*;
    let Some(data) = &view.dashboard else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut first = 0;
    let mut add = |title, count: usize, max_cols: usize, height, timeline| {
        if count == 0 {
            return;
        }
        let min = if max_cols == 4 { 210 } else { 250 };
        let limit = (((body.width + 32) / min) as usize).max(1);
        let columns = max_cols.min(count).min(limit);
        let columns = if columns == 3 && count.is_multiple_of(4) {
            2
        } else {
            columns
        };
        body.height = if first == 0 { 76 } else { 96 } + count.div_ceil(columns) as i32 * height;
        result.push(Section {
            area: body,
            title,
            first,
            count,
            columns,
            height,
            timeline,
        });
        first += count;
        body.y = body.bottom();
    };
    let title = match view.metric {
        Cpu => "CPU breakdown",
        Memory => "Memory breakdown",
        Disk => "Disk breakdown",
        Network => "Network breakdown",
        Gpu => "GPU memory",
    };
    add(title, data.graphs.len(), 3, 240, true);
    let extra = data.extra.len();
    match view.metric {
        Cpu => {
            let cores = detail.current.cores.len().min(extra);
            add("Logical processors", cores, 4, 162, false);
            add("Load and scheduling", extra - cores, 4, 180, true);
        }
        Gpu => {
            add("GPU engines", extra, 3, 162, false);
            add("Thermals and cooling", data.sensors.len(), 3, 180, true);
        }
        Disk => add("Disks", extra, 4, 192, true),
        Network => add("Network interfaces", extra, 4, 192, true),
        Memory => {}
    }
    result
}
