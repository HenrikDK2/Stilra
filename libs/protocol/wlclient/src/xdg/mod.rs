//! xdg-shell windows and popups.

mod popup;

use std::sync::{
    Arc,
    atomic::{AtomicI32, AtomicU32, Ordering},
};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface},
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

pub use popup::{Popup, PopupBuilder};
pub use wayland_protocols::xdg::shell::client::{
    xdg_popup::XdgPopup,
    xdg_positioner::{Anchor, ConstraintAdjustment, Gravity, XdgPositioner},
    xdg_surface::XdgSurface,
    xdg_toplevel::{State, XdgToplevel},
    xdg_wm_base::XdgWmBase,
};

use crate::Size;

/// Bytes per entry of the toplevel configure state array.
const STATE_BYTES: usize = 4;

/// App side of xdg windows and popups.
///
/// `Key` tells the app's windows and popups apart.
pub trait XdgHandler: Sized + 'static {
    type Key: Copy + Send + Sync + 'static;

    /// A configure sequence finished and was acknowledged; the next commit
    /// must reflect it.
    fn xdg_configure(&mut self, key: Self::Key, configure: Configure);

    /// The user asked to close the window, or the compositor dismissed the popup.
    fn xdg_close(&mut self, key: Self::Key);
}

/// One complete configure of a window or popup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Configure {
    /// Logical size; empty on an axis the app may choose (windows only).
    pub size: Size,
    /// Popup position relative to its parent; zero for windows.
    pub x: i32,
    pub y: i32,
    /// Window states such as fullscreen; empty for popups.
    pub states: States,
}

/// Set of `xdg_toplevel` states from a configure.
///
/// ```text
/// use stilra_wlclient::xdg::{State, States};
///
/// assert!(!States::default().contains(State::Fullscreen));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct States(u32);

impl States {
    pub fn contains(self, state: State) -> bool {
        let bit = state as u32;

        bit < u32::BITS && self.0 & (1 << bit) != 0
    }

    /// Decode the protocol's array of 32-bit state values.
    fn from_wire(bytes: &[u8]) -> Self {
        let mut bits = 0;

        let (values, _) = bytes.as_chunks::<STATE_BYTES>();

        for chunk in values {
            let value = u32::from_ne_bytes(*chunk);

            if value < u32::BITS {
                bits |= 1 << value;
            }
        }

        Self(bits)
    }
}

/// Role configure values waiting for the `xdg_surface.configure` that completes them.
#[derive(Default)]
struct Pending {
    width: AtomicU32,
    height: AtomicU32,
    x: AtomicI32,
    y: AtomicI32,
    states: AtomicU32,
}

impl Pending {
    fn take(&self) -> Configure {
        Configure {
            size: Size::new(
                self.width.load(Ordering::Relaxed),
                self.height.load(Ordering::Relaxed),
            ),
            x: self.x.load(Ordering::Relaxed),
            y: self.y.load(Ordering::Relaxed),
            states: States(self.states.load(Ordering::Relaxed)),
        }
    }
}

/// User data of an xdg surface and its role: the app's key and the
/// configure in progress, allocated once per window or popup. Named only by
/// `delegate_xdg!`.
#[doc(hidden)]
pub struct XdgData<K> {
    key: K,
    pending: Arc<Pending>,
}

impl<K: Copy> XdgData<K> {
    fn new(key: K) -> Self {
        Self {
            key,
            pending: Arc::default(),
        }
    }

    fn share(&self) -> Self {
        Self {
            key: self.key,
            pending: self.pending.clone(),
        }
    }
}

/// Settings for a new window; see [`Window`] for an example.
/// Defaults: no title or app id, windowed.
#[derive(Default)]
pub struct WindowBuilder<'a> {
    title: Option<&'a str>,
    parent: Option<&'a Window>,
    app_id: Option<&'a str>,
    min_size: Option<Size>,
    max_size: Option<Size>,
    fullscreen: bool,
}

