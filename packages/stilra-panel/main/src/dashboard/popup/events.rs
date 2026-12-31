use super::Detail;
use crate::State;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_popup, xdg_positioner, xdg_surface, xdg_wm_base};

delegate_noop!(State: ignore xdg_positioner::XdgPositioner);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, u32> for State {
    fn event(
        state: &mut Self,
        surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event
            && let Some(popup) = state
                .screens
                .get_mut(*id)
                .and_then(|screen| screen.popup.as_mut())
            && popup.xdg == *surface
        {
            surface.ack_configure(serial);
            popup.configured = true;
        }
    }
}

impl Dispatch<xdg_popup::XdgPopup, u32> for State {
    fn event(
        state: &mut Self,
        role: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(screen) = state.screens.get_mut(*id) else {
            return;
        };

        let Some(popup) = &mut screen.popup else {
            return;
        };

        if popup.role != *role {
            return;
        }

        match event {
            xdg_popup::Event::Configure {
                y, width, height, ..
            } if width > 0 && height > 0 => {
                popup.size = (width, height);
                popup.top = y;
                popup.dirty = true;
            }
            xdg_popup::Event::PopupDone => {
                let detail = popup.detail;

                if matches!(detail, Detail::AppMenu(_)) {
                    screen.close_app_menu();
                } else if screen.detail == Some(detail) {
                    screen.detail = None;
                }

                if matches!(detail, Detail::Previews(_)) {
                    screen.previews = None;
                }

                screen.drop_closed_popup();
            }
            _ => {}
        }
    }
}
