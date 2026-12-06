use super::{ControlFlow, Input, Overlay, Result, Size};

impl Overlay {
    /// Configure a fullscreen keyboard menu with a transparent background.
    pub fn menu(name: &str) -> Menu<'_> {
        Menu {
            name,
            background: |_| stilra_ui::Rgba::TRANSPARENT,
            bounds: None,
            wake: None,
            size: None,
        }
    }

    /// Configure a centered keyboard dialog with the given logical dimensions.
    ///
    /// ```
    /// use stilra_app::{Size, overlay::Overlay};
    /// let dialog = Overlay::dialog("confirm", Size::new(384, 160));
    /// ```
    pub fn dialog(name: &str, size: Size) -> Menu<'_> {
        Menu {
            size: Some(size),
            ..Self::menu(name)
        }
    }
}

/// Keyboard-exclusive menu or dialog presentation.
///
/// ```
/// use stilra_app::overlay::Overlay;
/// let menu = Overlay::menu("actions").background(|theme| theme.overlay_scrim);
/// ```
pub struct Menu<'a> {
    wake: Option<std::os::fd::BorrowedFd<'a>>,
    name: &'a str,
    background: fn(&stilra_ui::Theme) -> stilra_ui::Rgba,
    bounds: Option<fn(Size) -> stilra_ui::Rect>,
    size: Option<Size>,
}

impl<'a> Menu<'a> {
    /// Wake the update callback on external readiness. The caller handles shutdown signals.
    pub fn wake_on(mut self, fd: std::os::fd::BorrowedFd<'a>) -> Self {
        self.wake = Some(fd);
        self
    }

    pub fn background(mut self, color: fn(&stilra_ui::Theme) -> stilra_ui::Rgba) -> Self {
        self.background = color;
        self
    }

    /// Bounds of all menu content over its uniform background.
    ///
    /// ```
    /// use stilra_app::overlay::Overlay;
    /// use stilra_ui::Rect;
    /// let menu = Overlay::menu("actions").bounds(|_| Rect::new(0, 0, 320, 240));
    /// ```
    pub fn bounds(mut self, bounds: fn(Size) -> stilra_ui::Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Return the compositor pid after the menu closes.
    pub fn run<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        mut input: impl FnMut(&mut M, Input, &L),
        mut update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        mut paint: impl FnMut(&M, &mut stilra_ui::Brush, &L),
    ) -> Result<Option<u32>> {
        use stilra_wlclient::{
            LayerSurface,
            layer::{Anchor, KeyboardInteractivity, Layer},
        };
        let role = LayerSurface::builder(Layer::Overlay)
            .namespace(self.name)
            .exclusive_zone(-1)
            .keyboard(KeyboardInteractivity::Exclusive);
        let role = match self.size {
            Some(size) => role.size(size),
            None => role.anchor(Anchor::all()),
        };

        let look = stilra_ui::Look::load();
        let background = (self.background)(&look.theme).premultiplied_argb();
        let mut session = Overlay::open_with_wake(
            role,
            true,
            self.bounds.map(|_| background),
            self.wake,
            self.size.is_some(),
        )?;
        session.window.background = background;
        let pid = session.compositor_pid;
        let mut text = stilra_ui::Text::from_look(&look);
        session.run(|window| {
            let layout = layout(window.size());

            for slot in &mut window.input {
                let event = stilra_sys::secret::take_input(
                    slot,
                    Input::Pointer(stilra_wlclient::PointerEvent::Leave),
                );
                input(model, event, &layout);
            }

            window.input.clear();

            match update(model) {
                ControlFlow::Break(()) => return Ok(ControlFlow::Break(())),
                ControlFlow::Continue(true) => window.invalidate(),
                ControlFlow::Continue(false) => {}
            }

            let bounds = self.bounds.map(|bounds| bounds(window.size()));
            window.draw_region(bounds, |painter, _| {
                paint(model, &mut painter.widgets(&mut text, &look.theme), &layout)
            })?;
            Ok(ControlFlow::Continue(None))
        })?;
        Ok(pid)
    }
}