impl<'a> WindowBuilder<'a> {
    /// Ask the compositor to present this window above its parent.
    ///
    /// ```
    /// # use stilra_wlclient::Window;
    /// # fn dialog(parent: &Window) {
    /// let builder = Window::builder().title("Properties").parent(parent);
    /// # }
    /// ```
    pub fn parent(mut self, parent: &'a Window) -> Self {
        self.parent = Some(parent);
        self
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Desktop-file name the compositor groups and matches windows by.
    pub fn app_id(mut self, app_id: &'a str) -> Self {
        self.app_id = Some(app_id);
        self
    }

    pub fn min_size(mut self, size: Size) -> Self {
        self.min_size = Some(size);
        self
    }

    /// Request a fixed logical size by setting both size limits.
    pub fn fixed_size(mut self, size: Size) -> Self {
        self.min_size = Some(size);
        self.max_size = Some(size);

        self
    }

    /// Ask for fullscreen on the compositor's choice of output.
    pub fn fullscreen(mut self) -> Self {
        self.fullscreen = true;
        self
    }

    /// Create the window and commit it without a buffer; a configure follows.
    pub fn build<D>(
        self,
        compositor: &WlCompositor,
        wm_base: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> Window
    where
        D: XdgHandler
            + Dispatch<WlSurface, ()>
            + Dispatch<xdg_surface::XdgSurface, XdgData<D::Key>>
            + Dispatch<xdg_toplevel::XdgToplevel, XdgData<D::Key>>,
    {
        let surface = compositor.create_surface(queue, ());
        let data = XdgData::new(key);
        let role_data = data.share();
        let xdg = wm_base.get_xdg_surface(&surface, queue, data);
        let toplevel = xdg.get_toplevel(queue, role_data);

        if let Some(parent) = self.parent {
            toplevel.set_parent(Some(parent.toplevel()));
        }

        if let Some(app_id) = self.app_id {
            toplevel.set_app_id(app_id.into());
        }

        if let Some(title) = self.title {
            toplevel.set_title(title.into());
        }

        if let Some(size) = self.min_size {
            toplevel.set_min_size(size.width as i32, size.height as i32);
        }

        if let Some(size) = self.max_size {
            toplevel.set_max_size(size.width as i32, size.height as i32);
        }

        if self.fullscreen {
            toplevel.set_fullscreen(None);
        }

        surface.commit();

        Window {
            surface,
            xdg,
            toplevel,
        }
    }
}

/// An `xdg_toplevel` window; destroyed on drop.
///
/// ```no_run
/// use stilra_wlclient::xdg::{Configure, State};
/// use stilra_wlclient::{Source, Window, XdgHandler};
///
/// #[derive(Default)]
/// struct App {
///     configure: Option<Configure>,
///     closed: bool,
/// }
///
/// impl XdgHandler for App {
///     type Key = ();
///
///     fn xdg_configure(&mut self, _: (), configure: Configure) {
///         self.configure = Some(configure);
///     }
///
///     fn xdg_close(&mut self, _: ()) {
///         self.closed = true;
///     }
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_xdg!(App);
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (mut source, globals) = Source::<App>::connect()?;
/// let queue = source.handle();
/// let compositor = globals.bind(&queue, 4)?;
/// let wm_base = globals.bind(&queue, 1)?;
/// let window = Window::builder()
///     .app_id("org.example.App")
///     .title("Example")
///     .fullscreen()
///     .build(&compositor, &wm_base, &queue, ());
/// let mut app = App::default();
///
/// while app.configure.is_none() {
///     source.blocking_dispatch(&mut app)?;
/// }
///
/// let fullscreen = app.configure.unwrap().states.contains(State::Fullscreen);
/// # Ok(())
/// # }
/// ```
pub struct Window {
    surface: WlSurface,
    xdg: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
}

impl Window {
    pub fn builder<'a>() -> WindowBuilder<'a> {
        WindowBuilder::default()
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    /// Parent handle for popups.
    pub fn xdg_surface(&self) -> &xdg_surface::XdgSurface {
        &self.xdg
    }

    pub fn toplevel(&self) -> &xdg_toplevel::XdgToplevel {
        &self.toplevel
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.toplevel.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

/// Liveness pings are answered here.
impl<D> Dispatch<xdg_wm_base::XdgWmBase, (), D> for Window
where
    D: Dispatch<xdg_wm_base::XdgWmBase, ()>,
{
    fn event(
        _: &mut D,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

/// End of a configure sequence: acknowledge, then hand the app the result.
impl<D> Dispatch<xdg_surface::XdgSurface, XdgData<D::Key>, D> for Window
where
    D: Dispatch<xdg_surface::XdgSurface, XdgData<D::Key>> + XdgHandler,
{
    fn event(
        state: &mut D,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        data: &XdgData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.xdg_configure(data.key, data.pending.take());
        }
    }
}

/// Toplevel size and states, completed by the next surface configure.
impl<D> Dispatch<xdg_toplevel::XdgToplevel, XdgData<D::Key>, D> for Window
where
    D: Dispatch<xdg_toplevel::XdgToplevel, XdgData<D::Key>> + XdgHandler,
{
    fn event(
        state: &mut D,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        data: &XdgData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let pending = &data.pending;
                pending.width.store(width.max(0) as u32, Ordering::Relaxed);
                pending
                    .height
                    .store(height.max(0) as u32, Ordering::Relaxed);
                pending
                    .states
                    .store(States::from_wire(&states).0, Ordering::Relaxed);
            }
            xdg_toplevel::Event::Close => state.xdg_close(data.key),
            _ => (),
        }
    }
}
