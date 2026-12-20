use super::{Brush, Button, Row};
use crate::{IconKind, Rect, interact::State, text::Style};

mod search;
pub use search::DropdownSearch;

/// A choice button and its anchored list. The caller supplies the value and focused item.
/// ```text
/// use stilra_ui::{Rect, widgets::Dropdown};
/// let menu = Dropdown::new(Rect::new(0, 0, 200, 36), 2);
/// assert_eq!(menu.options(0).count(), 2);
/// ```
#[derive(Clone, Copy)]
pub struct Dropdown {
    anchor: Rect,
    count: usize,
    pages: bool,
    menu_limit: Option<Rect>,
    open: Option<f32>,
    off: Option<f32>,
}

impl Dropdown {
    const PAGE: usize = 4;
    const MENU_ROW: i32 = 21;
    const MENU_PAD: i32 = 4;

    pub fn new(anchor: Rect, count: usize) -> Self {
        Self {
            anchor,
            count,
            pages: false,
            menu_limit: None,
            open: None,
            off: None,
        }
    }

    /// Eased selected (open) amount from [`Ease`](crate::interact::Ease): the trigger's
    /// selected fill fades in and out instead of snapping.
    pub fn selected_amount(mut self, amount: f32) -> Self {
        self.open = Some(amount.clamp(0.0, 1.0));
        self
    }

    /// Eased disabled amount: pointer tint and ink cross-fade; `state.disabled` is ignored.
    pub fn disabled_amount(mut self, amount: f32) -> Self {
        self.off = Some(amount.clamp(0.0, 1.0));
        self
    }

    /// Keep a scrolling menu between frames, with an optional search field.
    pub fn scrolling(search: bool) -> DropdownSearch {
        DropdownSearch::new(search)
    }

    fn below(anchor: Rect, gap: i32, height: i32) -> Rect {
        Rect::new(anchor.x, anchor.bottom() + gap, anchor.width, height)
    }

    /// Use a flat field and a single menu surface, placed above the field if needed.
    pub fn in_menu(mut self, limit: Rect) -> Self {
        self.menu_limit = Some(limit);
        self
    }

    /// Reserve previous/next buttons on long menus.
    pub fn paged(mut self) -> Self {
        self.pages = self.count > Self::PAGE;
        self
    }

    pub fn page(self, focused: usize, delta: i32) -> usize {
        let last = self.count.saturating_sub(1) / Self::PAGE;
        (focused / Self::PAGE)
            .saturating_add_signed(delta as isize)
            .min(last)
            * Self::PAGE
    }

    pub fn page_buttons(self, focused: usize) -> impl Iterator<Item = (i32, Rect)> {
        let menu = self.menu_area().filter(|_| self.pages);
        [-1, 1].into_iter().filter_map(move |delta| {
            let menu = menu?;
            let y = if delta < 0 {
                menu.y + Self::MENU_PAD
            } else {
                menu.bottom() - Self::MENU_PAD - Self::MENU_ROW
            };
            (self.page(focused, delta) != self.page(focused, 0)).then_some((
                delta,
                Rect::new(menu.x + 7, y, menu.width - 14, Self::MENU_ROW),
            ))
        })
    }

    pub fn menu_area(self) -> Option<Rect> {
        let limit = self.menu_limit?;
        let height = (self.count.min(Self::PAGE) as i32 + 2 * i32::from(self.pages))
            * Self::MENU_ROW
            + 2 * Self::MENU_PAD;
        let mut menu = Self::below(self.anchor, Self::MENU_PAD, height);
        let below = menu.y;
        let above = self.anchor.y - Self::MENU_PAD - height;

        menu.y = if below + height <= limit.bottom() {
            below
        } else if above >= limit.y {
            above
        } else {
            below.min(limit.bottom() - height).max(limit.y)
        };

        Some(menu)
    }

    pub fn options(self, focused: usize) -> impl Iterator<Item = (usize, Rect)> {
        let first = focused / Self::PAGE * Self::PAGE;
        let menu = self.menu_area();

        (first..self.count.min(first + Self::PAGE))
            .enumerate()
            .map(move |(slot, index)| {
                let area = if let Some(menu) = menu {
                    Rect::new(
                        menu.x + 7,
                        menu.y
                            + Self::MENU_PAD
                            + (slot as i32 + i32::from(self.pages)) * Self::MENU_ROW,
                        menu.width - 14,
                        Self::MENU_ROW,
                    )
                } else {
                    self.anchor
                        .offset(0, self.anchor.height * (slot as i32 + 1))
                };
                (index, area)
            })
    }

    pub fn paint(&self, brush: &mut Brush, label: &str, state: State) {
        self.paint_feedback(brush, label, state, None);
    }

