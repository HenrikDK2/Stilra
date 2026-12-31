//! Window surface state and Wayland role types for `stilra-files`.

use files_dialogs::{Layer, layout::Layout};
use files_view::{list::List, viewport::View};
use stilra_app::{
    CroppedSurface, DamageSurface, DesktopShell, ScrollView, ScrollViewport, Size,
    ui::{Damage, Rect, Shapes, Text, Widgets},
    wl::{self, Error},
};
use wl::cursor_shapes::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;

pub const DEFAULT_SIZE: Size = Size::new(1240, 780);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Main,
    Menu(u64),
    Properties(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FirstFrame {
    Unconfigured,
    Configured,
    Submitted,
    Presented,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    Suspended,
}

/// What a confirmation sheet is laid out and drawn with.
pub struct ConfirmationContent<'a> {
    pub layout: Layout,
    pub text: &'a mut Text,
    pub theme: &'a stilra_app::ui::Theme,
}

pub struct Window<D: 'static> {
    pub dialog_surface: Option<CroppedSurface>,
    pub dialog_shapes: Shapes,
    pub dialog_card: Option<Rect>,
    /// What the last paint drew of the open modals on the main surface: `Scrim` when their
    /// cards went to the glass layer.
    pub overlay_layer: Layer,
    pub activation: Option<wl::activation::Activation<D>>,
    pub cursor_shapes: Option<WpCursorShapeManagerV1>,
    pub frost: stilra_app::Frost,
    pub frost_region: stilra_app::FrostRegion,
    pub role: wl::Window,
    pub shell: DesktopShell<D>,
    pub target: DamageSurface,
    pub viewport: Option<ScrollViewport>,
    pub shapes: Shapes,
    pub first_frame: FirstFrame,
    pub awaiting_frame: bool,
    pub closed: bool,
    pub maximized: bool,
    pub visibility: Visibility,
}

/// Static Wayland dispatch bounds needed for painting surfaces on `Window<D>`.
pub trait WaylandPaint:
    stilra_app::wl::wayland_client::Dispatch<
        stilra_app::wl::wayland_client::protocol::wl_buffer::WlBuffer,
        std::sync::Arc<wl::BufferData>,
    > + stilra_app::wl::wayland_client::Dispatch<
        stilra_app::wl::wayland_client::protocol::wl_shm_pool::WlShmPool,
        (),
    > + stilra_app::wl::wayland_client::Dispatch<
        stilra_app::wl::wayland_client::protocol::wl_callback::WlCallback,
        wl::FrameTicket,
    > + stilra_app::wl::wayland_client::Dispatch<
        stilra_app::wl::wayland_client::protocol::wl_region::WlRegion,
        (),
    > + stilra_app::wl::wayland_client::Dispatch<
        wl::wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
        (),
    > + stilra_app::wl::wayland_client::Dispatch<
        wl::cursor_shapes::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        (),
    > + 'static
{
}

impl<T> WaylandPaint for T where
    T: stilra_app::wl::wayland_client::Dispatch<
            stilra_app::wl::wayland_client::protocol::wl_buffer::WlBuffer,
            std::sync::Arc<wl::BufferData>,
        > + stilra_app::wl::wayland_client::Dispatch<
            stilra_app::wl::wayland_client::protocol::wl_shm_pool::WlShmPool,
            (),
        > + stilra_app::wl::wayland_client::Dispatch<
            stilra_app::wl::wayland_client::protocol::wl_callback::WlCallback,
            wl::FrameTicket,
        > + stilra_app::wl::wayland_client::Dispatch<
            stilra_app::wl::wayland_client::protocol::wl_region::WlRegion,
            (),
        > + stilra_app::wl::wayland_client::Dispatch<
            wl::wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
            (),
        > + stilra_app::wl::wayland_client::Dispatch<
            wl::cursor_shapes::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
            (),
        > + 'static
{
}

impl<D: WaylandPaint> Window<D> {
    pub fn prepare_list_paint(
        &mut self,
        view: View<'_>,
        text: &mut Text,
        damage: &mut Damage,
        copy: bool,
    ) -> Result<bool, Error> {
        let (layout, list) = (view.layout, view.list);
        let viewport = self.paint_list_viewport(view, text, damage)?;

        if viewport && damage.is_empty() {
            damage.add(Rect::new(0, 0, 1, 1));
        } else if !viewport && copy {
            self.scroll_list(layout, list);
        }

        Ok(viewport)
    }

    fn scroll_list(&mut self, layout: Layout, list: &List) {
        let highlight = list
            .hovered
            .map(|index| layout.list.cell(index, list.scroll));
        self.target
            .scroll_region(layout.list.area(), list.scroll, highlight);
    }

    fn paint_list_viewport(
        &mut self,
        view: View<'_>,
        text: &mut Text,
        damage: &mut Damage,
    ) -> Result<bool, Error> {
        let Some(viewport) = &mut self.viewport else {
            return Ok(false);
        };

        let View {
            layout,
            list,
            theme,
            background,
            dates,
            cursor,
            settled,
            ..
        } = view;
        let scale = self.target.scale();
        let background = background.premultiplied_argb();
        let mut widgets = Widgets::new(text, theme, &mut self.shapes);
        viewport.paint(
            ScrollView {
                geometry: layout.list,
                count: list.entries.visible().len(),
                scroll: list.scroll,
                hovered: list.hovered,
                settled,
            },
            (&self.shell.shm, &self.shell.queue),
            damage,
            scale,
            |pixels, clip, geometry, position| {
                pixels.fill(background);
                widgets.draw(pixels, clip, scale, |brush| {
                    list.paint_at(
                        brush,
                        Layout {
                            list: geometry,
                            ..layout
                        },
                        ("", None),
                        (dates, None, None),
                        (position.0, position.1, cursor, None),
                    );
                });
            },
        )
    }

    pub fn paint_confirmations(
        &mut self,
        operations: &files_dialogs::Operations,
        content: ConfirmationContent<'_>,
        tint: &impl Fn(files_dialogs::Target) -> f32,
        overlay: files_dialogs::Overlay<'_>,
    ) -> Result<(bool, Layer), Error> {
        let ConfirmationContent {
            layout,
            text,
            theme,
        } = content;
        self.dialog_card = operations.dialog_card(layout, text);
        self.overlay_layer = Layer::All;

        let Some(surface) = &mut self.dialog_surface else {
            return Ok((false, Layer::All));
        };

        if let (None, Some(draw)) = (self.dialog_card, overlay) {
            let full = layout.full;
            let bounds = Rect::new(0, 0, full.right(), full.bottom());

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                draw,
            )? {
                self.overlay_layer = Layer::Scrim;
                return Ok((false, Layer::Scrim));
            }
        }

        if let Some(card) = self.dialog_card {
            let bounds = card;
            let area = Rect::new(0, 0, bounds.width, bounds.height);
            let local = area;

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                |brush| operations.paint_sheet_content(brush, local, tint),
            )? {
                return Ok((true, Layer::All));
            }
        }

        // PERF: P-files-dialog-free
        surface.free_memory();
        self.dialog_shapes.clear_masks();
        Ok((false, Layer::All))
    }
}
