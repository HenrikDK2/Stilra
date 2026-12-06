use super::{Brush, Button};
use crate::{IconKind, Rect, interact::State};

/// Round icon button. A trailing row skips unavailable actions during layout
/// so they take no space and have no hit target.
///
/// ```
/// use stilra_ui::{IconKind, Rect, widgets::IconButton};
///
/// let row = Rect::new(0, 0, 180, 32);
/// let actions = [(0, None), (1, Some(IconKind::Power))];
/// let mut buttons = IconButton::trailing(row, 8, actions);
/// let (action, button) = buttons.next().unwrap();
/// assert_eq!((action, button.bounds().right()), (1, 180));
/// assert!(buttons.next().is_none());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct IconButton {
    rect: Rect,
    icon: IconKind,
}

impl IconButton {
    /// Rounded chrome for custom icon content on a shared surface.
    ///
    /// ```
    /// use stilra_ui::{Rect, widgets::IconButton};
    /// let tile = IconButton::flat_tile(Rect::new(0, 0, 28, 28));
    /// assert_eq!(tile.role(), stilra_ui::widgets::Kind::Plain);
    /// ```
    pub fn flat_tile(rect: Rect) -> Button<'static> {
        Button::tile(rect, crate::Rgba::default())
            .radius(8)
            .focus_gap(0)
    }

    pub fn new(rect: Rect, icon: IconKind) -> Self {
        Self { rect, icon }
    }

    /// Lay out square buttons from the right, returning the rightmost first.
    pub fn trailing<Actions>(
        row: Rect,
        gap: i32,
        actions: Actions,
    ) -> impl Iterator<Item = (usize, Self)>
    where
        Actions: IntoIterator<Item = (usize, Option<IconKind>)>,
        Actions::IntoIter: DoubleEndedIterator,
    {
        let mut right = row.right();

        actions.into_iter().rev().filter_map(move |(action, icon)| {
            let icon = icon?;
            let rect = Rect::new(right - row.height, row.y, row.height, row.height);
            right = rect.x - gap;

            Some((action, Self::new(rect, icon)))
        })
    }

    pub fn bounds(self) -> Rect {
        self.rect
    }

    /// Paint using a stable glyph cache slot supplied by the caller.
    pub fn paint(self, brush: &mut Brush, state: State, cache_slot: usize) {
        let button = Button::tile(self.rect, brush.theme.card)
            .radius(self.rect.height / 2)
            .focus_gap(0);
        button.backdrop(brush, state);
        button.hover(brush, state);
        button.focus(brush, state);

        let ink = if state.disabled {
            brush.theme.text3
        } else {
            brush.theme.text1
        };
        brush
            .painter
            .glyph(cache_slot, self.icon, self.rect, 18, ink);
    }
}
