#[cfg(feature = "ui")]
use crate::wl::wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;
use crate::wl::{
    Error, Globals, Popup, ScaleHandler, Scaling, Seat, SeatHandler, Size, SurfaceScale, Window, XdgData, XdgHandler,
    scale::ScaleData,
    wayland_client::{
        Dispatch, QueueHandle,
        protocol::{
            wl_compositor::WlCompositor, wl_seat::WlSeat, wl_shm::WlShm, wl_surface::WlSurface,
        },
    },
    wayland_protocols::wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::WpFractionalScaleV1,
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    xdg::{
        Anchor, ConstraintAdjustment, Gravity, PopupBuilder, WindowBuilder, XdgPopup,
        XdgPositioner, XdgSurface, XdgToplevel, XdgWmBase,
    },
};

/// Desktop protocols for scaled windows and popups on an app-owned queue.
///
/// ```ignore
/// let shell = DesktopShell::bind(&globals, source.handle())?;
/// let (window, scale) = shell.window(Window::builder().app_id("notes"), Role::Main);
/// let menu = shell.point_popup(&window, Size::new(220, 100), (40, 60), None);
/// let (menu, menu_scale) = shell.popup(menu, Role::Menu);
/// ```
pub struct DesktopShell<D> {
    pub compositor: WlCompositor,
    pub shm: WlShm,
    pub queue: QueueHandle<D>,
    wm_base: XdgWmBase,
    scaling: Scaling,
}

/// `xdg_wm_base` versions to bind. Version 6 makes the compositor tell windows they are
/// `suspended` (minimized or fully hidden) so they can stop drawing and sampling.
pub fn xdg_wm_base_versions() -> std::ops::RangeInclusive<u32> {
    // opt-switch: owner=lead since=2026-12-17 untested
    if stilra_sys::opt!("xdg-suspended-state") {
        stilra_sys::opt_active!("xdg-suspended-state");
        1..=6
    } else {
        1..=1
    }
}

impl<D: 'static> DesktopShell<D> {
    /// Bind the standard interactive seat before installing clipboard listeners.
    /// Requires seat v3 and caps negotiation at v8. Use [Seat::builder] for
    /// keyboard-only clients or different repeat and protocol requirements.
    pub fn bind_seat(globals: &Globals, queue: &QueueHandle<D>) -> Result<Seat<D::Key>, Error>
    where
        D: SeatHandler + Dispatch<WlSeat, ()>,
    {
        Seat::<D::Key>::builder()
            .pointer()
            .repeat()
            .bind_with_versions(globals, queue, 3..=8)
    }

    /// Bind optional background effects once on this shell's compositor and queue.
    /// The caller still owns each surface's regions and opaque fallback.
    #[cfg(feature = "ui")]
    pub fn frost(&self, globals: &Globals) -> crate::Frost
    where
        D: Dispatch<ExtBackgroundEffectManagerV1, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    {
        crate::Frost::bind(globals, &self.compositor, &self.queue)
    }

    pub fn bind(globals: &Globals, queue: QueueHandle<D>) -> Result<Self, Error>
    where
        D: Dispatch<WlCompositor, ()>
            + Dispatch<XdgWmBase, ()>
            + Dispatch<WlShm, ()>
            + Dispatch<WpFractionalScaleManagerV1, ()>
            + Dispatch<WpViewporter, ()>,
    {
        let compositor = globals.bind(&queue, 4)?;
        let wm_base = globals.bind_range(&queue, xdg_wm_base_versions())?;
        let shm = globals.bind(&queue, 1)?;
        let scaling = Scaling::bind(globals, &queue);

        Ok(Self {
            compositor,
            shm,
            queue,
            wm_base,
            scaling,
        })
    }

    pub fn window<K>(&self, builder: WindowBuilder<'_>, key: K) -> (Window, SurfaceScale)
    where
        K: Copy + Send + Sync + 'static,
        D: XdgHandler<Key = K>
            + ScaleHandler<Key = K>
            + Dispatch<WlSurface, ()>
            + Dispatch<XdgSurface, XdgData<K>>
            + Dispatch<XdgToplevel, XdgData<K>>
            + Dispatch<WpFractionalScaleV1, ScaleData<K>>
            + Dispatch<WpViewport, ()>,
    {
        let role = builder.build(&self.compositor, &self.wm_base, &self.queue, key);
        let scale = SurfaceScale::new(&self.scaling, role.surface(), &self.queue, key);

        (role, scale)
    }

    pub fn popup<K>(&self, builder: PopupBuilder<'_>, key: K) -> (Popup, SurfaceScale)
    where
        K: Copy + Send + Sync + 'static,
        D: XdgHandler<Key = K>
            + ScaleHandler<Key = K>
            + Dispatch<WlSurface, ()>
            + Dispatch<XdgPositioner, ()>
            + Dispatch<XdgSurface, XdgData<K>>
            + Dispatch<XdgPopup, XdgData<K>>
            + Dispatch<WpFractionalScaleV1, ScaleData<K>>
            + Dispatch<WpViewport, ()>,
    {
        let role = builder.build(&self.compositor, &self.wm_base, &self.queue, key);
        let scale = SurfaceScale::new(&self.scaling, role.surface(), &self.queue, key);

        (role, scale)
    }

    /// Place a menu below and to the right of a logical point, flipping vertically
    /// or sliding horizontally to fit. An absent seat or zero serial leaves it ungrabbed.
    pub fn point_popup<'a>(
        &self,
        parent: &'a Window,
        size: Size,
        at: (i32, i32),
        grab: Option<(&'a WlSeat, u32)>,
    ) -> PopupBuilder<'a> {
        let builder = Popup::builder(parent.xdg_surface(), size)
            .anchor_rect(at.0, at.1, Size::new(1, 1))
            .anchor(Anchor::BottomRight)
            .gravity(Gravity::BottomRight)
            .constraints(ConstraintAdjustment::FlipY | ConstraintAdjustment::SlideX);

        match grab {
            Some((seat, serial)) if serial != 0 => builder.grab(seat, serial),
            _ => builder,
        }
    }
}
