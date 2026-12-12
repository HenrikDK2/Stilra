use crate::{Brush, IconKind, Rect, Rgba, interact::State, text::Style};

const TITLE: Style = Style::new(13, 600);
const DETAIL: Style = Style::new(11, 500);
const GLYPH: i32 = 18;

/// A dashboard setting with artwork, a title and a detail line.
///
/// ```ignore
/// SettingsTile::new(area, "Wi-Fi", "Connected", IconKind::Lock, 0)
///     .active(true).expander(false, true, 1).paint(brush, state);
/// ```
pub struct SettingsTile<'a> {
    area: Rect,
    title: &'a str,
    detail: &'a str,
    icon: IconKind,
    slot: usize,
    active: bool,
    wide: bool,
    flat: bool,
    trailing_width: i32,
    expander: Option<Expander>,
    transport: Option<TransportLayout>,
    tint: Option<[f32; 5]>,
}

struct Expander {
    open: bool,
    divider: bool,
    slot: usize,
}

impl<'a> SettingsTile<'a> {
    pub const CHEVRON_WIDTH: i32 = 36;

    pub fn new(area: Rect, title: &'a str, detail: &'a str, icon: IconKind, slot: usize) -> Self {
        Self {
            area,
            title,
            detail,
            icon,
            slot,
            active: false,
            wide: false,
            flat: false,
            trailing_width: 14,
            expander: None,
            transport: None,
            tint: None,
        }
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Use the wide tile layout, reserving room for trailing controls.
    pub fn wide(mut self, trailing_width: i32) -> Self {
        self.wide = true;
        self.trailing_width = trailing_width;

        self
    }

    pub fn expander(mut self, open: bool, divider: bool, slot: usize) -> Self {
        self.expander = Some(Expander {
            open,
            divider,
            slot,
        });
        self
    }

    /// Use the title space left by the available playback controls.
    pub fn transport(mut self, layout: TransportLayout) -> Self {
        self.transport = Some(layout);
        self.wide(0)
    }

    /// Lay the controls directly on the host surface.
    pub fn flat(mut self) -> Self {
        self.flat = true;

        self
    }

    /// Tint for the tile body, chevron and three transport buttons.
    pub fn pointer_tint(mut self, body: f32, chevron: f32, transport: [f32; 3]) -> Self {
        self.tint = Some([body, chevron, transport[0], transport[1], transport[2]]);
        self
    }

    pub fn paint(self, brush: &mut Brush, state: State) {
        let area = self.area;
        let theme = brush.theme;
        let radius = if self.wide { 18 } else { area.height / 2 };

        let (fill, mut ink, detail) = if self.active {
            (theme.accent, theme.ink, theme.ink)
        } else {
            (theme.card, theme.text1, theme.text2)
        };

        if self.flat {
            let tint = self
                .tint
                .map_or_else(|| if state.hover { 1. } else { 0. }, |tint| tint[0]);
            ink = ink.lerp(theme.accent_text, tint);
        } else {
            brush.painter.fill(area, radius, fill);

            if let Some(tint) = self.tint {
                brush.tint(area, radius, theme.hover, tint[0]);
            } else if state.hover {
                brush.painter.hover(area, radius, theme);
            }
        }

        if state.focus {
            brush.painter.focus_ring_gap(area, radius, 2, theme);
        }

        let (left, top, padding) = if let Some(layout) = self.transport {
            let name = layout.title;
            (name.x, name.y, area.right() - name.right())
        } else if self.wide {
            let art = Rect::new(area.x + 10, area.y + (area.height - 36) / 2, 36, 36);
            brush.painter.fill(art, 12, theme.soft);
            brush
                .painter
                .glyph(self.slot, self.icon, art, GLYPH, theme.accent_text);
            (art.right() + 12, area.center().1 - 18, 0)
        } else {
            let glyph = Rect::new(area.x + 12, area.y, 22, area.height);
            brush.painter.glyph(self.slot, self.icon, glyph, GLYPH, ink);
            (area.x + 42, area.y + 8, 2)
        };

        let trailing_width = if self.expander.is_some() {
            Self::CHEVRON_WIDTH + if self.wide { 4 } else { 0 }
        } else {
            self.trailing_width
        };
        let width = area.right() - trailing_width - left - padding;
        brush.label_left(self.title, TITLE, Rect::new(left, top, width, 19), ink);
        brush.label_left(
            self.detail,
            DETAIL,
            Rect::new(left, top + 19, width, 16),
            detail,
        );

        if let Some(expander) = &self.expander {
            self.paint_expander(brush, expander, if self.wide { detail } else { ink });
        }

        if let Some(layout) = self.transport {
            for (index, button) in layout.buttons(self.icon, self.slot) {
                let tint = self.tint.map_or(0., |tint| tint[2 + index]);
                let state = State {
                    focus: layout.focus == Some(index),
                    ..State::default()
                };

                if index == 1 {
                    let rect = button.bounds();
                    let primary = button.pointer_tint(tint).primary();
                    primary.backdrop(brush, state);
                    primary.hover(brush, state);
                    primary.focus(brush, state);
                    brush
                        .painter
                        .glyph(self.slot + index, self.icon, rect, GLYPH, theme.ink);
                } else {
                    button
                        .fill(Rgba::default())
                        .pointer_tint(tint)
                        .paint(brush, state);
                }
            }
        }
    }

    fn paint_expander(&self, brush: &mut Brush, expander: &Expander, ink: Rgba) {
        let area = self.area;
        let left = area.right() - Self::CHEVRON_WIDTH;
        let width = Self::CHEVRON_WIDTH - if self.wide { 0 } else { 4 };
        let cell = Rect::new(left, area.y, width, area.height);

        if let Some(tint) = self.tint {
            brush.tint(cell.inset(3), 9, brush.theme.hover, tint[1]);
        }

        if expander.divider {
            let theme = brush.theme;

            let ink = if self.active {
                Rgba {
                    alpha: 60,
                    ..theme.ink
                }
            } else {
                theme.separator
            };
            brush
                .painter
                .line(Rect::new(left, area.y + 14, 1, area.height - 28), ink);
        }

        let icon = if expander.open {
            IconKind::ChevronUp
        } else {
            IconKind::ChevronDown
        };
        brush.painter.glyph(expander.slot, icon, cell, 14, ink);
    }
}

/// Shared playback geometry. Only enabled actions occupy a button or a hit target.
///
/// ```text
/// let media = TransportLayout::new(area, [false, true, false], false);
/// assert!(media.track.is_none());
/// ```
#[derive(Clone, Copy)]
pub struct TransportLayout {
    pub title: Rect,
    pub track: Option<Rect>,
    pub focus: Option<usize>,
    row: Rect,
    enabled: [bool; 3],
}

impl TransportLayout {
    pub fn new(area: Rect, enabled: [bool; 3], timeline: bool) -> Self {
        let track = (timeline && area.height >= 64)
            .then(|| Rect::new(area.x + 80, area.bottom() - 20, area.width - 160, 4));
        let center = area.center().1 - if track.is_some() { 14 } else { 0 };
        let row = Rect::new(area.x + 16, center - 16, area.width - 28, 32);
        let mut layout = Self {
            title: Rect::new(row.x, center - 18, row.width - 4, 19),
            track,
            focus: None,
            row,
            enabled,
        };
        let first = layout.buttons(IconKind::Play, 0).last();

        if let Some((_, button)) = first {
            layout.title.width = button.bounds().x - 8 - row.x;
        }

        layout
    }

    pub fn buttons(
        self,
        toggle: IconKind,
        slot: usize,
    ) -> impl Iterator<Item = (usize, super::Button<'static>)> {
        let actions = [IconKind::Previous, toggle, IconKind::Next]
            .into_iter()
            .enumerate()
            .map(move |(i, icon)| (i, self.enabled[i].then_some(icon)));
        super::Button::trailing(self.row, 4, slot, actions)
    }
}
