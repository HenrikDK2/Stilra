use crate::{App, Hit};
use stilra_app::{Size, ui::Rect};

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub bounds: Rect,
    pub search: Rect,
    pub clear: Rect,
    pub pause: Rect,
    pub minimize: Rect,
    pub close: Rect,
    pub cards: [Rect; 5],
    pub filters: [Rect; 4],
    pub details: Rect,
    pub end: Rect,
    pub header: Rect,
    pub columns: [Rect; 8],
    pub list: Rect,
    pub footer: Rect,
    pub reset: Rect,
    pub edge: i32,
    pub row_h: i32,
    pub scroll_px: i32,
}

impl Layout {
    pub fn new(size: Size) -> Self {
        let (w, h) = (size.width as i32, size.height as i32);
        let edge = match w {
            ..690 => 12,
            690..=1000 => 16,
            _ => 24,
        };
        let narrow = w < 690;
        let short = h < 650;
        let title = if narrow { 48 } else { 56 };
        let [search, clear, pause, minimize, close] = titlebar(w, title, narrow);
        let (cards, tools_top) = metrics(w, h, edge, title);
        let tools_h = if short || narrow { 48 } else { 64 };
        let y = tools_top + (tools_h - 32) / 2;
        let widths = if w < 560 {
            [44, 98, 98, 66]
        } else if w <= 1000 {
            [100, 96, 98, 68]
        } else {
            [107, 100, 104, 72]
        };
        let mut x = edge - 8;
        let filters = widths.map(|width| {
            let button = Rect::new(x, y, width, 32);
            x += width + 4;
            button
        });
        let end_w = if narrow { 32 } else { 126 };
        let end = Rect::new(w - edge - end_w, y, end_w, 32);
        let details = Rect::new(
            end.x - if narrow { 40 } else { 100 },
            y,
            if narrow { 32 } else { 92 },
            32,
        );
        let header = Rect::new(0, tools_top + tools_h, w, 36);
        let widths = match w {
            ..690 => [43, 0, 20, 16, 21, 0, 0, 0],
            690..861 => [29, 11, 15, 14, 15, 16, 0, 0],
            _ => [28, 8, 13, 14, 12, 12, 0, 13],
        };
        let mut percent = 0;
        let at = |p: i32| edge + ((w - 2 * edge) * p + 50) / 100;
        let columns = widths.map(|width| {
            let left = at(percent);
            percent += width;
            Rect::from_edges(left, header.y, at(percent), header.bottom())
        });
        let footer_h = if h < 530 { 28 } else { 36 };
        let footer = Rect::new(0, h - footer_h, w, footer_h);
        let list = Rect::from_edges(0, header.bottom(), w, footer.y);
        let row_h = if short { 40 } else { 44 };
        let reset = list.place(136, 32, 0.5, 0.5).offset(0, 24);
        Self {
            bounds: Rect::new(0, 0, w, h),
            search,
            clear,
            pause,
            minimize,
            close,
            cards,
            filters,
            details,
            end,
            header,
            columns,
            list,
            footer,
            reset,
            edge,
            row_h,
            scroll_px: 0,
        }
    }

    pub fn row(&self, index: usize) -> Rect {
        Rect::new(
            0,
            self.list.y + index as i32 * self.row_h - self.scroll_px,
            self.bounds.width,
            self.row_h,
        )
    }

    pub fn capacity(&self) -> usize {
        (self.list.height / self.row_h).max(1) as usize
    }

    pub fn tabs(&self) -> Rect {
        let width = if self.bounds.width < 550 { 192 } else { 220 };
        let left = if self.bounds.width < 762 { 52 } else { 204 };
        Rect::new(left, self.search.y, width, self.search.height)
    }
    pub fn title_controls(&self) -> impl Iterator<Item = (Hit, Rect)> {
        let tabs = self.tabs().inset(2);
        let half = tabs.width / 2;
        [
            (Hit::Processes, tabs.place(half, tabs.height, 0., 0.)),
            (Hit::Performance, tabs.place(half, tabs.height, 1., 0.)),
            (Hit::Pause, self.pause),
            (Hit::Minimize, self.minimize),
            (Hit::Close, self.close),
        ]
        .into_iter()
        .filter(|(_, r)| !r.is_empty())
    }
    pub fn controls(&self) -> impl Iterator<Item = (Hit, Rect)> {
        self.title_controls()
            .chain([(Hit::Search, self.search), (Hit::Clear, self.clear)])
            .chain(
                crate::performance::Metric::ALL
                    .into_iter()
                    .zip(self.cards)
                    .map(|(metric, area)| (Hit::Card(metric), area)),
            )
            .chain(
                self.filters
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| (Hit::Filter(i), r)),
            )
            .chain([(Hit::Details, self.details), (Hit::End, self.end)])
            .chain(
                self.headings()
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| (Hit::Column(i), r)),
            )
            .filter(|(_, r)| !r.is_empty())
    }
}

