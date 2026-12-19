//! Shared context menu layout and painting.

use super::{Menu, ROW_HEIGHT};

#[cfg(feature = "icons")]
use crate::icon::Icons;
use crate::{IconKind, Rect, Scale, Text, text::Style, widgets::Brush};

const INSET: i32 = 8;
const SHADOW: i32 = 4;
const RADIUS: i32 = 12;
const SECTION: i32 = 8;
const ICON: i32 = 16;
const GAP: i32 = 24;
const LABEL: Style = Style::new(13, 400);
const SHORTCUT: Style = Style::new(11, 400);

mod interaction;
mod item;

use item::Kind;
pub use item::{PopupIcon, PopupItem};

impl Menu {
    /// Distance between the surface edge and its first menu row.
    pub const POPUP_ROW_INSET: i32 = INSET + SHADOW;

    /// Space outside the visible contour on each side.
    pub const POPUP_SHADOW: i32 = SHADOW;

    /// Full surface height for an embedded popup with a fixed width.
    pub fn popup_height(rows: &[PopupItem<'_>]) -> i32 {
        2 * Self::POPUP_ROW_INSET + super::scroll::content_height(rows.len(), &|i| rows[i])
    }

    /// Use the popover material on a separate surface with backdrop blur.
    /// Embedded menus remain opaque over their host's content.
    pub fn frosted(mut self) -> Self {
        self.frosted = true;
        self
    }

    /// Fade the popup surface when the host fades the foreground palette.
    pub fn popup_opacity(&mut self, amount: f32) {
        self.popup_opacity = Some(amount.clamp(0., 1.));
    }

    fn popup_surface(&self, brush: &mut Brush, area: Rect) {
        let body = area.inset(SHADOW);
        let opacity = self.popup_opacity.unwrap_or(1.);
        if opacity == 1. && self.frosted {
            brush.popover_shadow(body, RADIUS, SHADOW);
            brush.popover(body, RADIUS, true);
        } else if opacity == 1. {
            brush.shadowed_popover(body, RADIUS, SHADOW);
        } else {
            brush.popover_shadow(body, RADIUS, SHADOW);
            let mut fill = Brush::solid_window_color(brush.theme, false);
            fill.alpha = ((1. - (1. - opacity).powi(3)) * 255.).round() as u8;
            brush.frame(body, RADIUS, fill, Some(brush.theme.border));
        }
    }

    /// Paint a pointer-driven popup with a sampled row tint.
    /// ```
    /// use stilra_ui::widgets::Menu;
    /// let mut menu = Menu::default();
    /// menu.popup_tint(0, 0.65);
    /// ```
    pub fn popup_tint(&mut self, index: usize, amount: f32) {
        self.popup_tint = Some((index, amount.clamp(0.0, 1.0)));
    }

    /// Measure the widest row and the exact stack of rows and separators.
    pub fn popup_size<'a>(
        text: &mut Text,
        scale: Scale,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> (i32, i32) {
        let mut width = 0;
        let mut height = INSET * 2;
        let leading = (0..count).any(|index| items(index).icon.is_some());

        for index in 0..count {
            let item = items(index);
            height += height_of(item);

            let trailing = if !item.shortcut.is_empty() {
                GAP + label_width(text, item.shortcut, SHORTCUT, scale)
            } else if item.is_submenu() {
                INSET + ICON
            } else {
                0
            };
            width = width.max(label_width(text, item.label, LABEL, scale) + trailing);
        }

        let padded = width + INSET * 4 + if leading { ICON + INSET } else { 0 };
        (
            ((padded + 7) / 8 * 8).max(96) + 2 * SHADOW,
            height + 2 * SHADOW,
        )
    }

    /// Place a measured menu at a point inside a surface.
    pub fn place_popup(bounds: Rect, at: (i32, i32), size: (i32, i32)) -> Rect {
        let width = size.0.min(bounds.width);
        let height = size.1.min(bounds.height);

        Rect::new(
            at.0.clamp(bounds.x, bounds.right() - width),
            at.1.clamp(bounds.y, bounds.bottom() - height),
            width,
            height,
        )
    }

    /// Position of a menu item relative to the containing surface.
    pub fn popup_row<'a>(
        &self,
        area: Rect,
        index: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> Rect {
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let before: i32 = (0..index).map(|row| height_of(items(row))).sum();
        let item = items(index);
        let y = inner.y + before + i32::from(item.section) * SECTION - self.scroll;
        Rect::new(inner.x, y, inner.width, ROW_HEIGHT)
    }

    /// Paint one rounded glass surface and its visible content.
    /// Pass `None` to use glyphs for application icons, including in builds
    /// without icon theme support.
    pub fn paint_popup<'a>(
        &self,
        brush: &mut Brush,
        area: Rect,
        #[cfg(feature = "icons")] icons: Option<&mut Icons>,
        #[cfg(not(feature = "icons"))] _icons: Option<&mut ()>,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) {
        self.popup_surface(brush, area);
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(inner));
        let leading = (0..count).any(|index| items(index).icon.is_some());
        let focus = self.shown_focus(count, &items);
        let mut y = inner.y - self.scroll;
        #[cfg(feature = "icons")]
        let mut icons = icons;

