//! Geometry, painting, and hit testing for the visible accounts.

use super::{Layout, blend_avatar};
use crate::wl::Scale;
use std::ops::Range;
use stilra_ui::{Brush, Rect, Rgba, text::Style};

/// One account in the sign-in row.
///
/// ```
/// use stilra_app::lock_screen::sign_in::Account;
/// let account = Account { name: "Ada", picture: None };
/// ```
#[derive(Clone, Copy, Default)]
pub struct Account<'a> {
    pub name: &'a str,
    pub picture: Option<&'a [u32]>,
}

/// A bounded window of accounts and the fractional account index at its centre.
///
/// ```
/// use stilra_app::lock_screen::sign_in::{Account, AccountRow};
/// let accounts = [Account { name: "Ada", picture: None }];
/// let row = AccountRow::new(0.0, 1, &accounts);
/// ```
pub struct AccountRow<'a> {
    pub(super) position: f32,
    count: usize,
    accounts: &'a [Account<'a>],
}

impl<'a> AccountRow<'a> {
    pub const CAPACITY: usize = 5;

    pub fn new(position: f32, count: usize, accounts: &'a [Account<'a>]) -> Self {
        Self {
            position,
            count,
            accounts,
        }
    }

    /// Up to five entries around the current position.
    pub fn visible(position: f32, count: usize) -> Range<usize> {
        if count <= Self::CAPACITY {
            return 0..count;
        }

        let centre = position.round() as usize;
        let radius = Self::CAPACITY / 2;

        centre.saturating_sub(radius)..(centre + radius + 1).min(count)
    }

    fn entries<'b>(&'b self, layout: &'b Layout) -> impl Iterator<Item = (Account<'a>, Tile)> + 'b {
        Self::visible(self.position, self.count)
            .zip(self.accounts.iter().copied())
            .map(|(index, account)| {
                (
                    account,
                    layout.account_tile(index, self.position, self.count),
                )
            })
    }

    pub(super) fn paint(
        &self,
        brush: &mut Brush,
        layout: &Layout,
        pointer: Option<super::PointerPaint<'_>>,
    ) {
        for (index, (account, tile)) in
            Self::visible(self.position, self.count).zip(self.entries(layout))
        {
            let amount =
                super::PointerPaint::amount_in(pointer, super::PointerTarget::Carousel(index));
            brush.tint(tile.name, layout.px(8), brush.theme.hover, amount);

            if account.picture.is_none() {
                paint_placeholder(brush, tile.avatar, tile.opacity);
            }

            brush.label_ellipsized(
                account.name,
                Style::new(
                    layout.px(16) + (layout.px(8) as f32 * tile.emphasis).round() as i32,
                    650,
                ),
                tile.name,
                opacity(brush.theme.text1, tile.opacity),
            );
        }
    }

    pub(super) fn blend(&self, pixels: &mut [u32], area: Rect, scale: Scale, layout: &Layout) {
        for (account, tile) in self.entries(layout) {
            if let Some(picture) = account.picture {
                blend_avatar(
                    pixels,
                    area.width as usize,
                    tile.avatar.scaled(scale).offset(-area.x, -area.y),
                    picture,
                    tile.opacity,
                );
            }
        }
    }
}

struct Tile {
    avatar: Rect,
    name: Rect,
    opacity: f32,
    emphasis: f32,
}

impl Layout {
    /// Account currently under the pointer, using the row's painted position.
    pub fn account_at(&self, x: i32, y: i32, position: f32, count: usize) -> Option<usize> {
        AccountRow::visible(position, count).find(|&index| {
            let tile = self.account_tile(index, position, count);
            tile.opacity > 0.1 && (tile.avatar.contains(x, y) || tile.name.contains(x, y))
        })
    }

    fn account_tile(&self, index: usize, position: f32, count: usize) -> Tile {
        let offset = index as f32 - position;
        let emphasis = (1.0 - offset.abs()).max(0.0);
        let pitch = self.px(145).min((self.clock.width / 5).max(1));
        let side = ((0.60 + 0.40 * emphasis) * self.avatar.width.min(pitch) as f32).round() as i32;
        let x = self.avatar.center().0 + (offset * pitch as f32).round() as i32;
        let avatar = Rect::new(x - side / 2, self.avatar.center().1 - side / 2, side, side);
        let name = Rect::new(x - pitch / 2, self.name.y, pitch, self.name.height);

        let edge = if count > AccountRow::CAPACITY {
            (5.0 - 2.0 * offset.abs()).clamp(0.0, 1.0)
        } else {
            1.0
        };

        Tile {
            avatar,
            name,
            opacity: (0.60 + 0.40 * emphasis) * edge,
            emphasis,
        }
    }
}

pub(super) fn paint_placeholder(brush: &mut Brush, tile: Rect, alpha: f32) {
    let theme = brush.theme;
    let radius = tile.width / 2;
    let stroke = (tile.width / 42).max(1);
    brush
        .painter
        .fill(tile, radius, opacity(theme.highlight, alpha));
    brush
        .painter
        .ring(tile, radius, stroke, opacity(theme.border, alpha));
    let head_side = (tile.width * 22 / 100).max(1);
    let head = tile.place(head_side, head_side, 0.5, 0.33);
    let shoulders = tile.place((tile.width * 40 / 100).max(1), head_side, 0.5, 0.69);
    let ink = opacity(theme.text2, alpha);
    brush.painter.ring(head, head.width / 2, stroke, ink);
    brush
        .painter
        .ring(shoulders, shoulders.height / 2, stroke, ink);
}

fn opacity(mut color: Rgba, alpha: f32) -> Rgba {
    color.alpha = (color.alpha as f32 * alpha).round() as u8;
    color
}
