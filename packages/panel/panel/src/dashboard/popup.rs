use crate::{
    Content, Result, Screen, State,
    paint::{Painter, Shapes},
    scale::ScaleTarget,
};

use stilra_ui::{Rect, Scale};
use stilra_wlclient::{BufferedSurface, Output, Scaling, Size, SurfaceDamage, SurfaceScale};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{
        wl_compositor::WlCompositor,
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};

use wayland_protocols::xdg::shell::client::{xdg_popup, xdg_positioner, xdg_surface, xdg_wm_base};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Workspace(usize),
    Status(Control),
    /// The month calendar anchored at the rail clock.
    Calendar,
    /// The Sharing popover of the LIVE chip.
    Live,
    /// Text tooltip of the rail widget at this index.
    AppTip(usize),
    /// Window previews of the app tile at this rail widget index.
    Previews(usize),
    /// Context menu of the app tile at this rail widget index.
    AppMenu(usize),
}

#[path = "popup/control.rs"]
mod control;
#[path = "popup/state.rs"]
mod state;
pub use control::Control;

/// One child role and its independently released pixel buffer.
pub struct Popup {
    anchor: Rect,
    pub detail: Detail,
    pub surface: WlSurface,
    xdg: xdg_surface::XdgSurface,
    role: xdg_popup::XdgPopup,
    size: (i32, i32),
    /// Size asked of the compositor; a change of content size recreates the popup.
    requested: (i32, i32),
    configured: bool,
    pub dirty: bool,
    target: BufferedSurface,
    frost_region: stilra_app::FrostRegion,
    pub media_page: usize,
    media_title: String,
    pixels: Vec<u32>,
}

impl Screen {
    fn popup_anchor(&self, detail: Detail) -> Option<Rect> {
        let rail = self.rail.as_ref()?;

        let widget = match detail {
            Detail::Workspace(number) => rail
                .plan
                .numbers
                .iter()
                .position(|shown| *shown == number)
                .and_then(|index| rail.widgets.get(index)),
            Detail::Status(Control::Media) => rail.widgets.iter().find(|widget| {
                matches!(widget.kind, crate::widgets::Kind::Status(indicator)
                    if Control::from_icon(indicator.icon) == Some(Control::Media))
            }),
            // All other status detail cards open inside the dashboard.
            Detail::Status(_) => None,
            Detail::Calendar => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Clock)),
            Detail::AppTip(index) | Detail::AppMenu(index) | Detail::Previews(index) => {
                rail.widgets.get(index)
            }
            Detail::Live => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Live(_))),
        }?;

        Some(Rect::new(
            0,
            widget.rect.y,
            crate::paint::RAIL_WIDTH,
            widget.rect.height,
        ))
    }

    pub fn update_popup(
        &mut self,
        output: &Output,
        shell: &Option<xdg_wm_base::XdgWmBase>,
        (compositor, scaling): (&WlCompositor, &Scaling),
        queue: &QueueHandle<State>,
        (live, text): (&mut crate::live::Capture, &mut stilra_ui::Text),
    ) {
        if !matches!(self.detail, Some(Detail::AppMenu(_))) {
            self.app_menu = None;
        }

        let anchor = self.detail.and_then(|detail| self.popup_anchor(detail));

        let (width, height) = self.popup_size(live, text);

        if width == 0 {
            self.popup.take();
            return;
        }

        if self
            .popup
            .as_ref()
            .map(|popup| (popup.detail, popup.anchor, popup.requested))
            == self
                .detail
                .zip(anchor)
                .map(|(detail, anchor)| (detail, anchor, (width, height)))
        {
            return;
        }

        let (Some(detail), Some(shell), Some(layer), Some(anchor)) =
            (self.detail, shell, &self.role, anchor)
        else {
            self.popup.take();
            return;
        };

        let position = shell.create_positioner(queue, ());
        position.set_size(width, height);
        position.set_anchor_rect(anchor.x, anchor.y, anchor.width, anchor.height);

        if matches!(detail, Detail::AppMenu(_)) {
            position.set_anchor(xdg_positioner::Anchor::TopRight);
            position.set_gravity(xdg_positioner::Gravity::BottomRight);
        } else {
            position.set_anchor(xdg_positioner::Anchor::Right);
            position.set_gravity(xdg_positioner::Gravity::Right);
        }

        let offset_y = if matches!(detail, Detail::Workspace(_)) {
            (24 + height / 2 - anchor.y - anchor.height / 2).max(0)
        } else {
            0
        };
        // Flush against the rail: the popup's left edge is the rail's right edge.
        position.set_offset(0, offset_y);
        position.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::SlideY
                | xdg_positioner::ConstraintAdjustment::ResizeX,
        );

        if self
            .app_menu
            .as_ref()
            .is_some_and(|menu| menu.tray.is_some())
            && let Some(popup) = self.popup.as_mut()
            && popup.detail == detail
            && popup.anchor == anchor
            && popup.role.version() >= 3
        {
            popup.role.reposition(&position, 0);
            popup.requested = (width, height);
            position.destroy();
            return;
        }

        self.popup.take();
        let surface = compositor.create_surface(queue, ());
        let id = output.id();
        let scale = SurfaceScale::new(scaling, &surface, queue, ScaleTarget::Popup(id));
        scale.set_fallback(Scale::from_integer(output.scale()));
        let xdg = shell.get_xdg_surface(&surface, queue, id);
        let role = xdg.get_popup(None, &position, queue, id);
        layer.get_popup(&role);

        if let Some((seat, serial)) = self.app_menu.as_ref().and_then(|menu| menu.grab.as_ref())
            && matches!(detail, Detail::AppMenu(_))
        {
            role.grab(seat, *serial);
        }

        position.destroy();
        surface.commit();
        self.popup = Some(Popup {
            anchor,
            surface,
            xdg,
            role,
            detail,
            size: (width, height),
            requested: (width, height),
            configured: false,
            dirty: true,
            frost_region: Default::default(),
            target: BufferedSurface::builder()
                .format(Format::Argb8888)
                .slots(1)
                .scale(scale)
                .build(),
            media_page: 0,
            media_title: String::new(),
            pixels: Vec::new(),
        });
    }
}

