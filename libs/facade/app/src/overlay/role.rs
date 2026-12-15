//! How an overlay presents its surface.

use super::place::TopPlacement;
use stilra_wlclient::{Size, layer::LayerBuilder};

#[derive(Clone, Copy)]
pub(super) struct WindowDialog {
    pub size: Size,
    pub drag: stilra_ui::Rect,
    /// Smallest size of a window the user may resize; `None` pins it to `size`.
    pub min: Option<Size>,
}

impl WindowDialog {
    /// The size to draw for a compositor configure. A resizable window takes
    /// each axis the compositor chose and otherwise keeps `current`.
    pub fn configured(self, requested: Size, current: Size) -> Size {
        if self.min.is_none() {
            return self.size;
        }

        let keep = |requested: u32, current: u32, initial: u32| match (requested, current) {
            (0, 0) => initial,
            (0, current) => current,
            (requested, _) => requested,
        };

        Size::new(
            keep(requested.width, current.width, self.size.width),
            keep(requested.height, current.height, self.size.height),
        )
    }

    /// The drag region at window `size`: it keeps its margins and spans the width.
    pub fn drag_at(self, size: Size) -> stilra_ui::Rect {
        if self.min.is_none() || size.is_empty() {
            return self.drag;
        }

        let spare = size.width as i32 - self.size.width as i32;

        stilra_ui::Rect::new(
            self.drag.x,
            self.drag.y,
            (self.drag.width + spare).max(0),
            self.drag.height,
        )
    }
}

pub(super) enum Role<'a> {
    Layer(LayerBuilder<'a>),
    Proportional(TopPlacement<'a>),
    Dialog {
        name: &'a str,
        title: &'a str,
        dialog: WindowDialog,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_ui::Rect;

    fn dialog(min: Option<Size>) -> WindowDialog {
        WindowDialog {
            size: Size::new(920, 688),
            drag: Rect::new(48, 0, 824, 48),
            min,
        }
    }

    #[test]
    fn fixed_dialog_ignores_the_compositor_size() {
        let fixed = dialog(None);

        assert_eq!(
            fixed.configured(Size::new(400, 300), Size::new(920, 688)),
            Size::new(920, 688)
        );
        assert_eq!(
            fixed.drag_at(Size::new(400, 300)),
            Rect::new(48, 0, 824, 48)
        );
    }

    #[test]
    fn resizable_dialog_follows_each_axis_and_keeps_its_drag_margins() {
        let window = dialog(Some(Size::new(480, 360)));
        let current = Size::new(920, 688);

        assert_eq!(window.configured(Size::new(0, 0), Size::default()), current);
        assert_eq!(
            window.configured(Size::new(600, 0), current),
            Size::new(600, 688)
        );
        assert_eq!(
            window.configured(Size::new(1256, 776), current),
            Size::new(1256, 776)
        );
        assert_eq!(
            window.drag_at(Size::new(1256, 776)),
            Rect::new(48, 0, 1160, 48)
        );
        assert_eq!(window.drag_at(Size::default()), Rect::new(48, 0, 824, 48));
    }
}
