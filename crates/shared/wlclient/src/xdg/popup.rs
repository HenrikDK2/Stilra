//! xdg popups placed by a positioner.

use std::sync::atomic::Ordering;

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_seat::WlSeat, wl_surface::WlSurface},
};

use wayland_protocols::xdg::shell::client::{
    xdg_popup,
    xdg_positioner::{self, Anchor, ConstraintAdjustment, Gravity},
    xdg_surface, xdg_wm_base,
};

use super::{XdgData, XdgHandler};
use crate::{LayerSurface, Size};

/// Rectangle on the parent surface the popup is anchored to, in logical pixels.
#[derive(Clone, Copy)]
struct AnchorRect {
    x: i32,
    y: i32,
    size: Size,
}

/// What a popup is attached to.
#[derive(Clone, Copy)]
enum Parent<'a> {
    Xdg(&'a xdg_surface::XdgSurface),
    Layer(&'a LayerSurface),
}

/// Placement and parent of a new popup; see [`Popup`] for an example.
///
/// Defaults: anchored to the center of a 1x1 rectangle at the parent's
/// origin, growing from its center, no constraint adjustment, no offset,
/// no grab.
pub struct PopupBuilder<'a> {
    parent: Parent<'a>,
    size: Size,
    anchor_rect: AnchorRect,
    anchor: Anchor,
    gravity: Gravity,
    constraints: ConstraintAdjustment,
    offset: (i32, i32),
    grab: Option<(&'a WlSeat, u32)>,
}

impl<'a> PopupBuilder<'a> {
    /// Anchor to the rectangle (`x`, `y`, `size`) on the parent.
    pub fn anchor_rect(mut self, x: i32, y: i32, size: Size) -> Self {
        self.anchor_rect = AnchorRect { x, y, size };
        self
    }

    /// Point of the anchor rectangle the popup attaches to.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Direction the popup extends from the anchor point.
    pub fn gravity(mut self, gravity: Gravity) -> Self {
        self.gravity = gravity;
        self
    }

    /// How the compositor may move or flip the popup to keep it on screen.
    pub fn constraints(mut self, constraints: ConstraintAdjustment) -> Self {
        self.constraints = constraints;
        self
    }

    pub fn offset(mut self, x: i32, y: i32) -> Self {
        self.offset = (x, y);
        self
    }

    /// Take an explicit grab for the input event `serial` on `seat`, so a
    /// click elsewhere dismisses the popup.
    pub fn grab(mut self, seat: &'a WlSeat, serial: u32) -> Self {
        self.grab = Some((seat, serial));
        self
    }

    /// Create the popup and commit it without a buffer; a configure follows.
    pub fn build<D>(
        self,
        compositor: &WlCompositor,
        wm_base: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> Popup
    where
        D: XdgHandler
            + Dispatch<WlSurface, ()>
            + Dispatch<xdg_positioner::XdgPositioner, ()>
            + Dispatch<xdg_surface::XdgSurface, XdgData<D::Key>>
            + Dispatch<xdg_popup::XdgPopup, XdgData<D::Key>>,
    {
        let positioner = self.positioner(wm_base, queue);
        let surface = compositor.create_surface(queue, ());
        let data = XdgData::new(key);
        let role_data = data.share();
        let xdg = wm_base.get_xdg_surface(&surface, queue, data);

        let parent_xdg = match self.parent {
            Parent::Xdg(parent) => Some(parent),
            Parent::Layer(_) => None,
        };

        let popup = xdg.get_popup(parent_xdg, &positioner, queue, role_data);
        positioner.destroy();

        if let Parent::Layer(layer) = self.parent {
            layer.role().get_popup(&popup);
        }

        if let Some((seat, serial)) = self.grab {
            popup.grab(seat, serial);
        }

        surface.commit();

        Popup {
            surface,
            xdg,
            popup,
        }
    }

    fn positioner<D>(
        &self,
        wm_base: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<D>,
    ) -> xdg_positioner::XdgPositioner
    where
        D: Dispatch<xdg_positioner::XdgPositioner, ()> + 'static,
    {
        let positioner = wm_base.create_positioner(queue, ());
        let rect = self.anchor_rect;

        positioner.set_size(self.size.width as i32, self.size.height as i32);
        positioner.set_anchor_rect(
            rect.x,
            rect.y,
            rect.size.width as i32,
            rect.size.height as i32,
        );
        positioner.set_anchor(self.anchor);
        positioner.set_gravity(self.gravity);
        positioner.set_constraint_adjustment(self.constraints);
        positioner.set_offset(self.offset.0, self.offset.1);

        positioner
    }
}

/// An `xdg_popup`; destroyed on drop. Drop child popups first.
///
/// ```no_run
/// use shared_wlclient::xdg::{Anchor, Configure, ConstraintAdjustment, Gravity};
/// use shared_wlclient::{Popup, Size, Source, Window, XdgHandler};
///
/// #[derive(Clone, Copy)]
/// enum Key {
///     Main,
///     Menu,
/// }
///
/// struct App;
///
/// impl XdgHandler for App {
///     type Key = Key;
///
///     fn xdg_configure(&mut self, key: Key, configure: Configure) {}
///
///     fn xdg_close(&mut self, key: Key) {}
/// }
///
/// shared_wlclient::delegate_core!(App);
/// shared_wlclient::delegate_registry!(App);
/// shared_wlclient::delegate_xdg!(App);
///
/// # fn main() -> Result<(), shared_wlclient::Error> {
/// let (source, globals) = Source::<App>::connect()?;
/// let queue = source.handle();
/// let compositor = globals.bind(&queue, 4)?;
/// let wm_base = globals.bind(&queue, 3)?;
/// let window = Window::builder().build(&compositor, &wm_base, &queue, Key::Main);
///
/// // A 200x300 menu below a 40x20 button at (10, 0), flipped up when it does not fit.
/// let menu = Popup::builder(window.xdg_surface(), Size::new(200, 300))
///     .anchor_rect(10, 0, Size::new(40, 20))
///     .anchor(Anchor::Bottom)
///     .gravity(Gravity::Bottom)
///     .constraints(ConstraintAdjustment::FlipY | ConstraintAdjustment::SlideX)
///     .build(&compositor, &wm_base, &queue, Key::Menu);
/// # Ok(())
/// # }
/// ```
pub struct Popup {
    surface: WlSurface,
    xdg: xdg_surface::XdgSurface,
    popup: xdg_popup::XdgPopup,
}

impl Popup {
    /// A popup of `size` on an xdg window or popup.
    pub fn builder(parent: &xdg_surface::XdgSurface, size: Size) -> PopupBuilder<'_> {
        Self::with_parent(Parent::Xdg(parent), size)
    }

    /// A popup of `size` on a layer surface, such as a panel menu.
    pub fn builder_on_layer(parent: &LayerSurface, size: Size) -> PopupBuilder<'_> {
        Self::with_parent(Parent::Layer(parent), size)
    }

    fn with_parent(parent: Parent<'_>, size: Size) -> PopupBuilder<'_> {
        PopupBuilder {
            parent,
            size,
            anchor_rect: AnchorRect {
                x: 0,
                y: 0,
                size: Size::new(1, 1),
            },
            anchor: Anchor::None,
            gravity: Gravity::None,
            constraints: ConstraintAdjustment::empty(),
            offset: (0, 0),
            grab: None,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    /// Parent handle for nested popups.
    pub fn xdg_surface(&self) -> &xdg_surface::XdgSurface {
        &self.xdg
    }

    pub fn popup(&self) -> &xdg_popup::XdgPopup {
        &self.popup
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.popup.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

/// Positioners send no events.
impl<D> Dispatch<xdg_positioner::XdgPositioner, (), D> for Popup
where
    D: Dispatch<xdg_positioner::XdgPositioner, ()>,
{
    fn event(
        _: &mut D,
        _: &xdg_positioner::XdgPositioner,
        _: xdg_positioner::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

/// Popup placement, completed by the next surface configure.
impl<D> Dispatch<xdg_popup::XdgPopup, XdgData<D::Key>, D> for Popup
where
    D: Dispatch<xdg_popup::XdgPopup, XdgData<D::Key>> + XdgHandler,
{
    fn event(
        state: &mut D,
        _: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        data: &XdgData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            xdg_popup::Event::Configure {
                x,
                y,
                width,
                height,
            } => {
                let pending = &data.pending;
                pending.x.store(x, Ordering::Relaxed);
                pending.y.store(y, Ordering::Relaxed);
                pending.width.store(width.max(0) as u32, Ordering::Relaxed);
                pending
                    .height
                    .store(height.max(0) as u32, Ordering::Relaxed);
            }
            xdg_popup::Event::PopupDone => state.xdg_close(data.key),
            _ => (),
        }
    }
}
