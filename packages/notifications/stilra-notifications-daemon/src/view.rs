use crate::{
    Result,
    config::Config,
    service::Service,
    toast::{Command, Stack},
};

use stilra_app::{Frost, FrostRegion, NamedView, PixelCanvas};
use stilra_panel_protocol::panel::wm_panel_v1::{self, WmPanelV1};
use stilra_ui::{
    Rect, Scale, Shapes, Text, TextEdit,
    interact::{Focus, Interact},
    widgets::Widgets,
};

use stilra_wlclient::{
    Globals, LayerHandler, LayerSurface, OutputHandler, Outputs, ScaleHandler, Scaling, Seat, Size,
    cursor_shapes::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    layer::{Anchor, KeyboardInteractivity, Layer, ZwlrLayerShellV1, ZwlrLayerSurfaceV1},
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm},
};

pub struct State {
    pub config: Option<Config>,
    pub changed: bool,
    pub privacy: bool,
    pub command: Option<Command>,
    pub seat: Seat<u32>,
    pub stack: Stack,
    pub pointer: Interact,
    pub focus: Focus,
    pub reply: Option<u32>,
    pub edit: TextEdit,
    pub pointer_inside: bool,
    pub view: Option<NamedView<u32>>,
    role: Option<ZwlrLayerSurfaceV1>,
    _panel: Option<WmPanelV1>,
    outputs: Outputs,
    compositor: WlCompositor,
    shm: WlShm,
    shell: ZwlrLayerShellV1,
    scaling: Scaling,
    frost: Frost,
    frost_region: FrostRegion,
    text: Text,
    shapes: Shapes,
    canvas: PixelCanvas,
    placement: Option<(u32, Anchor, i32, Size)>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    queue: QueueHandle<Self>,
}

delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

impl State {
    pub fn new(globals: &Globals, queue: &QueueHandle<Self>) -> Result<Self> {
        let compositor = globals.bind(queue, 6)?;
        let panel = globals.try_bind(queue, 7);

        Ok(Self {
            config: None,
            changed: true,
            privacy: false,
            command: None,
            seat: Seat::<u32>::builder()
                .pointer()
                .keyboard()
                .bind(globals, queue)
                .unwrap_or_default(),
            stack: Stack::default(),
            pointer: Interact::default(),
            focus: Focus::default(),
            reply: None,
            edit: TextEdit::default(),
            pointer_inside: false,
            view: None,
            role: None,
            _panel: panel,
            outputs: Outputs::new(globals, queue),
            frost: Frost::bind(globals, &compositor, queue),
            compositor,
            shm: globals.bind(queue, 1)?,
            shell: globals.bind(queue, 4)?,
            scaling: Scaling::bind(globals, queue),
            frost_region: FrostRegion::default(),
            text: Text::new("Inter", "monospace"),
            shapes: Shapes::default(),
            canvas: PixelCanvas::default(),
            placement: None,
            cursor_shapes: globals.try_bind(queue, 1),
            queue: queue.clone(),
        })
    }

    pub fn interacting(&self) -> bool {
        self.pointer_inside || self.seat.keyboard_focus().is_some()
    }

    /// Show the pointer cursor over toast buttons and the default cursor elsewhere.
    pub fn update_cursor(&mut self, target: Option<usize>) {
        let button = target
            .and_then(|index| self.stack.targets.get(index))
            .is_some_and(|target| target.label.is_some());
        let shape = if button {
            Shape::Pointer
        } else {
            Shape::Default
        };
        self.seat
            .set_pointer_cursor(self.cursor_shapes.as_ref(), &self.queue, shape);
    }

