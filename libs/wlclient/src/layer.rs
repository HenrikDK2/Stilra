//! wlr-layer-shell surfaces: backgrounds, panels, overlays.

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_compositor::WlCompositor, wl_output::WlOutput, wl_region::WlRegion,
        wl_surface::WlSurface,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

pub use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use crate::Size;

/// User data of a layer surface role: the app's key for it. Named only by
/// `delegate_layer!`.
#[doc(hidden)]
pub struct LayerData<K>(K);

/// App side of layer surfaces.
///
/// `Key` tells the app's surfaces apart, for example an output id.
pub trait LayerHandler: Sized + 'static {
    type Key: Copy + Send + Sync + 'static;

    /// The compositor chose `size` in logical pixels; already acknowledged.
    /// The next commit must use it.
    fn layer_configure(&mut self, key: Self::Key, size: Size);

    /// The compositor closed the surface; drop it.
    fn layer_closed(&mut self, key: Self::Key);
}

/// Margins in logical pixels from the anchored edges.
#[derive(Clone, Copy)]
struct Margin {
    top: i32,
    right: i32,
    bottom: i32,
    left: i32,
}

/// Settings for a new layer surface; see [`LayerSurface`] for an example.
/// Defaults: no namespace, no anchor,
/// size chosen by the compositor, no exclusive zone, no keyboard, input
/// accepted, the compositor's choice of output.
pub struct LayerBuilder<'a> {
    layer: Layer,
    namespace: &'a str,
    output: Option<&'a WlOutput>,
    anchor: Anchor,
    size: Size,
    exclusive_zone: i32,
    /// Sent only when set.
    margin: Option<Margin>,
    keyboard: KeyboardInteractivity,
    input_passthrough: bool,
}

impl<'a> LayerBuilder<'a> {
    /// Name the compositor may match rules against.
    pub fn namespace(mut self, namespace: &'a str) -> Self {
        self.namespace = namespace;
        self
    }

    /// Place the surface on `output` instead of the compositor's choice.
    pub fn output(mut self, output: &'a WlOutput) -> Self {
        self.output = Some(output);
        self
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Requested logical size; zero on an axis stretches between its anchors.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Space reserved from other surfaces; -1 also ignores other zones.
    pub fn exclusive_zone(mut self, zone: i32) -> Self {
        self.exclusive_zone = zone;
        self
    }

    pub fn margin(mut self, top: i32, right: i32, bottom: i32, left: i32) -> Self {
        self.margin = Some(Margin {
            top,
            right,
            bottom,
            left,
        });
        self
    }

    pub fn keyboard(mut self, keyboard: KeyboardInteractivity) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// Let pointer and touch input fall through to surfaces below.
    pub fn input_passthrough(mut self) -> Self {
        self.input_passthrough = true;
        self
    }

    /// Create the surface and commit it without a buffer; a configure follows.
    pub fn build<D>(
        self,
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> LayerSurface
    where
        D: LayerHandler
            + Dispatch<WlSurface, ()>
            + Dispatch<WlRegion, ()>
            + Dispatch<ZwlrLayerSurfaceV1, LayerData<D::Key>>,
    {
        let surface = compositor.create_surface(queue, ());
        self.finish(compositor, shell, queue, key, surface)
    }

    /// Store the role key on the wl_surface as well, for keyed surface events.
    pub fn build_keyed<D>(
        self,
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> LayerSurface
    where
        D: LayerHandler
            + Dispatch<WlSurface, D::Key>
            + Dispatch<WlRegion, ()>
            + Dispatch<ZwlrLayerSurfaceV1, LayerData<D::Key>>,
    {
        let surface = compositor.create_surface(queue, key);
        self.finish(compositor, shell, queue, key, surface)
    }

    fn finish<D>(
        self,
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        queue: &QueueHandle<D>,
        key: D::Key,
        surface: WlSurface,
    ) -> LayerSurface
    where
        D: LayerHandler + Dispatch<WlRegion, ()> + Dispatch<ZwlrLayerSurfaceV1, LayerData<D::Key>>,
    {
        let role = shell.get_layer_surface(
            &surface,
            self.output,
            self.layer,
            self.namespace.into(),
            queue,
            LayerData(key),
        );
        role.set_size(self.size.width, self.size.height);
        role.set_anchor(self.anchor);
        role.set_exclusive_zone(self.exclusive_zone);

        if let Some(margin) = self.margin {
            role.set_margin(margin.top, margin.right, margin.bottom, margin.left);
        }

        role.set_keyboard_interactivity(self.keyboard);

        if self.input_passthrough {
            let empty = compositor.create_region(queue, ());
            surface.set_input_region(Some(&empty));
            empty.destroy();
        }

        surface.commit();

        LayerSurface { surface, role }
    }
}

/// A `wl_surface` with the layer-shell role; destroyed on drop.
///
/// ```no_run
/// use stilra_wlclient::layer::{Anchor, KeyboardInteractivity, Layer};
/// use stilra_wlclient::{LayerHandler, LayerSurface, Size, Source};
///
/// struct App;
///
/// impl LayerHandler for App {
///     type Key = u32;
///
///     fn layer_configure(&mut self, output: u32, size: Size) {}
///
///     fn layer_closed(&mut self, output: u32) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_layer!(App);
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (source, globals) = Source::<App>::connect()?;
/// let queue = source.handle();
/// let compositor = globals.bind(&queue, 4)?;
/// let shell = globals.bind(&queue, 4)?;
///
/// let panel = LayerSurface::builder(Layer::Top)
///     .namespace("panel")
///     .anchor(Anchor::Top | Anchor::Left | Anchor::Right)
///     .size(Size::new(0, 32))
///     .exclusive_zone(32)
///     .keyboard(KeyboardInteractivity::OnDemand)
///     .build(&compositor, &shell, &queue, 7);
/// # Ok(())
/// # }
/// ```
pub struct LayerSurface {
    surface: WlSurface,
    role: ZwlrLayerSurfaceV1,
}

impl LayerSurface {
    pub fn builder<'a>(layer: Layer) -> LayerBuilder<'a> {
        LayerBuilder {
            layer,
            namespace: "",
            output: None,
            anchor: Anchor::empty(),
            size: Size::default(),
            exclusive_zone: 0,
            margin: None,
            keyboard: KeyboardInteractivity::None,
            input_passthrough: false,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    pub fn role(&self) -> &ZwlrLayerSurfaceV1 {
        &self.role
    }
}

impl Drop for LayerSurface {
    fn drop(&mut self) {
        self.role.destroy();
        self.surface.destroy();
    }
}

/// The shell itself sends no events.
impl<D> Dispatch<ZwlrLayerShellV1, (), D> for LayerSurface
where
    D: Dispatch<ZwlrLayerShellV1, ()>,
{
    fn event(
        _: &mut D,
        _: &ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

/// Configure is acknowledged here before the app sees the size.
impl<D> Dispatch<ZwlrLayerSurfaceV1, LayerData<D::Key>, D> for LayerSurface
where
    D: Dispatch<ZwlrLayerSurfaceV1, LayerData<D::Key>> + LayerHandler,
{
    fn event(
        state: &mut D,
        role: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        data: &LayerData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                role.ack_configure(serial);
                state.layer_configure(data.0, Size::new(width, height));
            }
            zwlr_layer_surface_v1::Event::Closed => state.layer_closed(data.0),
            _ => (),
        }
    }
}
