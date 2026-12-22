use crate::{Content, Result, Screen, State, scale::ScaleTarget};

use stilra_ui::{Painter, Rect, Scale, Shapes};
use stilra_wlclient::{BufferedSurface, Output, Scaling, Size, SurfaceScale};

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
    ZeroTier,
    /// Text tooltip of the rail widget at this index.
    AppTip(usize),
    /// Window previews of the app tile at this rail widget index.
    Previews(usize),
    /// Context menu of the app tile at this rail widget index.
    AppMenu(usize),
}

#[path = "popup/clip.rs"]
mod clip;
#[path = "popup/control.rs"]
mod control;
#[path = "popup/paint.rs"]
mod paint;
#[path = "popup/shown.rs"]
mod shown;
#[path = "popup/state.rs"]
mod state;
pub use control::{Control, battery_glyph, battery_low, battery_power_name, battery_status};

/// One child role and its independently released pixel buffer.
pub struct Popup {
    anchor: Rect,
    pub detail: Detail,
    pub surface: WlSurface,
    xdg: xdg_surface::XdgSurface,
    role: xdg_popup::XdgPopup,
    size: (i32, i32),
    top: i32,
    /// Full size requested from the compositor, before any output constraints.
    requested: (i32, i32),
    configured: bool,
    pub dirty: bool,
    target: BufferedSurface,
    frost_region: stilra_app::FrostRegion,
    pixels: Vec<u32>,
    pub shown: shown::Shown,
    pointer_motion: stilra_app::pointer::Motion,
    motion: crate::drawer::Expand,
    /// Body height of a popup whose content height changes while it is open.
    fit: crate::drawer::Expand,
    closing: bool,
    clip: Option<clip::PanelClip>,
}

impl Screen {
    pub fn update_popup(
        &mut self,
        output: &Output,
        shell: &Option<xdg_wm_base::XdgWmBase>,
        (compositor, scaling, motion): (&WlCompositor, &Scaling, crate::config::DockMotion),
        queue: &QueueHandle<State>,
        (live, text): (&mut crate::live::Capture, &mut stilra_ui::Text),
    ) {
        if !matches!(self.detail, Some(Detail::AppMenu(_))) {
            self.app_menu = None;
        }

        let anchor = self.detail.and_then(|detail| self.popup_anchor(detail));

        if self.sync_popup_reveal(live) {
            return;
        }

        let (width, wanted) = self.popup_size(live, text);

        if width == 0 {
            self.drop_closed_popup();
            return;
        }

        // The surface holds the whole height change: it grows before the body does and
        // shrinks after, so the compositor never resizes it while the body is visible.
        let height = self
            .fit_popup(wanted, motion, std::time::Instant::now())
            .unwrap_or(wanted);

        if self.popup_unchanged(anchor, (width, height)) {
            return;
        }

        let (Some(detail), Some(shell), Some(layer), Some(anchor)) =
            (self.detail, shell, &self.role, anchor)
        else {
            self.popup.take();
            return;
        };

        let position = Self::positioner(shell, queue, detail, anchor, (width, height));

        if self.popup_resizes(detail)
            && let Some(popup) = &mut self.popup
            && popup.reposition(&position, detail, anchor, (width, height))
        {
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
            top: 0,
            requested: (width, height),
            configured: false,
            dirty: true,
            frost_region: Default::default(),
            target: BufferedSurface::builder()
                .format(Format::Argb8888)
                .slots(1)
                .scale(scale)
                .build(),
            pixels: Vec::new(),
            shown: Default::default(),
            pointer_motion: Default::default(),
            motion: Default::default(),
            fit: Popup::fitted(detail, height),
            closing: false,
            clip: matches!(detail, Detail::ZeroTier | Detail::Live)
                .then(|| clip::PanelClip::new(compositor, queue)),
        });
    }

    /// Whether an open popup of this kind changes size in place.
    fn popup_resizes(&self, detail: Detail) -> bool {
        matches!(detail, Detail::Live | Detail::ZeroTier | Detail::AppMenu(_))
            || self
                .app_menu
                .as_ref()
                .is_some_and(|menu| menu.tray.is_some() || menu.is_tray_settings())
    }
}

