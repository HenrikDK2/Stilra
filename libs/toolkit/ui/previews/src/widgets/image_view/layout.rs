//! Header and stage geometry shared by painting, hit tests and the host.

use super::{Control, ImageView};
use crate::Rect;

const INSET: i32 = 12;
/// Header buttons are 36 px squares, 8 px below the card top.
const BUTTON: i32 = 36;
const ZOOM: (i32, i32) = (72, 28);

/// Geometry shared by viewer painting and input. The window is the card; over Files
/// the card is inset from the scrim.
///
/// ```
/// use stilra_ui_previews::{Rect, widgets::ImageLayout};
/// let layout = ImageLayout::new(Rect::new(0, 0, 920, 688), true);
/// let overlay = ImageLayout::new(Rect::new(0, 0, 920, 688), false);
/// ```
pub struct Layout {
    pub(super) outer: Rect,
    pub(super) card: Rect,
    pub(super) stage: Rect,
    /// In focus order. The zoom button sits left of the chevrons; see [`Layout::zoom`].
    pub(super) buttons: [(Control, Rect); 5],
    separator: Rect,
    zoom_alone: Rect,
    pub(super) standalone: bool,
}

impl Layout {
    pub fn new(outer: Rect, standalone: bool) -> Self {
        let card = if standalone {
            outer
        } else {
            outer.inset(INSET)
        };
        let button = |x: i32| Rect::new(x, card.y + 8, BUTTON, BUTTON);
        let close = button(card.right() - 44);
        let open = button(close.x - 40);
        let left = if standalone { open.x } else { close.x };
        let next = button(left - 20 - BUTTON);
        let previous = next.offset(-112, 0);
        let zoom = |right: i32| Rect::new(right - ZOOM.0, close.y + 4, ZOOM.0, ZOOM.1);
        let zoom_next = zoom(previous.x - 16);
        let stage = Rect::from_edges(
            card.x + INSET,
            close.bottom() + 8,
            card.right() - INSET,
            card.bottom() - INSET,
        );

        Self {
            outer,
            card,
            stage,
            buttons: [
                (Control::Zoom, zoom_next),
                (Control::Previous, previous),
                (Control::Next, next),
                (
                    Control::Open,
                    if standalone { open } else { Rect::default() },
                ),
                (Control::Close, close),
            ],
            separator: Rect::new(left - 10, close.y + 8, 1, 20),
            zoom_alone: zoom(left - 16),
            standalone,
        }
    }

    pub(super) fn button(&self, control: Control) -> Rect {
        self.buttons
            .iter()
            .find(|(candidate, _)| *candidate == control)
            .map_or_else(Rect::default, |(_, area)| *area)
    }

    /// The zoom indicator moves next to the separator when there are no chevrons.
    pub(super) fn zoom(&self, multiple: bool) -> Rect {
        if multiple {
            self.button(Control::Zoom)
        } else {
            self.zoom_alone
        }
    }

    pub(super) fn separator(&self, multiple: bool) -> Option<Rect> {
        (multiple || self.standalone).then_some(self.separator)
    }

    /// The header strip a window can be dragged by: everything left of the zoom indicator.
    pub fn drag(&self) -> Rect {
        let zoom = self.button(Control::Zoom);
        Rect::from_edges(self.card.x, self.card.y, zoom.x - 16, self.card.y + 48)
    }

    pub(super) fn available(&self, view: &ImageView, control: Control) -> bool {
        match control {
            Control::Open => self.standalone,
            Control::Close => true,
            Control::Zoom => view.base.is_some(),
            Control::Previous | Control::Next => view.step_target(control, 1).is_some(),
        }
    }
}

impl ImageView {
    /// Controls with their painted rectangles, in focus order.
    pub(super) fn controls(&self, layout: &Layout) -> [(Control, Rect); 5] {
        let mut controls = layout.buttons;
        controls[0].1 = layout.zoom(self.paths.len() > 1);
        controls
    }
}
