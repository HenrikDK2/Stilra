use super::{
    hit::{Hit, hit_test},
    host::Host,
    keys::Reply,
    session::State,
    surface::Kind,
    ui::input::Pointer,
};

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
                    stilra_app::pointer::shape(region.cursor(x, y))
                }),
            Kind::Color => Shape::Crosshair,
            Kind::Access => action_shape(
                self.access
                    .as_ref()
                    .is_some_and(|dialog| dialog.feedback.hovered().is_some()),
            ),
            Kind::Consent => action_shape(
                self.consent
                    .as_ref()
                    .is_some_and(|dialog| dialog.consent.pointer_over_action()),
            ),
            Kind::Bind => self.bind.as_mut().map_or(Shape::Default, |bind| {
                let (field, _) = bind.ui.search_field();

                if field.pointer_over(x, y) {
                    Shape::Text
                } else {
                    action_shape(bind.ui.pointer_over_action())
                }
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
            shape = match hit {
                _ if model.scrollbar_drag => Shape::NsResize,
                Some(Hit::Scrollbar) if !model.options_open => Shape::NsResize,
                Some(Hit::Filter) if !model.options_open => Shape::Text,
                Some(Hit::Primary) if !model.options_open => action_shape(model.can_share(catalog)),
                Some(Hit::Setting(_) | Hit::Option(_)) => Shape::Pointer,
                Some(
                    Hit::Tab(_)
                    | Hit::Card(_)
                    | Hit::Chip(_)
                    | Hit::Options
                    | Hit::Empty(_)
                    | Hit::RegionButton
                    | Hit::Cancel,
                ) if !model.options_open => Shape::Pointer,
                _ => Shape::Default,
            };

            Reply::None
        });

        shape
    }
}

fn action_shape(action: bool) -> Shape {
    if action {
        Shape::Pointer
    } else {
        Shape::Default
    }
}