        for index in 0..count {
            let item = items(index);

            if item.section || item.kind == Kind::Separator {
                separator(brush, inner, y + 3);
                y += SECTION;
            }

            if item.kind == Kind::Separator {
                continue;
            }

            let row = Rect::new(inner.x, y, inner.width, ROW_HEIGHT);
            y += ROW_HEIGHT;

            if row.intersects(inner) {
                let tint = if !item.enabled {
                    0.0
                } else if let Some(tint) = self.pointer_tint(index) {
                    if self.hover.is_none() && focus == Some(index) {
                        1.0
                    } else {
                        tint
                    }
                } else if let Some((hovered, amount)) = self.popup_tint {
                    if hovered == index { amount } else { 0.0 }
                } else if self.hover.or(focus) == Some(index) {
                    1.0
                } else {
                    0.0
                };

                draw_row(
                    brush,
                    row,
                    item,
                    tint,
                    leading,
                    #[cfg(feature = "icons")]
                    icons.as_deref_mut(),
                );
            }
        }

        brush.painter.set_clip(clip);
    }

    /// Paint a scrollable context surface that also contains fields or toggles.
    /// Use a default menu and pass its inset bounds to input methods.
    /// ```text
    /// use stilra_ui::widgets::{Menu, MenuItem, PopupItem};
    /// let items = [MenuItem::Action(PopupItem::new("Open"))];
    /// assert_eq!(Menu::default().content_height(items.len()), 32);
    /// ```
    pub fn paint_context<'a>(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        items: &[super::MenuItem<'a>],
        #[cfg(feature = "icons")] mut icons: Option<&mut Icons>,
    ) {
        self.popup_surface(brush, area);
        self.paint_items(
            brush,
            area.inset(Self::POPUP_ROW_INSET),
            items.len(),
            |index| items[index],
            Some(&mut |brush, row, item, tint| {
                draw_row(
                    brush,
                    row,
                    item,
                    tint,
                    item.icon.is_some(),
                    #[cfg(feature = "icons")]
                    icons.as_deref_mut(),
                );
            }),
        );
    }
}

pub(super) fn separator(brush: &mut Brush, row: Rect, y: i32) {
    let ink = brush.theme.separator;
    brush.painter.horizontal_rule(
        Rect::new(row.x + 4, y, row.width - 8, 1),
        crate::Rgba {
            alpha: ink.alpha.saturating_mul(2),
            ..ink
        },
    );
}

pub(super) fn height_of(item: PopupItem<'_>) -> i32 {
    if item.kind == Kind::Separator {
        SECTION
    } else {
        ROW_HEIGHT + i32::from(item.section) * SECTION
    }
}

