use crate::{
    Content, Result, Screen, State,
    buffer::Slot,
    paint::{Painter, Shapes},
    widgets::Rect,
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm, wl_surface::WlSurface},
};

use wayland_protocols::xdg::shell::client::{xdg_popup, xdg_positioner, xdg_surface, xdg_wm_base};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Workspace(usize),
    Status(Control),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Wifi,
    Ethernet,
    Vpn,
    Bluetooth,
    Volume,
    Brightness,
    Notifications,
    Battery,
    Media,
}

impl Control {
    pub fn description(self, services: &crate::services::Services) -> (&'static str, &str) {
        let system = &services.system;
        let media = &services.media;

        match self {
            Self::Wifi => (
                "Wi-Fi",
                if system
                    .network()
                    .is_some_and(|net| net.active_wifi().is_some())
                {
                    "Connected"
                } else {
                    "Disconnected"
                },
            ),
            Self::Ethernet => (
                "Ethernet",
                if system.network().and_then(|net| net.ethernet_connected) == Some(true) {
                    "Connected"
                } else {
                    "Disconnected"
                },
            ),
            Self::Vpn => (
                "VPN",
                system
                    .network()
                    .and_then(|net| net.vpns().find(|vpn| vpn.active.is_some()))
                    .map_or("Disconnected", |vpn| vpn.name),
            ),
            Self::Bluetooth => (
                "Bluetooth",
                if system.bluetooth().is_some_and(|adapter| adapter.powered) {
                    "On"
                } else {
                    "Off"
                },
            ),
            Self::Volume => (
                "Sound output",
                media
                    .audio()
                    .default_sink()
                    .map_or("", |sink| sink.label.as_str()),
            ),
            Self::Brightness => ("Brightness", "Backlight"),
            Self::Notifications => (
                "Notifications",
                media
                    .notifications()
                    .history()
                    .front()
                    .map_or("No notifications", |entry| entry.summary.as_str()),
            ),
            Self::Battery => (
                "Battery",
                if system.battery().is_some_and(|battery| battery.charging) {
                    "Charging"
                } else {
                    "Discharging"
                },
            ),
            Self::Media => (
                "Media",
                media
                    .players()
                    .active()
                    .map_or("", |player| player.title.as_str()),
            ),
        }
    }

    pub fn from_icon(icon: shared_raster::IconKind) -> Option<Self> {
        use shared_raster::IconKind::*;
        Some(match icon {
            Wifi(_) | WifiOff => Self::Wifi,
            Ethernet | EthernetOff => Self::Ethernet,
            Vpn => Self::Vpn,
            Bluetooth => Self::Bluetooth,
            VolumeMute | VolumeLow | VolumeHigh => Self::Volume,
            Brightness => Self::Brightness,
            Bell | DoNotDisturb => Self::Notifications,
            Battery { .. } => Self::Battery,
            Pause | Play => Self::Media,
            _ => return None,
        })
    }
}

/// One child role and its independently released pixel buffer.
pub struct Popup {
    id: u32,
    pub detail: Detail,
    pub surface: WlSurface,
    xdg: xdg_surface::XdgSurface,
    role: xdg_popup::XdgPopup,
    size: (i32, i32),
    configured: bool,
    pub dirty: bool,
    description: String,
    pages: Vec<usize>,
    next_page: Option<usize>,
    pub slot: Option<Slot>,
    pixels: Vec<u32>,
    shapes: Shapes,
}

