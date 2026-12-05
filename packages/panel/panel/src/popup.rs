use crate::{
    Content, Result, Screen, State,
    scale::ScaleTarget,
    buffer::Slot,
    paint::{Painter, Shapes},
};

use crate::app_menu::AppMenu;
use stilra_ui::Rect;
use stilra_wlclient::{Scaling, Size, SurfaceScale};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm, wl_surface::WlSurface},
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
    /// Name and window count of the app tile at this rail widget index.
    AppTip(usize),
    /// Context menu of the app tile at this rail widget index.
    AppMenu(usize),
}

mod control;
pub use control::Control;

/// One child role and its independently released pixel buffer.
pub struct Popup {
    anchor: Rect,
    notch_y: i32,
    id: u32,
    pub detail: Detail,
    pub surface: WlSurface,
    scale: SurfaceScale,
    xdg: xdg_surface::XdgSurface,
    role: xdg_popup::XdgPopup,
    size: (i32, i32),
    /// Size asked of the compositor; a change of content size recreates the popup.
    requested: (i32, i32),
    configured: bool,
    pub dirty: bool,
    description: String,
    pages: Vec<usize>,
    next_page: Option<usize>,
    pub slot: Option<Slot>,
    pixels: Vec<u32>,
}

impl Screen {
    fn popup_anchor(&self, detail: Detail) -> Option<Rect> {
        let rail = self.rail.as_ref()?;

        if let (Some(_), Detail::Status(control)) = (self.drawer, detail)
            && let Some(index) = crate::drawer::CONTROLS
                .iter()
                .position(|item| *item == control)
        {
            let rect = self.drawer_layout().controls[index];
            return Some(Rect::new(0, rect.y, 412, rect.height));
        }

        let widget = match detail {
            Detail::Workspace(number) => rail
                .plan
                .numbers
                .iter()
                .position(|shown| *shown == number)
                .and_then(|index| rail.widgets.get(index)),
            Detail::Status(control) => rail.widgets.iter().find(|widget| {
                matches!(widget.kind,
                crate::widgets::Kind::Status(i) if Control::from_icon(i.icon) == Some(control))
            }),
            Detail::Calendar => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Clock)),
            Detail::AppTip(index) | Detail::AppMenu(index) => rail.widgets.get(index),
            Detail::Live => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Live(_))),
        }?;

        Some(Rect::new(0, widget.rect.y, 72, widget.rect.height))
    }

    pub fn update_popup(
        &mut self,
        id: u32,
        (shell, scaling): (&Option<xdg_wm_base::XdgWmBase>, &Scaling),
        compositor: &WlCompositor,
        queue: &QueueHandle<State>,
        live: &mut crate::live::Capture,
    ) {
        if self.inline_detail() {
            self.popup.take();
            return;
        }

        if !matches!(self.detail, Some(Detail::AppMenu(_))) {
            self.app_menu = None;
        }

        let anchor = self.detail.and_then(|detail| self.popup_anchor(detail));

        let (width, height) = match self.detail {
            Some(Detail::AppMenu(_)) => self.app_menu.as_ref().map_or((0, 0), AppMenu::size),
            Some(Detail::AppTip(_)) => self.tip.as_ref().map_or((0, 0), crate::app_tip::Tip::size),
            Some(Detail::Live) => (
                crate::live::popover::WIDTH + 12,
                live.popover().height.min(self.logical.1 as i32),
            ),
            Some(Detail::Workspace(_)) => (316, 136),
            Some(Detail::Calendar) => crate::calendar::SIZE,
            _ => (316, 104),
        };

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

        self.popup.take();
        let (Some(detail), Some(shell), Some(layer), Some(anchor)) =
            (self.detail, shell, &self.role, anchor)
        else {
            return;
        };

        let position = shell.create_positioner(queue, ());
        position.set_size(width, height);
        position.set_anchor_rect(anchor.x, anchor.y, anchor.width, anchor.height);
        position.set_anchor(xdg_positioner::Anchor::Right);
        position.set_gravity(xdg_positioner::Gravity::Right);

        let offset_y = if matches!(detail, Detail::Workspace(_)) {
            (24 + height / 2 - anchor.y - anchor.height / 2).max(0)
        } else {
            0
        };
        position.set_offset(-2, offset_y);
        position.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::SlideY
                | xdg_positioner::ConstraintAdjustment::ResizeX,
        );
        let surface = compositor.create_surface(queue, ());
        let scale = SurfaceScale::new(scaling, &surface, queue, ScaleTarget::Popup(id));
        scale.set_fallback(self.output_scale);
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
            notch_y: height / 2,
            id,
            surface,
            scale,
            xdg,
            role,
            detail,
            size: (width, height),
            requested: (width, height),
            configured: false,
            dirty: true,
            description: String::new(),
            pages: vec![0],
            next_page: None,
            slot: None,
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
        desktop: &crate::desktop::Desktop,
        live: &mut crate::live::Capture,
    ) -> Result<()> {
        let Some(popup) = &mut self.popup else {
            return Ok(());
        };

        self.calendar.today = content.clock.local_date;
        self.calendar.week_numbers = content.config.iso;

        let data = crate::details::DetailData {
            desktop,
            options: &self.options,
            menu: self.app_menu.as_ref(),
            tip: self.tip.as_ref(),
            calendar: &self.calendar,
            live,
        };

        popup.paint(
            shm,
            queue,
            content,
            data,
            &mut self.popup_shapes,
        )
    }
}

