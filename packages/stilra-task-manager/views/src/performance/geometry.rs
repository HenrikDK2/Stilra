use super::{Metric, Performance};
use crate::{Hit, Layout, metrics::Detail};
use stilra_ui::Rect;
pub struct Charts {
    pub processes: Rect,
    pub resources: [Rect; 5],
    pub heading: Rect,
    pub subtitle: Rect,
    pub ranges: [Rect; 3],
    pub viewport: Rect,
    pub hero_title: Rect,
    pub hero: Rect,
    pub facts: [Rect; 4],
    pub sections: Sections,
    pub max_scroll: i32,
    pub multiple_gpus: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Sections {
    items: [Section; 4],
    len: usize,
}

impl Sections {
    #[inline]
    fn push(&mut self, section: Section) {
        if self.len < self.items.len() {
            self.items[self.len] = section;
            self.len += 1;
        }
    }
}

impl std::ops::Deref for Sections {
    type Target = [Section];

    #[inline]
    fn deref(&self) -> &[Section] {
        &self.items[..self.len]
    }
}

impl std::ops::DerefMut for Sections {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Section] {
        &mut self.items[..self.len]
    }
}

#[derive(Clone, Copy, Default)]
pub struct Section {
    pub area: Rect,
    pub title: &'static str,
    pub first: usize,
    pub count: usize,
    pub columns: usize,
    pub height: i32,
    pub timeline: bool,
    pub axis_width: i32,
}

impl Section {
    /// Hold a heading below the pinned controls while its own header band
    /// still has space. The first graph row always keeps its scroll position.
    pub fn heading(&self, viewport: Rect) -> Rect {
        Rect::new(
            self.area.x,
            (self.area.y + 28).max(viewport.y + 8),
            self.area.width,
            24,
        )
    }

    fn grid(&self) -> (i32, i32, i32) {
        let gap = if self.area.width > 700 { 32 } else { 20 };
        (
            self.area.y + if self.first == 0 { 76 } else { 82 },
            self.area.width - self.axis_width + gap,
            gap,
        )
    }
    fn locate(&self, x: i32, y: i32) -> Option<(usize, Rect)> {
        let (top, width, _) = self.grid();
        if width <= 0 || x < self.area.x || y < top || y >= self.area.bottom() {
            return None;
        }
        // Invert the rounded-down column edges, then reject gutters and labels.
        let col = ((i64::from(x - self.area.x) + 1) * self.columns as i64 - 1) / i64::from(width);
        let i = ((y - top) / self.height) as usize * self.columns + col as usize;
        if col as usize >= self.columns || i >= self.count {
            return None;
        }
        let plot = Charts::plot(self.cell(i));
        plot.contains(x, y).then_some((i, plot))
    }

    pub fn cell(&self, index: usize) -> Rect {
        let col = (index % self.columns) as i32;
        let row = (index / self.columns) as i32;
        let (top, width, gap) = self.grid();
        let edge = |i| self.area.x + i * width / self.columns as i32;
        let top = top + row * self.height;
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
        let resources = layout.cards;
        let processes = layout.processes;
        let left = layout.edge;
        let right = layout.bounds.right() - layout.edge;
        let span = right - left;
        let y = processes.y - 6;
        let heading = Rect::from_edges(processes.right() + 24, y, right, y + 44);
        let ranges = std::array::from_fn(|i| {
            Rect::new(heading.right() - 192 + i as i32 * 64, y + 6, 64, 32)
        });
        let compact = span < 920;
        let start = match view.metric {
            Metric::Memory | Metric::Network => 120,
            _ => 68,
        };
        let subtitle = if compact {
            Rect::new(left, heading.bottom(), span, 28)
        } else {
            Rect::from_edges(heading.x + start, y, ranges[0].x - 8, heading.bottom())
        };
        let viewport = Rect::from_edges(
            left,
            subtitle.bottom() + if compact { 4 } else { 10 },
            right,
            layout.footer.y,
        );
        // Keep both axes and the complete first plot visible even at minimum height.
        let short = viewport.height < 288;
        let y = viewport.y - view.offset;
        let hero_title = Rect::new(
            left,
            y + if short { 0 } else { 8 },
            span,
            if short { 32 } else { 40 },
        );
        let gap = if short { 44 } else { 76 };
        let main_height = (viewport.height * 2 / 5)
            .clamp(168, 380)
            .min(viewport.height - gap - 40);
        let hero = Rect::new(left, y + gap, span - 72, main_height);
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
        let mut sections = sections(view, detail, body);
        if let Some(last) = sections.last_mut()
            && last.timeline
        {
            // At End reclaim the inter-section gap, then fit complete
            // timeline rows including their captions on short windows.
            let columns = last.columns.max(1);
            let rows = (last.count.div_ceil(columns) as i32).max(1);
            let visible = (viewport.height / 160).clamp(1, rows);
            let height = last.height.min((viewport.height - 12).max(0) / visible);
            last.area.height -= 16 + rows * (last.height - height);
            last.height = height;
        }
        let bottom = sections.last().map_or(body.y, |s| s.area.bottom());
        let max_scroll = (bottom + view.offset - viewport.bottom()).max(0);
        let multiple_gpus = view.metric == Metric::Gpu && detail.current.gpus.len() > 1;
        Self {
            processes,
            resources,
            heading,
            subtitle,
            ranges,
            viewport,
            hero_title,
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
            .chain([(Hit::Processes, self.processes)])
            .chain(self.multiple_gpus.then_some((Hit::NextGpu, self.subtitle)))
            .chain(
                self.ranges
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| (Hit::TimeRange(i), r)),
            )
    }

    pub fn locate(&self, x: i32, y: i32) -> Option<(usize, f64)> {
        if !self.viewport.contains(x, y) {
            return None;
        }
        let (index, plot) = if self.hero.contains(x, y) {
            (0, self.hero)
        } else {
            self.sections
                .iter()
                .find_map(|s| s.locate(x, y).map(|(i, r)| (1 + s.first + i, r)))?
        };
        let fraction = f64::from(x - plot.x) / f64::from((plot.width - 1).max(1));
        Some((index, fraction))
    }

    pub fn plot(cell: Rect) -> Rect {
        Rect::new(cell.x, cell.y + 40, cell.width, cell.height - 42)
    }
}

fn sections(view: &Performance, detail: &Detail, mut body: Rect) -> Sections {
    use Metric::*;
    let Some(data) = &view.dashboard else {
        return Sections::default();
    };

    let mut result = Sections::default();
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
            // Logical processors share one fixed percentage scale per row.
            axis_width: if view.metric == Cpu && !timeline {
                48
            } else {
                0
            },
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

#[test]
fn hit_testing_preserves_edges_and_gaps() {
    for width in [539, 921] {
        let section = Section {
            area: Rect::new(20, -180, width, 650),
            title: "",
            first: 3,
            count: 11,
            columns: 4,
            height: 180,
            timeline: true,
            axis_width: 48,
        };
        for x in 0..width + 30 {
            for y in (-150..500).step_by(17) {
                let expected =
                    (0..section.count).find(|i| Charts::plot(section.cell(*i)).contains(x, y));
                assert_eq!(section.locate(x, y).map(|(i, _)| i), expected);
            }
        }
    }
}
