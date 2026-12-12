//! The table fills its viewport, so moving a divider trades space between
//! visible neighbours. Preserve each responsive layout during a window resize.
use crate::{App, Hit, Layout};
use stilra_app::{
    Size,
    ui::{Rect, widgets::ColumnLayout},
    wl::monotonic_ns,
};

type Widths = [i32; 8];
const MINIMUM: Widths = [112, 68, 100, 64, 86, 88, 0, 100];

#[derive(Default)]
pub(crate) struct Columns {
    saved: [Option<Widths>; 3],
    drag: Option<(i32, Widths)>,
    click: Option<(usize, u64)>,
}

impl Layout {
    fn profile(&self) -> usize {
        match self.bounds.width {
            ..690 => 0,
            690..800 => 1,
            _ => 2,
        }
    }

    fn widths(&self) -> Widths {
        self.columns.map(|area| area.width)
    }

    // Every divider precedes the label and values of the column on its right.
    pub fn dividers(&self) -> [Option<i32>; 8] {
        let pad = if self.bounds.width >= 960 { 12 } else { 6 };
        std::array::from_fn(|i| {
            let column = self.columns[i];
            (i != 0 && !column.is_empty()).then_some(column.x - pad)
        })
    }

    // The aligned text edges are inside the sort buttons, not their bounds.
    pub fn headings(&self) -> [Rect; 8] {
        let dividers = self.dividers();
        let mut headings = self.columns;
        let mut right = self.header.right() - self.edge / 2;
        for (i, area) in headings.iter_mut().enumerate().rev() {
            if area.is_empty() {
                continue;
            }
            let left = dividers[i].unwrap_or(self.edge / 2);
            *area = Rect::from_edges(left, self.header.y, right, self.header.bottom());
            right = left;
        }
        headings
    }

    fn place_columns(&mut self, preferred: Widths) {
        let available = self.header.width - 2 * self.edge;
        let mut preferred = preferred;
        preferred[0] += (available - preferred.iter().sum::<i32>()).max(0);
        let minimum = std::array::from_fn(|i| MINIMUM[i].min(preferred[i]));
        self.columns = ColumnLayout::fit(available, 0, preferred, minimum)
            .fields(self.header.offset(self.edge, 0));
    }

    fn trade(&mut self, right: usize, mut widths: Widths, delta: i32) {
        let Some(left) = (0..right).rev().find(|&i| widths[i] > 0) else {
            return;
        };
        // Shrink the nearest neighbour first. A narrow PID column should
        // not block a wider Name while other columns still have room.
        let mut remaining = delta.saturating_abs();
        let receiver = if delta < 0 { right } else { left };
        let transfer = |donor: usize| {
            let shift = remaining.min((widths[donor] - MINIMUM[donor]).max(0));
            widths[donor] -= shift;
            widths[receiver] += shift;
            remaining -= shift;
        };
        if delta < 0 {
            (0..right).rev().for_each(transfer);
        } else {
            (right..MINIMUM.len()).for_each(transfer);
        }
        self.place_columns(widths);
    }
}

impl App {
    pub fn restore_columns(&mut self) {
        if let Some(widths) = self.columns.saved[self.layout.profile()] {
            self.layout.place_columns(widths);
        }
    }

    pub fn reset_columns(&mut self) {
        let bounds = self.layout.bounds;
        self.columns = Columns::default();
        self.layout.columns =
            Layout::new(Size::new(bounds.width as u32, bounds.height as u32)).columns;
        self.track_pointer();
    }

    pub fn size_column(&mut self, index: usize, delta: i32) {
        let widths = self.layout.widths();
        let next = (index + 1..widths.len()).find(|&i| widths[i] > 0);
        // The last header uses its leading divider.
        let (right, delta) = next.map_or((index, -delta), |i| (i, delta));
        self.layout.trade(right, widths, delta);
        self.columns.saved[self.layout.profile()] = Some(self.layout.widths());
        self.track_pointer();
    }

    pub fn begin_resize(&mut self, x: i32) {
        self.columns.drag = Some((x, self.layout.widths()));
    }

    pub fn cancel_press(&mut self) -> bool {
        let changed = self.pressed != Hit::None || self.columns.drag.is_some();
        if let Some((_, widths)) = self.columns.drag.take() {
            self.layout.place_columns(widths);
            self.columns.click = None;
            self.track_pointer();
        }
        self.pressed = Hit::None;
        changed
    }

    pub fn move_divider(&mut self, right: usize, x: i32, released: bool) {
        let Some((origin, widths)) = self.columns.drag else {
            return;
        };
        self.layout.trade(right, widths, x.saturating_sub(origin));
        if released {
            self.columns.drag = None;
            self.pressed = Hit::None;
            let now = monotonic_ns();
            let last = self.columns.click.take();
            if x != origin {
                self.columns.saved[self.layout.profile()] = Some(self.layout.widths());
            } else if last
                .is_some_and(|(i, at)| i == right && now.saturating_sub(at) <= 400_000_000)
            {
                self.reset_columns();
            } else {
                self.columns.click = Some((right, now));
            }
            self.track_pointer();
        } else {
            self.hover = Hit::Divider(right);
        }
    }
}
