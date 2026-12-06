use crate::{Result, State, content::Content, scale::ScaleTarget};
use stilra_app::{NamedView, PixelCanvas};
use stilra_ui::{Brush, Rect, Shapes, Widgets};
use stilra_wlclient::{LayerSurface, Size};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_callback::WlCallback, wl_shm::WlShm},
};

use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::Anchor,
};

pub(crate) const LAYER_KEY: u32 = u32::MAX;
const WIDTH: i32 = 248;
const ROW_HEIGHT: i32 = 56;
const ROW_GAP: i32 = 6;
const ROWS: usize = 3;

pub(crate) struct Toasts {
    shell: ZwlrLayerShellV1,
    pub(crate) view: Option<NamedView<ScaleTarget>>,
    canvas: PixelCanvas,
    shapes: Shapes,
    frost_region: stilra_app::FrostRegion,
    held: bool,
}

impl Toasts {
    pub(crate) fn new(shell: ZwlrLayerShellV1) -> Self {
        Self {
            shell,
            view: None,
            canvas: PixelCanvas::default(),
            shapes: Shapes::default(),
            frost_region: Default::default(),
            held: false,
        }
    }

    fn paint(
        &mut self,
        content: &mut Content,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        frost: &stilra_app::Frost,
    ) -> Result<()> {
        let Some(view) = &mut self.view else {
            return Ok(());
        };

        let logical = view.size();
        let scale = view.scale();
        let theme = &content.config.theme;
        let notifications = content.services.media.notifications();

        if content.measure && view.pending() && view.available() {
            view.surface().frame(queue, ToastFrame);
        }

        let surface = view.surface().clone();
        view.paint(shm, queue, |size, memory| {
            self.canvas.paint(size, memory, |pixels| {
                frost.paint(
                    (&mut self.frost_region, &surface, queue),
                    &mut self.shapes,
                    true,
                    |shapes| {
                        pixels.fill(0);
                        let area = Rect::new(0, 0, logical.width as i32, logical.height as i32);
                        Widgets::new(&mut content.text, theme, shapes).draw(
                            pixels,
                            area,
                            scale,
                            |brush| paint_notifications(brush, notifications),
                        );
                    },
                )
            });
        })?;
        Ok(())
    }
}

fn paint_notifications(brush: &mut Brush, notifications: &panel_media::Notifications) {
    for (index, item) in notifications.toasts().take(ROWS).enumerate() {
        let y = index as i32 * (ROW_HEIGHT + ROW_GAP);
        brush.notification(
            Rect::new(0, y, WIDTH, ROW_HEIGHT),
            &item.summary,
            &item.body,
        );
    }
}

struct ToastFrame;

impl Dispatch<WlCallback, ToastFrame> for State {
    fn event(
        _: &mut Self,
        _: &WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        _: &ToastFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("toast-frame-ready");
    }
}

impl State {
    pub(crate) fn sync_toasts(
        &mut self,
        content: &mut Content,
        queue: &QueueHandle<Self>,
    ) -> Result<()> {
        if self.toast.held != self.notifications_held {
            content.services.hold_toasts(self.notifications_held)?;
            self.toast.held = self.notifications_held;
        }

        if std::mem::take(&mut content.services.toast_dirty) {
            if content
                .services
                .media
                .notifications()
                .toasts()
                .next()
                .is_none()
            {
                self.toast.frost_region = Default::default();
                self.toast.view = None;
            } else if let Some(view) = &mut self.toast.view {
                view.invalidate();
            } else {
                let height = ROWS as i32 * (ROW_HEIGHT + ROW_GAP) - ROW_GAP;
                let role = LayerSurface::builder(Layer::Overlay)
                    .namespace("notifications")
                    .anchor(Anchor::Top | Anchor::Right)
                    .size(Size::new(WIDTH as u32, height as u32))
                    .margin(12, 12, 0, 0)
                    .input_passthrough()
                    .build(&self.compositor, &self.toast.shell, queue, LAYER_KEY);
                self.toast.view = Some(NamedView::new(
                    ScaleTarget::Toast,
                    role,
                    &self.scaling,
                    queue,
                ));
            }
        }

        self.toast.paint(content, &self.shm, queue, &self.frost)
    }
}
