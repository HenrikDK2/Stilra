use super::{ControlFlow, Input, Overlay, Result, Size};
use crate::{text_field::Credential, ui::TextEdit};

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
        input: impl FnMut(&mut M, Input, &L),
        update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        mut paint: impl FnMut(&M, &mut stilra_ui::Brush, &L),
    ) -> Result<Option<u32>> {
        self.run_inner(
            model,
            layout,
            input,
            update,
            (
                |model, brush, layout, _| paint(model, brush, layout),
                None::<fn(&mut M, Option<Input>) -> Option<(&mut TextEdit<Credential>, bool, bool)>>,
            ),
        )
    }

    /// Run a dialog with credential fields. The accessor can move focus on pointer
    /// input before returning an edit, its focus state and its clipboard export policy.
    pub fn run_edit<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        input: impl FnMut(&mut M, Input, &L),
        update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        (paint, field): (
            impl FnMut(&M, &mut stilra_ui::Brush, &L, bool),
            impl FnMut(&mut M, Option<Input>) -> Option<(&mut TextEdit<Credential>, bool, bool)>,
        ),
    ) -> Result<Option<u32>> {
        self.run_inner(model, layout, input, update, (paint, Some(field)))
    }

    fn run_inner<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        mut input: impl FnMut(&mut M, Input, &L),
        mut update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        (mut paint, mut field): (
            impl FnMut(&M, &mut stilra_ui::Brush, &L, bool),
            Option<
                impl FnMut(&mut M, Option<Input>) -> Option<(&mut TextEdit<Credential>, bool, bool)>,
            >,
        ),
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
            field.is_some(),
        )?;
        session.window.background = background;
        let pid = session.compositor_pid;
        let mut text = stilra_ui::Text::from_look(&look);
        let mut had_focus = false;
        session.run(|window| {
            let layout = layout(window.size());
            let mut field_changed = false;

            for slot in &mut window.input {
                let event = stilra_sys::secret::take_input(
                    slot,
                    Input::Pointer(stilra_wlclient::PointerEvent::Leave),
                );

                if let Some((edit, editing, export)) =
                    field.as_mut().and_then(|field| field(model, Some(event)))
                {
                    let handled = match event {
                        Input::Key(key) if editing => match &mut window.clipboard {
                            Some(clipboard) => clipboard.key(
                                &window.queue,
                                window.seat.serial(),
                                edit,
                                key,
                                export,
                            ),
                            None => false,
                        },
                        Input::Key(_) => false,
                        Input::Pointer(event) => crate::text_field::pointer(edit, &mut text, event),
                    };

                    field_changed |= handled;

                    if handled && editing {
                        continue;
                    }
                }

                input(model, event, &layout);
            }

            window.input.clear();
            let focused = window.seat.keyboard_focus().is_some();

            if let Some(field) = &mut field
                && let Some((edit, editing, _)) = field(model, None)
            {
                if !focused || !editing {
                    edit.stop_caret();
                } else if let Some(paste) = window.pasted.take() {
                    field_changed |= paste.apply(edit);
                }
            }

            window.pasted = None;

            let ControlFlow::Continue(dirty) = update(model) else {
                return Ok(ControlFlow::Break(()));
            };

            let now = stilra_wlclient::monotonic_ns();
            let (deadline, damage) = field
                .as_mut()
                .and_then(|field| field(model, None))
                .map_or((None, None), |(edit, editing, _)| {
                    crate::text_field::advance(edit, focused && editing, now)
                });

            if dirty || field_changed || had_focus != focused {
                window.invalidate();
            } else if let Some(rect) = damage
                && let Some(view) = &mut window.view
            {
                view.invalidate_rect(rect);
            }

            had_focus = focused;

            let bounds = self.bounds.map(|bounds| bounds(window.size()));
            window.draw_region(bounds, |painter, _| {
                paint(
                    model,
                    &mut painter.widgets(&mut text, &look.theme),
                    &layout,
                    focused,
                )
            })?;
            Ok(ControlFlow::Continue(deadline))
        })?;
        Ok(pid)
    }
}
