use super::{ControlFlow, Input, Overlay, OverlaySession, Result, Role, Size, WindowDialog};
use crate::{
    text_field::Credential,
    ui::{TextEdit, TextStorage},
};

use super::place::TopPlacement;
use stilra_ui::interact::{PointerFeedback, PointerHit};

mod entrypoints;
mod input;
mod pointer;

mod field;
pub use field::ActiveField;
type Frame = ControlFlow<MenuExit, (bool, Option<u64>)>;

/// How to close a timed menu.
///
/// ```
/// use stilra_app::overlay::MenuExit;
/// let exit = MenuExit::Activate("org.example.Editor".to_owned());
/// ```
pub enum MenuExit {
    Dismiss,
    Activate(String),
}

/// Shared menu feedback sampled at the frame's presentation time.
pub type PointerPaint<'a> = stilra_ui::interact::PointerPaint<'a, usize>;

impl Overlay {
    /// Configure a fullscreen keyboard menu with a transparent background.
    pub fn menu(name: &str) -> Menu<'_> {
        Menu {
            name,
            background: |_| stilra_ui::Rgba::TRANSPARENT,
            bounds: None,
            wake: Vec::new(),
            hidden: None,
            size: None,
            window: None,
            resizable: None,
            top_inset: None,
            top_fraction: None,
            animation_frames: false,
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

/// Menu or dialog presentation.
///
/// ```
/// use stilra_app::overlay::Overlay;
/// let menu = Overlay::menu("actions").background(|theme| theme.overlay_scrim);
/// ```
pub struct Menu<'a> {
    wake: Vec<std::os::fd::BorrowedFd<'a>>,
    hidden: Option<&'a std::cell::Cell<bool>>,
    name: &'a str,
    background: fn(&stilra_ui::Theme) -> stilra_ui::Rgba,
    bounds: Option<fn(Size) -> stilra_ui::Rect>,
    size: Option<Size>,
    window: Option<(&'a str, stilra_ui::Rect)>,
    resizable: Option<Size>,
    top_inset: Option<i32>,
    top_fraction: Option<f64>,
    animation_frames: bool,
}

impl<'a> Menu<'a> {
    /// Place a layer dialog near the top with side clearance on narrow outputs.
    ///
    /// ```
    /// use stilra_app::{Size, overlay::Overlay};
    /// let search = Overlay::dialog("search", Size::new(560, 272)).top_inset(72);
    /// ```
    pub fn top_inset(mut self, pixels: i32) -> Self {
        self.top_inset = Some(pixels);
        self
    }

    /// Place a layer dialog so its top sits `fraction` of the output's logical
    /// height down, clamped to keep the whole dialog on screen. Side clearance
    /// matches [`Menu::top_inset`], which also sets the fallback when the output
    /// height cannot be measured. The margin follows output size and scale changes.
    ///
    /// ```
    /// use stilra_app::{Size, overlay::Overlay};
    /// let search = Overlay::dialog("search", Size::new(560, 272)).top_fraction(0.25);
    /// ```
    pub fn top_fraction(mut self, fraction: f64) -> Self {
        self.top_fraction = Some(fraction.clamp(0.0, 1.0));
        self
    }

    /// Present a sized dialog as a window with normal keyboard focus.
    /// The drag region uses logical coordinates inside the dialog.
    ///
    /// ```
    /// use stilra_app::{Size, overlay::Overlay, ui::Rect};
    /// let dialog = Overlay::dialog("connect", Size::new(384, 160))
    ///     .movable("Connect", Rect::new(0, 0, 384, 48));
    /// ```
    pub fn movable(mut self, title: &'a str, drag: stilra_ui::Rect) -> Self {
        self.window = Some((title, drag));
        self
    }

    /// Let the user resize a [`movable`](Menu::movable) dialog down to `min`.
    /// The layout callback receives the current size and the drag region
    /// keeps its margins as the window grows.
    ///
    /// ```
    /// use stilra_app::{Size, overlay::Overlay, ui::Rect};
    /// let viewer = Overlay::dialog("viewer", Size::new(920, 688))
    ///     .movable("Viewer", Rect::new(48, 0, 824, 48))
    ///     .resizable(Size::new(480, 360));
    /// ```
    pub fn resizable(mut self, min: Size) -> Self {
        self.resizable = Some(min);
        self
    }

    /// Request compositor frames while a timed update has a deadline.
    /// The deadline remains a fallback when frame callbacks are delayed.
    pub fn animation_frames(mut self) -> Self {
        self.animation_frames = true;
        self
    }

    /// Wake the update callback on external readiness. The caller handles shutdown signals.
    pub fn wake_on(mut self, fd: std::os::fd::BorrowedFd<'a>) -> Self {
        self.wake.push(fd);
        self
    }

    /// Keep `hidden` set while the dialog window is minimized or fully hidden. It changes
    /// before the next update, so the model can release what only a visible window needs.
    pub fn report_hidden(mut self, hidden: &'a std::cell::Cell<bool>) -> Self {
        self.hidden = Some(hidden);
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

    fn role(&self) -> Role<'a> {
        use stilra_wlclient::{
            LayerSurface,
            layer::{Anchor, KeyboardInteractivity, Layer},
        };
        let role = LayerSurface::builder(Layer::Overlay)
            .namespace(self.name)
            .exclusive_zone(-1)
            .keyboard(KeyboardInteractivity::Exclusive);

        match (self.size, self.window) {
            (Some(size), Some((title, drag))) => Role::Dialog {
                name: self.name,
                title,
                dialog: WindowDialog {
                    size,
                    drag,
                    min: self.resizable,
                },
            },
            (Some(size), None) if self.top_fraction.is_some() => Role::Proportional(TopPlacement {
                name: self.name,
                size,
                fraction: self.top_fraction.unwrap_or_default(),
                fallback: self.top_inset.unwrap_or(72),
            }),
            (Some(size), None) => {
                let mut role = role.size(size);

                if let Some(top) = self.top_inset {
                    role = role
                        .anchor(Anchor::Top | Anchor::Left | Anchor::Right)
                        .margin(top, 16, 0, 16);
                }

                Role::Layer(role)
            }
            (None, _) => Role::Layer(role.anchor(Anchor::all())),
        }
    }

    fn open_session(
        &self,
        look: &stilra_config::Look,
        editable: bool,
    ) -> Result<OverlaySession<'a>> {
        let background = (self.background)(&look.theme).premultiplied_argb();
        let mut session = Overlay::open_with_wake(
            self.role(),
            true,
            self.bounds.map(|_| background),
            &self.wake,
            self.size.is_some(),
            editable,
        )?;
        crate::profiling::milestone("service:overlay-menu-ready", [0; 3]);
        session.window.background = background;
        Ok(session)
    }

    fn run_inner<M, L, B: TextStorage>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        (mut input, hit): (
            impl FnMut(&mut M, Input, &L),
            impl Fn(&M, &L, f64, f64) -> PointerHit<usize>,
        ),
        mut update: impl FnMut(&mut M, stilra_wlclient::KeyMods) -> Frame,
        (mut paint, mut field): (
            impl FnMut(&M, &mut stilra_ui::Brush, &L, bool, PointerPaint<'_>),
            Option<impl FnMut(&mut M, Option<Input>) -> Option<ActiveField<'_, B>>>,
        ),
    ) -> Result<(Option<stilra_sys::peercred::PeerProcess>, Option<String>)> {
        let look = stilra_config::Look::load();
        let mut session = self.open_session(&look, field.is_some())?;
        crate::profiling::phase("startup:overlay");
        let compositor = session.compositor.take();
        let workers = session.worker_wakes.take();
        let mut text = stilra_ui::Text::new(&look.font, &look.mono);
        let mut had_focus = false;
        let mut feedback = PointerFeedback::default();
        let mut fallback = None;
        let mut token_deadline = None;
        let mut token = None;
        session.run(|window| {
            if let Some(deadline) = token_deadline {
                return Ok(activation_reply(window, &mut token, deadline));
            }

            let layout = layout(window.size());
            let mut field_changed = input::dispatch(
                window,
                model,
                &layout,
                &mut feedback,
                &mut text,
                (&mut input, &hit, &mut field),
            );
            let focused = window.seat.keyboard_focus().is_some();

            if let Some(field) = &mut field
                && let Some(ActiveField { edit, editing, .. }) = field(model, None)
            {
                if !focused || !editing {
                    edit.stop_caret();
                } else if let Some(paste) = window.pasted.take() {
                    field_changed |= paste.apply(edit);
                }
            }

            window.pasted = None;

            if let Some(hidden) = self.hidden {
                hidden.set(window.hidden);
            }

            let (dirty, model_deadline) = match update(model, window.modifiers) {
                ControlFlow::Continue(frame) => frame,
                ControlFlow::Break(MenuExit::Dismiss) => return Ok(ControlFlow::Break(())),
                ControlFlow::Break(MenuExit::Activate(app_id)) => {
                    if let Some(workers) = &workers {
                        super::activation::stop_workers(workers, &self.wake)?;
                    }
                    token_deadline = window.request_activation(&app_id);
                    return Ok(match token_deadline {
                        Some(deadline) => ControlFlow::Continue(Some(deadline)),
                        None => ControlFlow::Break(()),
                    });
                }
            };

            let now = stilra_wlclient::monotonic_ns();
            let dragging = pointer::dragging(field.as_mut().and_then(|field| field(model, None)));
            let (pointer_changed, pointer_sample) =
                pointer::refresh(window, &mut feedback, now, dragging, |x, y| {
                    hit(model, &layout, x, y)
                });

            let (deadline, damage) = field.as_mut().and_then(|field| field(model, None)).map_or(
                (None, None),
                |ActiveField { edit, editing, .. }| {
                    crate::text_field::advance(edit, focused && editing, now)
                },
            );

            // Only editable menus receive keyboard focus in their paint callback.
            // A plain menu can gain focus just after submitting its first frame.
            let focus_changed = field.is_some() && had_focus != focused;

            let animating = self.animation_frames && model_deadline.is_some();
            let animation_changed =
                animating != fallback.is_some() || fallback.is_some_and(|deadline| now >= deadline);
            let repaint =
                dirty || field_changed || pointer_changed || focus_changed || animation_changed;
            // Keep the original deadline across unrelated wakes such as buffer releases.
            if repaint {
                fallback = model_deadline.filter(|_| animating);
            }

            if repaint {
                window.invalidate();
            } else if let Some(rect) = damage
                && let Some(view) = &mut window.view
            {
                view.invalidate_rect(rect);
            }

            had_focus = focused;

            let bounds = self.bounds.map(|bounds| bounds(window.size()));
            window.draw_region(bounds, Some((&feedback, now, animating)), |painter, _| {
                paint(
                    model,
                    &mut painter.widgets(&mut text, &look.theme),
                    &layout,
                    focused,
                    PointerPaint::new(&feedback, pointer_sample),
                )
            })?;
            Ok(ControlFlow::Continue(
                deadline
                    .into_iter()
                    .chain(model_deadline)
                    .chain(fallback)
                    .min(),
            ))
        })?;
        Ok((compositor, token))
    }
}

fn activation_reply(
    window: &mut Overlay,
    token: &mut Option<String>,
    deadline: u64,
) -> ControlFlow<(), Option<u64>> {
    if let Some(reply) = window.activation_reply.take() {
        *token = Some(reply).filter(|reply| !reply.is_empty());
        ControlFlow::Break(())
    } else if stilra_wlclient::monotonic_ns() >= deadline {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(Some(deadline))
    }
}
