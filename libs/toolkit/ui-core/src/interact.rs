//! Pointer and keyboard interaction state over numbered widgets: which one is
//! hovered, pressed (dragged) or focused. The app maps widget rectangles to
//! indices; this module keeps the state and reports what to repaint.

mod ease;
pub use ease::{EASE_NS, Ease};
mod focus_ring;
pub use focus_ring::FocusRing;
mod pointer_feedback;
pub use pointer_feedback::{PointerFeedback, PointerHit, ResizeCursor};
mod pointer_paint;
pub use pointer_paint::PointerPaint;

/// A hover or focus move: the widgets that lost and gained the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: Option<usize>,
    pub to: Option<usize>,
}

impl Change {
    /// Both widgets that need repainting.
    ///
    /// ```text
    /// use stilra_ui_core::interact::Interact;
    ///
    /// let mut pointer = Interact::default();
    /// pointer.hover(Some(1));
    /// let change = pointer.hover(Some(4)).unwrap();
    /// assert_eq!(change.ids().collect::<Vec<_>>(), [1, 4]);
    /// ```
    pub fn ids(self) -> impl Iterator<Item = usize> {
        self.from.into_iter().chain(self.to)
    }
}

/// How a widget is drawn: independent flags, set by [`Interact::state`] and
/// [`Focus::state`] or by hand.
#[expect(clippy::struct_excessive_bools, reason = "independent widget flags")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub hover: bool,
    /// Button held down; drawn like hover.
    pub pressed: bool,
    pub focus: bool,
    pub selected: bool,
    pub disabled: bool,
}

/// Hover, press and drag over widget indices.
///
/// ```text
/// use stilra_ui_core::interact::Interact;
///
/// let mut pointer = Interact::default();
/// assert!(pointer.hover(Some(2)).is_some());
/// assert!(pointer.hover(Some(2)).is_none());
/// pointer.press();
/// assert!(pointer.state(2).pressed);
/// assert_eq!(pointer.release(), Some(2));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interact {
    hover: Option<usize>,
    pressed: Option<usize>,
}

impl Interact {
    pub fn hovered(&self) -> Option<usize> {
        self.hover
    }

    /// The widget a held button went down on; a drag follows it.
    pub fn pressed(&self) -> Option<usize> {
        self.pressed
    }

    /// Pointer moved over `to` (`None`: over nothing or left). `None` result
    /// when nothing changed.
    pub fn hover(&mut self, to: Option<usize>) -> Option<Change> {
        let from = std::mem::replace(&mut self.hover, to);

        (from != to).then_some(Change { from, to })
    }

    /// Button went down on the hovered widget.
    pub fn press(&mut self) -> Option<usize> {
        self.pressed = self.hover;
        self.pressed
    }

    /// Button went up; the widget clicked when still over the pressed one.
    pub fn release(&mut self) -> Option<usize> {
        let pressed = self.pressed.take();

        pressed.filter(|id| self.hover == Some(*id))
    }

    /// Flags for drawing widget `id`.
    pub fn state(&self, id: usize) -> State {
        State {
            hover: self.hover == Some(id),
            pressed: self.pressed == Some(id),
            ..State::default()
        }
    }

    /// Forgets `id` after it disappeared.
    pub fn forget(&mut self, id: usize) {
        self.hover = self.hover.filter(|hover| *hover != id);
        self.pressed = self.pressed.filter(|pressed| *pressed != id);
    }
}

/// Keyboard focus over widget indices. The ring shows only while the surface
/// holds keyboard focus: call [`Focus::sync`] with `false` from
/// `SeatHandler::keyboard_leave`, or with `Seat::keyboard_focus().is_some()`
/// when the focused surface may have changed.
///
/// ```text
/// use stilra_ui_core::interact::Focus;
///
/// let mut focus = Focus::default();
/// focus.next(3);
/// focus.next(3);
/// assert_eq!(focus.current(), Some(1));
/// focus.sync(false);
/// assert_eq!(focus.current(), None);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    current: Option<usize>,
}

impl Focus {
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn set(&mut self, to: Option<usize>) -> Option<Change> {
        let from = std::mem::replace(&mut self.current, to);

        (from != to).then_some(Change { from, to })
    }

    /// Next of `count` widgets, wrapping; the first when nothing has focus.
    pub fn next(&mut self, count: usize) -> Option<Change> {
        self.set((count != 0).then(|| self.current.map_or(0, |at| at.wrapping_add(1) % count)))
    }

    /// Previous widget, stopping at the first; the first when nothing has focus.
    pub fn previous(&mut self) -> Option<Change> {
        self.set(Some(self.current.map_or(0, |at| at.saturating_sub(1))))
    }

    /// Drops focus when the surface lost keyboard focus.
    pub fn sync(&mut self, keyboard_focused: bool) -> Option<Change> {
        if keyboard_focused {
            return None;
        }

        self.set(None)
    }

    /// Flags for drawing widget `id`.
    pub fn state(&self, id: usize) -> State {
        State {
            focus: self.current == Some(id),
            ..State::default()
        }
    }

    /// Forgets `id` after it disappeared.
    pub fn forget(&mut self, id: usize) {
        self.current = self.current.filter(|focus| *focus != id);
    }
}