    /// Draw the trigger with optional interpolated pointer feedback.
    pub fn paint_feedback(&self, brush: &mut Brush, label: &str, state: State, tint: Option<f32>) {
        let theme = brush.theme;
        let off = self.off.unwrap_or(if state.disabled { 1.0 } else { 0.0 });
        let open = self.open.unwrap_or(if state.selected { 1.0 } else { 0.0 });
        let ink = theme.text2.lerp(theme.text3, off);

        if self.menu_limit.is_some() {
            let pointer = tint.unwrap_or(if state.hover { 1.0 } else { 0.0 });

            brush.tint(self.anchor, 7, theme.hover, open.max(pointer * (1.0 - off)));

            if state.focus {
                brush.painter.focus_ring_gap(self.anchor, 7, 0, theme);
            }

            let arrow = self.anchor.place(14, 14, 1., 0.5).offset(-7, 0);
            let text = Rect::from_edges(
                self.anchor.x + 7,
                self.anchor.y,
                arrow.x - 7,
                self.anchor.bottom(),
            );
            let icon = if state.selected
                && self
                    .menu_area()
                    .is_some_and(|menu| menu.bottom() <= self.anchor.y)
            {
                IconKind::ChevronUp
            } else {
                IconKind::ChevronDown
            };
            brush.painter.glyph(1, icon, arrow, 14, ink);
            brush.label_right(label, Style::new(13, 400), text, ink);
            return;
        }

        let mut text = self.anchor.inset(8);

        if self.count > 1 {
            let button = Button::tile(self.anchor, theme.card).radius(8).focus_gap(0);
            let state = State {
                disabled: false,
                hover: state.hover && off < 1.0,
                ..state
            };

            tint.map_or(button, |tint| button.pointer_tint(tint * (1.0 - off)))
                .paint(brush, state);

            if self.open.is_some() {
                brush.tint(self.anchor, 8, theme.hover, open);
            }

            let arrow = Rect::new(
                self.anchor.right() - 28,
                self.anchor.y,
                20,
                self.anchor.height,
            );
            brush
                .painter
                .glyph(1, IconKind::ChevronDown, arrow, 13, ink);
            text.width = (text.width - 24).max(0);
        }

        brush.label_left(label, Style::new(14, 400), text, ink);
    }

    /// Draw dropdown items with interpolated pointer tints for enabled rows.
    pub fn paint_menu_feedback<'a>(
        &self,
        brush: &mut Brush,
        selected: usize,
        state: impl Fn(usize) -> State,
        label: impl Fn(usize) -> &'a str,
        feedback: impl Fn(usize) -> Option<f32>,
    ) {
        let Some(menu) = self.menu_area() else {
            return;
        };

        let theme = brush.theme;
        let mut fill = theme.popover.lerp(theme.text1, 0.055);
        fill.alpha = 255;
        brush.painter.fill(menu, 9, fill);

        for (delta, area) in self.page_buttons(selected) {
            let icon = if delta < 0 {
                IconKind::ChevronUp
            } else {
                IconKind::ChevronDown
            };
            brush
                .painter
                .glyph(1, icon, area.place(14, 14, 0.5, 0.5), 14, theme.text2);
        }

        for (index, area) in self.options(selected) {
            let state = state(index);
            let active = index == selected;

            if active {
                brush.painter.fill(area, 6, theme.soft);
            }

            if !state.disabled {
                if let Some(amount) = feedback(index) {
                    brush.tint(area, 6, theme.hover, amount);
                } else if state.hover {
                    brush.painter.hover(area, 6, theme);
                }
            }

            if state.focus {
                brush.painter.focus_ring_gap(area, 6, 0, theme);
            }

            brush.label_left(
                label(index),
                Style::new(13, 400),
                area.offset(7, 0),
                theme.text1,
            );

            if active {
                let check = area.place(14, 14, 1., 0.5).offset(-7, 0);
                brush
                    .painter
                    .glyph(2, IconKind::Check, check, 14, theme.accent_text);
            }
        }
    }

    pub fn paint_options<'a>(
        &self,
        brush: &mut Brush,
        focused: usize,
        label: impl Fn(usize) -> &'a str,
    ) {
        for (index, area) in self.options(focused) {
            brush.painter.fill(area, 8, brush.theme.card);
            Row::new(area, label(index))
                .style(Style::new(15, 550))
                .paint(
                    brush,
                    State {
                        focus: focused == index,
                        ..State::default()
                    },
                );
        }
    }
}

#[test]
fn paging_reaches_the_last_filter_without_covering_options() {
    let dropdown = Dropdown::new(Rect::new(20, 400, 150, 30), 65)
        .in_menu(Rect::new(0, 0, 500, 500))
        .paged();
    let mut focus = 0;
    for i in 0..=16 {
        let options: Vec<_> = dropdown.options(focus).collect();
        assert_eq!(options[0].0, i * 4);
        for (_, area) in dropdown.page_buttons(focus) {
            assert!(options.iter().all(|(_, row)| !area.intersects(*row)));
        }
        focus = dropdown.page(focus, 1);
    }
    assert_eq!(focus, 64);
    assert_eq!(dropdown.page(focus, -1), 60);
    assert_eq!(dropdown.page(0, -1), 0);
}
