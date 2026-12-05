use crate::wl::{
    Error, Globals, Popup, ScaleHandler, Scaling, Size, SurfaceScale, Window, XdgData, XdgHandler,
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

impl<D: 'static> DesktopShell<D> {
    pub fn bind(globals: &Globals, queue: QueueHandle<D>) -> Result<Self, Error>
    where
        D: Dispatch<WlCompositor, ()>
            + Dispatch<XdgWmBase, ()>
            + Dispatch<WlShm, ()>
            + Dispatch<WpFractionalScaleManagerV1, ()>
            + Dispatch<WpViewporter, ()>,
    {
        let compositor = globals.bind(&queue, 4)?;
        let wm_base = globals.bind(&queue, 1)?;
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