fn label_width(text: &mut Text, label: &str, style: Style, scale: Scale) -> i32 {
    text.label(label, style, ROW_HEIGHT, scale)
        .map_or(0, |label| scale.logical_ceil(label.width()) + 1)
}

fn draw_row(
    brush: &mut Brush,
    row: Rect,
    item: PopupItem<'_>,
    tint: f32,
    leading: bool,
    #[cfg(feature = "icons")] icons: Option<&mut Icons>,
) {
    if item.is_shifted() && item.enabled {
        let base = crate::Rgba {
            alpha: 26,
            ..brush.theme.danger
        };
        brush.painter.fill(row, 8, base);
        if tint > 0.0 {
            let hover = crate::Rgba {
                alpha: 32,
                ..brush.theme.danger
            };
            brush.tint(row, 8, hover, tint);
        }
    } else {
        brush.tint(row, 8, brush.theme.hover, tint);
    }

    if item.kind == Kind::Heading {
        brush.label_left(item.label, LABEL, row.inset(INSET), brush.theme.accent_text);
        return;
    }

    let ink = if !item.enabled {
        brush.theme.text3
    } else if item.destructive {
        brush.theme.danger
    } else {
        brush.theme.text1
    };
    let icon_rect = Rect::new(row.x + INSET, row.y + (row.height - ICON) / 2, ICON, ICON);

    match item.icon {
        Some(PopupIcon::Symbol(icon)) => brush.painter.glyph(0, icon, icon_rect, ICON, ink),
        #[cfg(feature = "icons")]
        Some(PopupIcon::Application(id))
            if icons.is_some_and(|icons| brush.painter.app_icon(icons, id, icon_rect, ICON)) => {}
        Some(PopupIcon::Application(_)) => {
            brush.painter.glyph(0, IconKind::File, icon_rect, ICON, ink);
        }
        #[cfg(feature = "icons")]
        Some(PopupIcon::Image(icon)) => brush.painter.pixel_icon(icon, icon_rect),
        None => {}
    }

    let mut label = row.inset(INSET);

    if leading {
        label.x += ICON + INSET;
        label.width -= ICON + INSET;
    }

    if !item.shortcut.is_empty() {
        let width = label_width(brush.text, item.shortcut, SHORTCUT, brush.painter.scale());
        if item.is_shifted() && item.enabled {
            const PILL_PAD: i32 = 5;
            const PILL_HEIGHT: i32 = 18;
            let pill_width = width + PILL_PAD * 2;
            let pill = Rect::new(
                label.right() - pill_width,
                row.y + (row.height - PILL_HEIGHT) / 2,
                pill_width,
                PILL_HEIGHT,
            );
            let fill = crate::Rgba {
                alpha: 36,
                ..brush.theme.danger
            };
            let border = crate::Rgba {
                alpha: 88,
                ..brush.theme.danger
            };
            brush.frame(pill, 5, fill, Some(border));
            let shortcut = Rect::new(pill.x + PILL_PAD, row.y, width, row.height);
            brush.label_left(item.shortcut, SHORTCUT, shortcut, brush.theme.danger);
        } else {
            let shortcut = Rect::new(label.right() - width, row.y, width, row.height);
            brush.label_left(item.shortcut, SHORTCUT, shortcut, brush.theme.text2);
        }
        label.width -= width + GAP;
    } else if item.is_submenu() {
        let arrow = Rect::new(label.right() - ICON, row.y, ICON, row.height);
        let direction = if item.kind == Kind::SubmenuLeft {
            IconKind::ChevronLeft
        } else {
            IconKind::ChevronRight
        };
        brush.painter.glyph(0, direction, arrow, ICON, ink);
        label.width -= INSET + ICON;
    }

    if label.width > 0 {
        brush.label_left(item.label, LABEL, label, ink);
    }
}

#[cfg(test)]
mod tests;
