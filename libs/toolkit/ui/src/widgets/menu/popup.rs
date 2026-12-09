//! Shared context menu layout and interaction.

use super::{KEY_END, KEY_ENTER, KEY_HOME, KEY_RIGHT, KEY_SPACE, Menu, MenuAction, ROW_HEIGHT};
#[cfg(feature = "icons")]
use crate::icon::Icons;
use crate::{IconKind, Rect, Scale, Text, text::Style, widgets::Brush};

const INSET: i32 = 8;
const SHADOW: i32 = 4;
const SECTION: i32 = 8;
const ICON: i32 = 16;
const GAP: i32 = 24;
const LABEL: Style = Style::new(13, 400);
const SHORTCUT: Style = Style::new(11, 400);

mod item;

use item::Kind;
pub use item::{PopupIcon, PopupItem};

impl Menu {
    /// Distance between the surface edge and its first menu row.
    pub const POPUP_ROW_INSET: i32 = INSET + SHADOW;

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
            } else if item.kind == Kind::Submenu {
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

    pub fn hover_popup<'a>(
        &mut self,
        area: Rect,
        position: Option<(i32, i32)>,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> bool {
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let next = position
            .filter(|&(x, y)| inner.contains(x, y))
            .and_then(|(x, y)| {
                let mut top = inner.y - self.scroll;
                (0..count).find(|&index| {
                    let item = items(index);
                    let row = Rect::new(
                        inner.x,
                        top + i32::from(item.section) * SECTION,
                        inner.width,
                        ROW_HEIGHT,
                    );
                    top += height_of(item);
                    item.enabled && item.kind != Kind::Separator && row.contains(x, y)
                })
            });
        self.keyed &= next.is_none();
        std::mem::replace(&mut self.hover, next) != next
    }

    pub fn key_popup<'a>(
        &mut self,
        area: Rect,
        code: u32,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> MenuAction {
        let enabled = |index| {
            let item = items(index);
            item.enabled && item.kind != Kind::Separator
        };

        if self.focus >= count || !enabled(self.focus) {
            self.focus = (0..count).find(|&index| enabled(index)).unwrap_or(0);
        }

        let next = match code {
            KEY_HOME => (0..count).find(|&index| enabled(index)),
            KEY_END => (0..count).rev().find(|&index| enabled(index)),
            KEY_RIGHT if self.focus < count && items(self.focus).kind == Kind::Submenu => {
                return MenuAction::Activate(self.focus);
            }
            KEY_ENTER | KEY_SPACE if self.focus < count && !enabled(self.focus) => {
                return MenuAction::Keep;
            }
            _ => {
                let action = self.key_action(code, count, enabled);

                if action != MenuAction::Redraw {
                    return action;
                }

                Some(self.focus)
            }
        };

        if let Some(index) = next.filter(|&index| index < count) {
            self.focus = index;
            let inner = area.inset(Self::POPUP_ROW_INSET);
            self.sync_scroll((super::scroll::content_height(count, &items) - inner.height).max(0));
            // Measure against where a running glide is heading, so held keys chain.
            let goal = self.scroll_goal();
            let shift = self.scroll - goal;
            let row = self.popup_row(area, index, &items);
            let target = goal + (row.bottom() + shift - inner.bottom()).max(0)
                - (inner.y - (row.y + shift)).max(0);
            self.scroll_to(target);
        }

        self.hover = None;
        self.keyed = true;
        MenuAction::Redraw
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
        brush.shadowed_popover(area.inset(SHADOW), 12, SHADOW);
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(inner));
        let leading = (0..count).any(|index| items(index).icon.is_some());
        let focus = (self.focus..count)
            .chain(0..self.focus.min(count))
            .find(|&index| items(index).enabled && items(index).kind != Kind::Separator)
            .filter(|_| self.keyed || !self.quiet_focus);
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
        brush.shadowed_popover(area.inset(SHADOW), 12, SHADOW);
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
    brush.painter.line(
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
    brush.tint(row, 8, brush.theme.hover, tint);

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
        let shortcut = Rect::new(label.right() - width, row.y, width, row.height);
        brush.label_left(item.shortcut, SHORTCUT, shortcut, brush.theme.text2);
        label.width -= width + GAP;
    } else if item.kind == Kind::Submenu {
        let arrow = Rect::new(label.right() - ICON, row.y, ICON, row.height);
        brush
            .painter
            .glyph(0, IconKind::ChevronRight, arrow, ICON, ink);
        label.width -= INSET + ICON;
    }

    if label.width > 0 {
        brush.label_left(item.label, LABEL, label, ink);
    }
}
