use crate::{IconKind, Rect, text::Style};

use super::Brush;

/// A stack of collapsible sections whose rows are borrowed from the caller.
///
/// ```text
/// use stilra_ui::{Rect, widgets::SectionList};
/// let mut sections = SectionList::<1>::default();
/// sections.toggle(0, None);
/// let (_, rows) = sections.layout(
///     Rect::new(0, 0, 200, 200), 12, (0, "Places"), (64, ["Home", "Recent"].into_iter()),
///     |_| 32,
/// );
/// assert_eq!(rows.count(), 1);
/// ```
pub struct SectionList<const N: usize> {
    disclosure: [Disclosure; N],
}

#[derive(Clone, Copy, Default)]
struct Disclosure {
    closed: bool,
    amount: u8,
    from: u8,
    start: Option<u64>,
}

impl Disclosure {
    fn target(&self) -> u8 {
        if self.closed { 255 } else { 0 }
    }

    fn advance(&mut self, now: u64) -> bool {
        let Some(start) = self.start else {
            return false;
        };

        let duration = 100_000_000;
        let elapsed = now.saturating_sub(start).min(duration);
        let weighted =
            u64::from(self.from) * (duration - elapsed) + u64::from(self.target()) * elapsed;
        self.amount = (weighted / duration) as u8;

        if elapsed == duration {
            self.start = None;
        }

        true
    }
}

impl<const N: usize> Default for SectionList<N> {
    fn default() -> Self {
        Self {
            disclosure: [Disclosure::default(); N],
        }
    }
}

impl<const N: usize> SectionList<N> {
    pub const TOP_INSET: i32 = 12;

    pub fn toggle(&mut self, index: usize, now: Option<u64>) {
        let disclosure = &mut self.disclosure[index];

        if let Some(now) = now {
            disclosure.advance(now);
        }

        disclosure.closed = !disclosure.closed;
        disclosure.from = disclosure.amount;
        disclosure.start = now;

        if now.is_none() {
            disclosure.amount = disclosure.target();
        }
    }

    pub fn advance(&mut self, now: u64) -> bool {
        let mut changed = false;

        for reveal in &mut self.disclosure {
            changed |= reveal.advance(now);
        }

        changed
    }

    /// Return the next group's top and the rows with both paint and clip bounds.
    pub fn layout<T, R: Iterator<Item = T>, F: Fn(&T) -> i32>(
        &self,
        area: Rect,
        top: i32,
        (index, heading): (usize, T),
        (height, rows): (i32, R),
        row_height: F,
    ) -> (i32, impl Iterator<Item = (Rect, Rect, T)> + use<T, R, F, N>) {
        let heading_area = Rect::new(area.x + 12, top, area.width - 24, 24);
        let open = i32::from(255 - self.disclosure[index].amount);
        let bottom = heading_area.bottom() + height * open / 255;
        let clip = Rect::from_edges(area.x, top, area.right(), bottom.min(area.bottom()));
        let body = rows.scan(heading_area.bottom(), move |top, row| {
            if *top >= clip.bottom() {
                return None;
            }

            let bounds = Rect::new(heading_area.x, *top, heading_area.width, row_height(&row));
            *top = bounds.bottom();
            Some((bounds, bounds.intersection(clip), row))
        });
        let heading = std::iter::once((heading_area, heading_area.intersection(clip), heading));

        (
            bottom + 4,
            heading.chain(body).filter(|(_, clip, _)| !clip.is_empty()),
        )
    }

    pub fn paint_heading(
        &self,
        brush: &mut Brush,
        area: Rect,
        index: usize,
        label: &str,
        tint: f32,
    ) {
        Self::paint_highlight(brush, area, false, tint);

        let closed = self.disclosure[index].amount;

        for (slot, icon, alpha) in [
            (0, IconKind::ChevronRight, closed),
            (1, IconKind::ChevronDown, 255 - closed),
        ] {
            if alpha > 0 {
                let mut ink = brush.theme.text2;
                ink.alpha = (u16::from(ink.alpha) * u16::from(alpha) / 255) as u8;
                brush
                    .painter
                    .glyph(slot, icon, Self::icon_area(area), 14, ink);
            }
        }

        brush.label_left(
            label,
            Style::new(13, 400),
            Self::label_area(area),
            brush.theme.text2,
        );
    }

    /// Mark keyboard focus independently from the current location and trailing actions.
    pub fn paint_focus(&self, brush: &mut Brush, row: Rect) {
        let tick = Rect::new(row.x, row.y + 5, 2, (row.height - 10).max(0));
        brush.painter.fill(tick, 1, brush.theme.focus);
    }

    pub fn icon_area(area: Rect) -> Rect {
        Rect::new(area.x + 7, area.y, 18, area.height)
    }

    pub fn label_area(area: Rect) -> Rect {
        Rect::from_edges(area.x + 32, area.y, area.right() - 8, area.bottom())
    }

    pub fn paint_highlight(brush: &mut Brush, area: Rect, selected: bool, tint: f32) {
        Self::paint_highlight_eased(brush, area, if selected { 1.0 } else { 0.0 }, tint);
    }

    /// Like [`Self::paint_highlight`] with an eased selection amount, 0 (off) to 1 (selected).
    pub fn paint_highlight_eased(brush: &mut Brush, area: Rect, selection: f32, tint: f32) {
        brush.tint(area, 8, brush.theme.soft, selection);

        let mut hover = brush.theme.hover;
        hover.alpha = hover.alpha.min(36);
        brush.tint(area, 8, hover, tint);
    }

    /// Paint a link whose icon is available without a symbol font.
    pub fn paint_icon_link(
        brush: &mut Brush,
        area: Rect,
        icon: crate::IconKind,
        label: &str,
        state: crate::interact::State,
        extras: (i32, f32),
    ) {
        let selection = if state.selected { 1.0 } else { 0.0 };
        Self::paint_icon_link_eased(
            brush,
            area,
            icon,
            label,
            state,
            (selection, extras.0, extras.1),
        );
    }

    /// Like [`Self::paint_icon_link`] with an eased selection amount replacing
    /// `state.selected`; `extras` is (selection, trailing width, hover tint).
    pub fn paint_icon_link_eased(
        brush: &mut Brush,
        area: Rect,
        icon: crate::IconKind,
        label: &str,
        state: crate::interact::State,
        (selection, trailing, tint): (f32, i32, f32),
    ) {
        Self::paint_highlight_eased(brush, area, selection, tint);

        let ink = if state.disabled {
            brush.theme.text3
        } else {
            brush.theme.text1
        };

        let glyph = brush.theme.text2.lerp(brush.theme.accent_text, selection);
        brush
            .painter
            .file_symbol(icon, Self::icon_area(area), 18, glyph);
        let mut label_area = Self::label_area(area);
        label_area.width -= trailing;
        brush.label_left(label, Style::new(13, 400), label_area, ink);
    }
}