/// Asks for the next frame of the pointer feedback that this popup's content shows.
fn present_pointer(
    motion: &mut stilra_app::pointer::Motion,
    (detail, data): (Detail, &crate::details::DetailData<'_>),
    sample: u64,
    (surface, queue): (&WlSurface, &QueueHandle<State>),
) {
    match detail {
        Detail::Live => motion.present(&data.live.pointer, sample, surface, queue),
        Detail::Calendar => motion.present(&data.calendar.pointer, sample, surface, queue),
        Detail::Previews(_) => {
            if let Some(previews) = &data.previews {
                motion.present(&previews.feedback, sample, surface, queue);
            }
        }
        Detail::AppMenu(_) => {
            if let Some(menu) = &data.menu {
                let top = &menu.stack.top().feedback;
                let feedback = std::iter::once(top)
                    .chain(menu.stack.feedbacks())
                    .find(|feedback| feedback.moving(sample, |_| true))
                    .unwrap_or(top);
                motion.present(feedback, sample, surface, queue);
            }
        }
        _ => {}
    }
}

impl Popup {
    /// Moves or resizes the open popup in place. False when it needs a new surface.
    fn reposition(
        &mut self,
        position: &xdg_positioner::XdgPositioner,
        detail: Detail,
        anchor: Rect,
        size: (i32, i32),
    ) -> bool {
        if self.detail != detail || self.anchor != anchor || self.role.version() < 3 {
            return false;
        }

        self.role.reposition(position, 0);
        self.requested = size;
        self.configured = !matches!(detail, Detail::Live | Detail::ZeroTier) && self.configured;

        true
    }

    /// The body height of a popup that opens at its full surface `height`.
    fn fitted(detail: Detail, height: i32) -> crate::drawer::Expand {
        let shadow = if detail.reveals() {
            2 * crate::drawer::POPOVER_SHADOW
        } else {
            0
        };
        let mut fit = crate::drawer::Expand::default();
        fit.snap(0, height - shadow);
        fit
    }

    pub fn paint(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        mut data: crate::details::DetailData<'_>,
        (shapes, frost): (&mut Shapes, &stilra_app::Frost),
    ) -> Result<()> {
        if !self.repaint_due() {
            return Ok(());
        }

        let (width, height) = self.size;
        let mut body = self.bounds();
        let origin = self.origin_y();
        let scale = self.target.scale();
        let logical = Size::new(width as u32, height as u32);
        let Some(mut slot) = self.target.acquire(&self.surface, logical, shm, queue)? else {
            return Ok(());
        };

        Self::fit_body(
            &mut body,
            &mut self.clip,
            (&self.surface, self.size),
            (self.fit.height, self.detail),
            &data,
        );
        let moving = self.detail.reveals()
            && self.motion.reveal_step(
                !self.closing,
                std::time::Instant::now(),
                content.config.dock_motion,
            );

        let visible = self.motion.revealed(body, origin);
        let start = content.measure.then(std::time::Instant::now);
        let now = stilra_wlclient::monotonic_ns();
        let sample = content
            .config
            .dock_motion
            .pointer_sample(&self.pointer_motion, now);
        let size = slot.size();
        self.pixels
            .resize(size.width as usize * size.height as usize, 0);
        self.pixels.fill(0);
        frost.paint(
            (&mut self.frost_region, &self.surface, queue),
            shapes,
            true,
            |shapes| {
                let mut painter = Painter::new(&mut self.pixels, (width, height), scale, shapes);

                self.detail
                    .paint(&mut painter, content, &mut data, (visible, body), sample);
            },
        );
        slot.write_pixels(&self.pixels);
        let previews = matches!(self.detail, Detail::Previews(_));
        let damage = self.shown.damage(previews, size, &mut self.pixels);
        // The last Calendar frame requests one callback so teardown and clock tint
        // advance even when the compositor still owns the final buffer.
        let schedule = moving
            || self.fit.moving()
            || previews
            || self.closing
                && matches!(
                    self.detail,
                    Detail::Calendar | Detail::ZeroTier | Detail::AppTip(_)
                );
        slot.present_with(damage, schedule, |surface| {
            present_pointer(
                &mut self.pointer_motion,
                (self.detail, &data),
                sample,
                (surface, queue),
            );

            if start.is_some() {
                // The reply tells flows the compositor presented this commit.
                let preview = data
                    .previews
                    .filter(|_| matches!(self.detail, Detail::Previews(_)))
                    .map(|cards| (self.top, cards.hovering_image()));
                surface.frame(queue, crate::protocol::PopupFrame(preview));
            }
        });
        stilra_app::profiling::milestone("popup-painted", [0; 3]);
        self.dirty = false;

        if let Some(start) = start {
            eprintln!("popup-paint {}", start.elapsed().as_nanos());
        }

        Ok(())
    }
}

#[path = "popup/events.rs"]
mod events;