impl App {
    pub(crate) fn hit(&self, x: i32, y: i32) -> Hit {
        let contains = |r: &Rect| r.contains(x, y);
        if let Some(dialog) = &self.dialog {
            return if contains(&dialog.cancel) {
                Hit::Cancel
            } else if contains(&dialog.confirm) {
                Hit::Confirm
            } else {
                Hit::None
            };
        }
        if let Some(menu) = &self.menu {
            if menu.levels.as_ref().is_some_and(contains) {
                return menu
                    .choices
                    .iter()
                    .position(contains)
                    .map_or(Hit::None, Hit::Level);
            }
            return menu
                .items
                .iter()
                .position(contains)
                .map_or(Hit::None, Hit::Item);
        }
        let l = &self.layout;
        if self.performance.active {
            return l
                .title_controls()
                .chain(self.charts().controls())
                .find(|(_, r)| contains(r))
                .map_or(Hit::None, |(hit, _)| hit);
        }
        if contains(&l.header)
            && let Some(i) = l
                .dividers()
                .into_iter()
                .position(|center| center.is_some_and(|cx| x.abs_diff(cx) <= 6))
        {
            return Hit::Divider(i);
        }
        if contains(&l.list) {
            if self.visible.is_empty() && contains(&l.reset) && self.enabled(Hit::Reset) {
                return Hit::Reset;
            }
            return self
                .scroll
                .visible()
                .find(|&index| contains(&l.row(index)))
                .map_or(Hit::None, Hit::Row);
        }
        if contains(&l.clear) && self.enabled(Hit::Clear) {
            return Hit::Clear;
        }
        l.controls()
            .find(|(_, r)| contains(r))
            .map_or(Hit::None, |(hit, _)| hit)
    }
}

fn titlebar(w: i32, title: i32, narrow: bool) -> [Rect; 5] {
    let close = Rect::new(w - 44, (title - 32) / 2, 32, 32);
    let minimize = if narrow {
        Rect::default()
    } else {
        close.offset(-36, 0)
    };
    let pause_w = if w < 960 { 32 } else { 88 };
    let pause = Rect::new(
        if narrow {
            close.x - 36
        } else {
            minimize.x - 24 - pause_w
        },
        close.y,
        pause_w,
        32,
    );
    let search_left = match w {
        ..550 => 252,
        550..762 => 284,
        _ => 440,
    };
    let search_w = (pause.x - 12 - search_left).clamp(0, 360);
    let search = Rect::new(
        ((w - search_w) / 2)
            .max(search_left)
            .min(pause.x - search_w - 12),
        (title - 34) / 2,
        search_w,
        34,
    );
    let clear = Rect::new(search.right() - 32, search.y + 5, 24, 24);

    [search, clear, pause, minimize, close]
}
fn metrics(w: i32, h: i32, edge: i32, title: i32) -> ([Rect; 5], i32) {
    let narrow = w < 690;
    let short = h < 650;
    let card_h = match (h, w) {
        (..530, _) => 0,
        (..650, _) => 72,
        (_, ..690) => 72,
        (_, ..861) => 108,
        _ => 124,
    };
    let gap = if narrow {
        8
    } else if w <= 1000 {
        12
    } else {
        16
    };
    let top = title
        + if card_h == 0 {
            0
        } else if short || narrow {
            8
        } else {
            20
        };
    let span = w - edge * 2 + gap;
    let count = if w >= 1032 { 5 } else { 4 };
    let cards = std::array::from_fn(|i| {
        if i >= count as usize {
            return Rect::default();
        }
        let i = i as i32;
        Rect::from_edges(
            edge + span * i / count,
            top,
            edge + span * (i + 1) / count - gap,
            top + card_h,
        )
    });
    (cards, top + card_h)
}