    pub fn repaint(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    fn hide(&mut self) {
        self.view = None;
        self.role = None;
        self.placement = None;
        self.pointer = Interact::default();
        self.focus = Focus::default();
        self.pointer_inside = false;
        self.reply = None;
        self.edit.clear();
        self.frost_region = FrostRegion::default();
        // Toasts are hidden most of the time: drop the paint buffer, card
        // layout and shape masks, then return the freed heap to the kernel.
        self.canvas = PixelCanvas::default();
        self.stack = Stack::default();
        self.shapes = Shapes::default();
        stilra_sys::memory::release_unused_heap();
    }

    pub fn update(&mut self, service: &Service, queue: &QueueHandle<Self>) -> Result<()> {
        let history = service.server.history();

        if service.config.backend.is_some() || history.toasts().next().is_none() {
            if self.view.is_some() {
                self.hide();
            }

            return Ok(());
        }

        if std::mem::take(&mut self.changed) {
            self.layout(service, queue);
            self.repaint();
        }

        let Some(view) = &mut self.view else {
            return Ok(());
        };

        let surface = view.surface().clone();
        let scale = view.scale();
        let size = view.size();
        view.paint(&self.shm, queue, |physical, buffer| {
            self.canvas.paint(physical, buffer, |pixels| {
                self.frost.paint(
                    (&mut self.frost_region, &surface, queue),
                    &mut self.shapes,
                    true,
                    |shapes| {
                        pixels.fill(0);
                        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
                        Widgets::new(&mut self.text, &service.config.theme, shapes).draw(
                            pixels,
                            area,
                            scale,
                            |brush| {
                                self.stack.paint(
                                    brush,
                                    history,
                                    &self.pointer,
                                    &self.focus,
                                    &self.edit,
                                );
                            },
                        );
                    },
                );
            });
        })?;

        Ok(())
    }

    fn layout(&mut self, service: &Service, queue: &QueueHandle<Self>) {
        let Some(output) = self.outputs.iter().next() else {
            return;
        };

        let physical = output.mode_size().unwrap_or((800, 600));
        let scale = output.scale().max(1);
        let bounds = (physical.0 / scale, physical.1 / scale);
        let config = &service.config;
        let stack = Stack::layout(
            config,
            service.server.history(),
            &mut self.text,
            bounds,
            self.reply,
        );

        if stack.height == 0 {
            self.hide();
            return;
        }

        for index in 0..self.stack.targets.len() {
            if self.stack.targets.get(index).map(|target| &target.command)
                != stack.targets.get(index).map(|target| &target.command)
            {
                self.pointer.forget(index);
                self.focus.forget(index);
            }
        }

        let size = Size::new(stack.width as u32, stack.height as u32);
        self.stack = stack;
        let request = (output.id(), config.anchor, config.margin, size);

        if self.placement == Some(request) {
            return;
        }

        let margin = config.margin;

        if let Some(role) = &self.role
            && self.placement.is_some_and(|(id, ..)| id == output.id())
        {
            role.set_anchor(config.anchor);
            role.set_margin(margin, margin, margin, margin);
            role.set_size(size.width, size.height);
            self.view.as_ref().unwrap().surface().commit();
        } else {
            let layer = LayerSurface::builder(Layer::Overlay)
                .namespace("notifications")
                .anchor(config.anchor)
                .output(output.wl_output())
                .size(size)
                .margin(margin, margin, margin, margin)
                .keyboard(KeyboardInteractivity::OnDemand)
                .build(&self.compositor, &self.shell, queue, output.id());
            self.role = Some(layer.role().clone());
            let mut view = NamedView::new(output.id(), layer, &self.scaling, queue);
            view.set_fallback(Scale::from_integer(scale));
            self.view = Some(view);
        }

        self.placement = Some(request);
    }
}

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_outputs!(State);
stilra_wlclient::delegate_layer!(State);
stilra_wlclient::delegate_scaling!(State);
stilra_app::delegate_frost!(State);

impl OutputHandler for State {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: u32) {
        self.changed = true;
    }

    fn output_removed(&mut self, id: u32) {
        if self.placement.is_some_and(|(output, ..)| output == id) {
            self.hide();
        }

        self.changed = true;
    }
}

impl LayerHandler for State {
    type Key = u32;
    fn layer_configure(&mut self, _: u32, size: Size) {
        if let Some(view) = &mut self.view {
            view.configure(size);
        }
    }

    fn layer_closed(&mut self, _: u32) {
        self.hide();
    }
}

impl ScaleHandler for State {
    type Key = u32;
    fn scale_changed(&mut self, _: u32, _: Scale) {
        self.repaint();
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WmPanelV1,
        event: wm_panel_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wm_panel_v1::Event::NotificationHold { held } = event {
            state.privacy = held != 0;
            state.changed = true;
        }
    }
}
