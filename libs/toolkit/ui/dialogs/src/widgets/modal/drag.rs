//! Pointer placement of a modal inside its parent window.
use super::{Modal, Rect};

impl Modal {
    /// The top inset and first heading row. Exclude any controls in this region.
    pub fn drag_heading(card: Rect) -> Rect {
        Rect::new(
            card.x,
            card.y,
            card.width,
            card.height.min(Self::INSET + 44),
        )
    }
}

/// A modal starts centered. Move the card and its targets together, leaving
/// the scrim fixed. Call [`Self::place`] again when the window or card changes.
///
/// ```
/// use stilra_ui_dialogs::{Rect, widgets::{Modal, ModalDrag}};
/// let window = Rect::new(0, 0, 800, 600);
/// let card = Modal::centered(window, 480, 148);
/// let mut drag = ModalDrag::default();
/// assert!(drag.begin(Modal::drag_heading(card), (200, 250)));
/// drag.motion((230, 270));
/// assert_eq!(drag.place(window, card), window.offset(30, 20));
/// drag.end();
/// ```
#[derive(Default)]
pub struct ModalDrag {
    offset: (i32, i32),
    anchor: Option<(i32, i32)>,
}

impl ModalDrag {
    /// Translate a rectangle supplied in the original centered geometry.
    pub fn translated(&self, centered: Rect) -> Rect {
        centered.offset(self.offset.0, self.offset.1)
    }

    /// The primary button pressed over an unoccupied header.
    pub fn begin(&mut self, centered: Rect, point: (i32, i32)) -> bool {
        if self.active() || !self.translated(centered).contains(point.0, point.1) {
            return false;
        }
        self.anchor = Some((point.0 - self.offset.0, point.1 - self.offset.1));
        true
    }

    pub fn active(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn motion(&mut self, point: (i32, i32)) {
        if let Some((x, y)) = self.anchor {
            self.offset = (point.0.saturating_sub(x), point.1.saturating_sub(y));
        }
    }

    /// Return translated centering bounds. Preserve the 12 px modal gutter
    /// on each axis with room for it. A tightly fitted axis stays centered.
    pub fn place(&mut self, window: Rect, card: Rect) -> Rect {
        let room = window.inset(12);
        self.offset.0 = self.offset.0.clamp(
            (room.x - card.x).min(0),
            (room.right() - card.right()).max(0),
        );
        self.offset.1 = self.offset.1.clamp(
            (room.y - card.y).min(0),
            (room.bottom() - card.bottom()).max(0),
        );
        window.offset(self.offset.0, self.offset.1)
    }

    /// Finish on release, device leave or loss of focus without snapping back.
    pub fn end(&mut self) {
        self.anchor = None;
    }
}

#[test]
fn dragging_tracks_the_grab_offset_and_stops_on_release() {
    let window = Rect::new(0, 0, 800, 600);
    let card = Modal::centered(window, 480, 148);
    let mut heading = Modal::drag_heading(card);
    heading.width -= 60;
    let mut drag = ModalDrag::default();
    assert!(!drag.begin(heading, (card.right() - 44, card.y + 34)));
    assert!(!drag.begin(heading, (card.x + 24, card.bottom() - 32)));
    assert!(drag.begin(heading, heading.center()));
    let (x, y) = heading.center();
    drag.motion((x - 55, y + 20));
    assert_eq!(drag.place(window, card), window.offset(-55, 20));
    drag.end();
    drag.motion((x, y));
    assert_eq!(drag.place(window, card), window.offset(-55, 20));
    assert!(drag.begin(heading, (x - 55, y + 20)));
    drag.motion((x, y));
    assert_eq!(drag.place(window, card), window);
}

#[test]
fn dragging_clamps_each_axis_after_resize_or_content_growth() {
    let window = Rect::new(0, 0, 640, 420);
    let card = Modal::centered(window, 480, 148);
    let mut drag = ModalDrag::default();
    assert!(drag.begin(Modal::drag_heading(card), (120, 176)));
    drag.motion((-400, 850));
    assert_eq!(drag.place(window, card), window.offset(-68, 124));
    drag.end();
    let tall = Modal::centered(window, 548, 396);
    assert_eq!(drag.place(window, tall), window.offset(-34, 0));
    let narrow = Rect::new(0, 0, 572, 420);
    assert_eq!(
        drag.place(narrow, Modal::centered(narrow, 548, 396)),
        narrow
    );
}
