use super::{
    hit::{hit_test, pointer_hit},
    host::Host,
    keys::Reply,
    session::State,
    surface::Kind,
    ui::input::Pointer,
};

use stilra_ui::interact::PointerHit;
use stilra_wlclient::{
    cursor_shapes::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    wayland_client::delegate_noop,
};

delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

impl Host {
    pub(super) fn update_pointer_cursor(&mut self, kind: Kind, pointer: Pointer) {
        let (x, y) = match pointer {
            Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => (x, y),
            _ => return,
        };

        let shape = match kind {
            Kind::Picker => self.picker_cursor(x, y),
            Kind::Region => self
                .active
                .as_ref()
                .and_then(|active| active.region.as_ref())
                .map_or(Shape::Default, |region| {
                    stilra_app::pointer::shape(region.pointer_hit(x, y))
                }),
            Kind::Color => stilra_app::pointer::shape(PointerHit::<()>::Crosshair),
            Kind::Access => self.access.as_ref().map_or(Shape::Default, |dialog| {
                stilra_app::pointer::shape(dialog.pointer_hit(x, y))
            }),
            Kind::Consent => self.consent.as_ref().map_or(Shape::Default, |dialog| {
                let size = dialog.surface.size();
                stilra_app::pointer::shape(dialog.consent.pointer_hit(
                    size.width as i32,
                    size.height as i32,
                    x,
                    y,
                ))
            }),
            Kind::Bind => self.bind.as_ref().map_or(Shape::Default, |bind| {
                let size = bind.surface.size();
                stilra_app::pointer::shape(bind.ui.pointer_hit(
                    size.width as i32,
                    size.height as i32,
                    x,
                    y,
                ))
            }),
        };

        if let Some(link) = &mut self.link
            && link.state.seat.pointer_focus() == Some(kind)
        {
            link.state.seat.set_pointer_cursor(
                link.state.globals.cursor_shapes.as_ref(),
                &link.queue.handle(),
                shape,
            );
        }
    }

    fn picker_cursor(&mut self, x: i32, y: i32) -> Shape {
        let mut shape = Shape::Default;

        self.with_picker(|model, catalog, layout, _| {
            let hit = hit_test(layout, model, catalog, x, y);
            let target = if !model.options_open
                && model.scrollbar_drag.is_none()
                && model.filter.pointer_dragging()
            {
                PointerHit::Text
            } else {
                pointer_hit(model, catalog, hit)
            };
            shape = stilra_app::pointer::shape(target);

            Reply::None
        });

        shape
    }
}