impl Screen {
    pub fn update_popup(
        &mut self,
        id: u32,
        shell: &Option<xdg_wm_base::XdgWmBase>,
        compositor: &WlCompositor,
        queue: &QueueHandle<State>,
    ) {
        if self.inline_detail() {
            self.popup.take();
            return;
        }

        if self.popup.as_ref().map(|popup| popup.detail) == self.detail {
            return;
        }

        self.popup.take();
        let (Some(detail), Some(shell), Some(layer), Some(rail)) =
            (self.detail, shell, &self.role, &self.rail)
        else {
            return;
        };

        let (index, height) = match detail {
            Detail::Workspace(index) => (index, 136),
            Detail::Status(control) => {
                let index = rail.widgets.iter().position(|widget| {
                    matches!(widget.kind,
                    crate::widgets::Kind::Status(i) if Control::from_icon(i.icon) == Some(control))
                });
                let Some(index) = index else {
                    self.detail = None;
                    return;
                };

                (index, 104)
            }
        };

        let Some(widget) = rail.widgets.get(index) else {
            return;
        };

        let position = shell.create_positioner(queue, ());
        position.set_size(304, height);

        let anchor = if let (Some(origin), Detail::Status(control)) = (self.drawer, detail) {
            let layout = crate::drawer::Layout::new(self.logical.1 as i32, origin);
            let index = crate::drawer::CONTROLS
                .iter()
                .position(|item| *item == control)
                .unwrap();
            Rect::new(0, layout.controls[index].y, 412, layout.controls[index].h)
        } else {
            Rect::new(0, widget.rect.y, 72, widget.rect.h)
        };
        position.set_anchor_rect(anchor.x, anchor.y, anchor.w, anchor.h);
        position.set_anchor(xdg_positioner::Anchor::Right);
        position.set_gravity(xdg_positioner::Gravity::Right);
        position.set_offset(10, 0);
        position.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::SlideY
                | xdg_positioner::ConstraintAdjustment::ResizeX,
        );
        let surface = compositor.create_surface(queue, ());
        let xdg = shell.get_xdg_surface(&surface, queue, id);
        let role = xdg.get_popup(None, &position, queue, id);
        layer.get_popup(&role);
        position.destroy();
        surface.commit();
        self.popup = Some(Popup {
            id,
            surface,
            xdg,
            role,
            detail,
            size: (304, height),
            configured: false,
            dirty: true,
            description: String::new(),
            pages: vec![0],
            next_page: None,
            slot: None,
            pixels: Vec::new(),
            shapes: Shapes::default(),
        });
    }
}

impl Popup {
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }

    pub fn page(&mut self, forward: bool) {
        if self.detail != Detail::Status(Control::Media) {
            return;
        }

        if forward && let Some(offset) = self.next_page.take() {
            self.pages.push(offset);
            self.dirty = true;
        } else if !forward && self.pages.len() > 1 {
            self.pages.pop();
            self.dirty = true;
        }
    }

    pub fn update_status(&mut self, services: &crate::services::Services) {
        if let Detail::Status(control) = self.detail {
            let (_, description) = control.description(services);

            if self.description != description {
                self.description.clear();
                self.description.push_str(description);
                self.pages.truncate(1);
                self.dirty = true;
            }
        }
    }

    pub fn paint(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        data: crate::details::DetailData<'_>,
        scale: i32,
    ) -> Result<()> {
        if !self.configured || !self.dirty || self.slot.as_ref().is_some_and(|slot| slot.busy) {
            return Ok(());
        }

        let (width, height) = self.size;
        let buffer_width = (width * scale) as usize;
        let buffer_height = (height * scale) as usize;
        let len = buffer_width
            .checked_mul(buffer_height)
            .ok_or("popup too large")?;
        if self.pixels.len() != len {
            self.slot = Some(Slot::new(buffer_width, buffer_height, self.id, shm, queue)?);
            self.pixels.resize(len, 0);
        }

        let rect = Rect::new(0, 0, width, height);
        self.pixels.fill(0);
        let mut painter = Painter::new(
            &mut self.pixels,
            width,
            height,
            scale,
            rect,
            &mut self.shapes,
        );

        if self.detail == Detail::Status(Control::Media) {
            let offset = *self.pages.last().unwrap();
            self.next_page = painter.media_title(rect, content, offset);
        } else if !data.options.rows.is_empty() {
            painter.options(rect, data.options, content);
        } else {
            painter.detail(rect, self.detail, content, data.desktop);
        }

        let slot = self.slot.as_mut().unwrap();
        slot.memory.copy_pixels(0, &self.pixels);
        slot.busy = true;
        self.surface.set_buffer_scale(scale);
        self.surface.damage(0, 0, width, height);
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.commit();
        self.dirty = false;
        Ok(())
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.role.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

mod events;