impl Popup {
    pub fn bounds(&self) -> Rect {
        let notch = self.size.0.min(12);
        Rect::new(notch, 0, self.size.0 - notch, self.size.1)
    }

    /// The surface scale changed: drop the buffer and repaint at the new size.
    pub fn rescale(&mut self) {
        self.slot = None;
        self.pixels.clear();
        self.dirty = true;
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
        shapes: &mut Shapes,
    ) -> Result<()> {

        if !self.configured || !self.dirty || self.slot.as_ref().is_some_and(|slot| slot.busy) {
            return Ok(());
        }

        let start = content.measure.then(std::time::Instant::now);
        let (width, height) = self.size;
        let scale = self.scale.scale();
        let buffer_width = scale.physical(width) as usize;
        let buffer_height = scale.physical(height) as usize;
        let len = buffer_width
            .checked_mul(buffer_height)
            .ok_or("popup too large")?;
        if self.pixels.len() != len {
            self.slot = Some(Slot::new(buffer_width, buffer_height, self.id, shm, queue)?);
            self.pixels.resize(len, 0);
        }

        let rect = Rect::new(0, 0, width, height);
        self.pixels.fill(0);
        let body = self.bounds();
        let mut painter = Painter::new(&mut self.pixels, width, height, scale, rect, shapes);

        painter.notch(body.x, self.notch_y, content.config.theme.popover);

        if self.detail == Detail::Live {
            let hover = data.live.pointer;
            let page = data.live.popover();
            let theme = &content.config.theme;
            painter.live_popover(&mut content.text, theme, body, page, &hover);
        } else if let (Detail::AppMenu(_), Some(menu)) = (self.detail, data.menu) {
            painter.app_menu(body, menu, content);
        } else if let (Detail::AppTip(_), Some(tip)) = (self.detail, data.tip) {
            painter.app_tip(body, tip, content);
        } else if self.detail == Detail::Calendar {
            painter.calendar_popup(content, data.calendar, body);
        } else if self.detail == Detail::Status(Control::Media) {
            let offset = *self.pages.last().unwrap();
            self.next_page = painter.media_title(body, content, offset);
        } else if !data.options.rows.is_empty() {
            painter.options(body, data.options, content);
        } else {
            painter.detail(body, self.detail, content, data.desktop);
        }

        let slot = self.slot.as_mut().unwrap();
        slot.memory.copy_pixels(0, &self.pixels);
        slot.busy = true;
        self.scale.place(&self.surface, Size::new(width as u32, height as u32));
        self.surface.damage(0, 0, width, height);
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.commit();
        self.dirty = false;

        if let Some(start) = start {
            eprintln!("popup-paint {}", start.elapsed().as_nanos());
        }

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