impl Screen {
    /// Paints the open popup, reusing the screen's retained shapes.
    pub fn paint_popup(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        (desktop, frost): (&crate::desktop::Desktop, &stilra_app::Frost),
        live: &mut crate::live::Capture,
    ) -> Result<()> {
        let Some(popup) = &mut self.popup else {
            return Ok(());
        };

        self.calendar.month.today = content.clock.local_date;
        self.calendar.week_numbers = content.config.iso;

        let data = crate::details::DetailData {
            desktop,
            menu: self.app_menu.as_ref(),
            tip: self.tip.as_ref(),
            previews: self.previews.as_ref(),
            calendar: &self.calendar,
            live,
        };

        popup.paint(shm, queue, content, data, (&mut self.popup_shapes, frost))
    }
}

impl Popup {
    pub fn paint(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        data: crate::details::DetailData<'_>,
        (shapes, frost): (&mut Shapes, &stilra_app::Frost),
    ) -> Result<()> {
        if self.detail == Detail::Status(Control::Media) {
            let (_, title) = Control::Media.description(&content.services);

            if self.media_title != title {
                self.media_title.clear();
                self.media_title.push_str(title);
                self.media_page = 0;
                self.dirty = true;
            }
        }

        if !self.configured || !self.dirty {
            return Ok(());
        }

        let (width, height) = self.size;
        let body = self.bounds();
        let scale = self.target.scale();
        let logical = Size::new(width as u32, height as u32);
        let Some(mut slot) = self.target.acquire(&self.surface, logical, shm, queue)? else {
            return Ok(());
        };

        let start = content.measure.then(std::time::Instant::now);
        let size = slot.size();
        self.pixels
            .resize(size.width as usize * size.height as usize, 0);
        self.pixels.fill(0);
        let rect = Rect::new(0, 0, width, height);
        frost.paint(
            (&mut self.frost_region, &self.surface, queue),
            shapes,
            true,
            |shapes| {
                let mut painter =
                    Painter::new(&mut self.pixels, width, height, scale, rect, shapes);

                if self.detail == Detail::Live {
                    let hover = data.live.pointer;
                    let page = data.live.popover();
                    let theme = &content.config.theme;
                    painter.live_popover(&mut content.text, theme, body, page, &hover);
                } else if let (Detail::AppMenu(_), Some(menu)) = (self.detail, data.menu) {
                    painter.app_menu(body, menu, content);
                } else if let (Detail::AppTip(_), Some(tip)) = (self.detail, data.tip) {
                    let mut brush = painter.brush(&mut content.text, &content.config.theme);
                    tip.widget().paint(&mut brush, body);
                } else if let (Detail::Previews(_), Some(previews)) = (self.detail, data.previews) {
                    let mut brush = painter.brush(&mut content.text, &content.config.theme);
                    previews.paint(&mut brush, &mut content.icons, body);
                } else if self.detail == Detail::Calendar {
                    painter.calendar_popup(content, data.calendar, body);
                } else if self.detail == Detail::Status(Control::Media) {
                    painter.media_title(body, content, &self.media_title, &mut self.media_page);
                } else {
                    painter.detail(body, self.detail, content, data.desktop);
                }
            },
        );
        slot.write_pixels(&self.pixels);
        self.surface.damage(0, 0, width, height);
        slot.present_with(SurfaceDamage::None, false, |surface| {
            if start.is_some() {
                // The reply tells flows the compositor presented this commit.
                surface.frame(queue, crate::protocol::PopupFrame);
            }
        });
        self.dirty = false;

        if let Some(start) = start {
            eprintln!("popup-paint {}", start.elapsed().as_nanos());
        }

        Ok(())
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.frost_region = Default::default();
        self.role.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

#[path = "popup/events.rs"]
mod events;
