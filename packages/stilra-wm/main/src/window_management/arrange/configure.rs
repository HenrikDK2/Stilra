use crate::render::presentation::PresentationSurface as _;
use crate::state::Configure;
use crate::state::toplevel::ToplevelSurface as _;
use crate::state::*;
use wayland_protocols::xdg::shell::server::xdg_toplevel;
use wayland_server::Resource;
use wm_core::layout::Rect;

/// `xdg_toplevel` version that has the `suspended` state.
const SUSPENDED_SINCE: u32 = 6;

/// Arrange configure behaviour of the compositor.
pub trait ArrangeConfigureState {
    /// The generated xdg API consumes an owned state array. Serialize it once
    /// after dispatch, coalescing changes to the same toplevel within a batch.
    fn flush_configures(&mut self);
}

impl ArrangeConfigureState for State {
    fn flush_configures(&mut self) {
        let overview = self.render.anim.overview.visible();
        let any_capture = self.capture.has_window_capture();
        let any_anim_shows = self.render.anim.has_shown();

        // PERF: P-flush-configures — fast-skip visible quiet surfaces and non-toplevels
        // without calling `hide_feedback`, `captures_toplevel`, or `anim.shows`; hoist
        // `any_anim_shows` outside the loop.
        let mut discarded_feedback = false;

        for s in &mut self.surfaces {
            if s.rect.is_some() {
                if !s.configures.suspended && !s.configures.resend && s.configures.next.is_none() {
                    continue;
                }
            } else if s.hide_feedback(&mut self.trace) {
                discarded_feedback = true;
            }

            if s.window.toplevel.is_none() {
                continue;
            }

            if s.configures.suspended && s.configures.sent.is_none() {
                s.configures.suspended = false;
            }

            let suspended = s.should_suspend(overview)
                && !(any_capture && self.capture.captures_toplevel(s.id, s.map_generation))
                && !(any_anim_shows && self.render.anim.shows(s.id));
            let toggled = s.configures.resend || suspended != s.configures.suspended;
            if !toggled && s.configures.next.is_none() {
                continue;
            }

            s.configures.resend = false;

            let Some(cfg) = s
                .take_toplevel_configure(&self.model)
                .or_else(|| s.configures.sent.filter(|_| toggled))
            else {
                continue;
            };

            let Configure {
                w,
                h,
                active,
                fullscreen: full,
            } = cfg;

            if Some(cfg) == s.configures.sent && !toggled {
                continue;
            }

            let (Some(top), Some(xdg)) = (&s.window.toplevel, &s.xdg) else {
                continue;
            };

            let mut states = Vec::with_capacity(8);

            if suspended && top.version() >= SUSPENDED_SINCE {
                states.extend((xdg_toplevel::State::Suspended as u32).to_ne_bytes());
            }

            let mode = if full {
                xdg_toplevel::State::Fullscreen
            } else {
                xdg_toplevel::State::Maximized
            };

            // The visible stack excludes floats while hidden or minimized.
            let visible_float = self.model.floating(s.id);
            let floating = visible_float
                || (s.mapped && s.rect.is_none() && self.model.floating_anywhere(s.id));

            if full || (!s.window.prefer_size && !floating) {
                states.extend((mode as u32).to_ne_bytes());
            }

            if active {
                states.extend((xdg_toplevel::State::Activated as u32).to_ne_bytes())
            }

            let (logical_w, logical_h) = s.scale.size_to_logical((w, h));
            top.configure(logical_w, logical_h, states);
            self.serial = self.serial.wrapping_add(1);
            xdg.configure(self.serial);
            let size_changed = s.configures.sent.is_none_or(|old| (old.w, old.h) != (w, h));
            s.size.configured(size_changed, self.serial);

            if visible_float && !(toggled && Some(cfg) == s.configures.sent) {
                s.window.resize_serial = Some(self.serial);
            }

            s.configures.sent = Some(cfg);
            s.configures.suspended = suspended;
        }

        if discarded_feedback {
            self.pointer.motion.note_client_event();
        }
    }
}

/// Arrange configure behaviour of the surface.
pub(crate) trait ArrangeConfigureSurface {
    /// A mapped toplevel nothing shows: off every workspace or minimized, and not in an
    /// overview, a capture, a preview or a slide or swipe into view. Callbacks wait for it
    /// (`State::callbacks`), and `suspended` tells the client to stop drawing.
    fn should_suspend(&self, overview: bool) -> bool;
    fn queue_arranged_toplevel(&mut self, wanted: Rect, border: bool, full: bool);
    /// Tell a minimized toplevel that it is no longer active; its size stays.
    fn queue_minimized_toplevel(&mut self);
    /// Asks the client for a new image without changing anything it was told: a layer
    /// surface gets its size again now, a toplevel gets `flush_configures` to resend.
    /// Whether the surface has a role that can be asked.
    fn request_repaint(&mut self, serial: &mut u32) -> bool;
    fn configure_arranged_layer(&mut self, rect: Option<Rect>, serial: &mut u32);
}

impl ArrangeConfigureSurface for Surface {
    fn should_suspend(&self, overview: bool) -> bool {
        self.window.toplevel.is_some()
            && self.mapped
            && self.rect.is_none()
            && !self.captured
            && !overview
    }

    fn queue_arranged_toplevel(&mut self, wanted: Rect, border: bool, full: bool) {
        if self.window.toplevel.is_none() {
            return;
        }

        let content = if border {
            wanted.inset_by(self.border_width())
        } else {
            wanted
        };

        self.configures.next = Some(Configure {
            w: content.w.max(1),
            h: content.h.max(1),
            active: self.active,
            fullscreen: full,
        });
    }

    fn queue_minimized_toplevel(&mut self) {
        if self.window.toplevel.is_some()
            && let Some(last) = self.configures.next.or(self.configures.sent)
        {
            self.configures.next = Some(Configure {
                active: false,
                ..last
            });
        }
    }

    fn request_repaint(&mut self, serial: &mut u32) -> bool {
        match (&self.layer_shell.role, self.configures.sent) {
            (Some(role), Some(Configure { w, h, .. })) => {
                *serial = serial.wrapping_add(1);
                let (width, height) = self.scale.size_to_logical((w, h));
                role.configure(*serial, width as u32, height as u32);
            }
            (None, Some(_)) if self.window.toplevel.is_some() => self.configures.resend = true,
            _ => return false,
        }

        true
    }

    fn configure_arranged_layer(&mut self, rect: Option<Rect>, serial: &mut u32) {
        let (Some(role), Some(rect)) = (&self.layer_shell.role, rect) else {
            return;
        };

        let size = Configure {
            w: rect.w,
            h: rect.h,
            active: false,
            fullscreen: false,
        };

        if self.configures.sent != Some(size) {
            *serial = serial.wrapping_add(1);
            let (width, height) = self.scale.size_to_logical((rect.w, rect.h));
            role.configure(*serial, width as u32, height as u32);
            self.configures.sent = Some(size);
        }
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn flush_configures_skips_visible_quiet_surfaces_and_clears_hidden_timing() {
    let mut scene = crate::testing::scene::Scene::new(2);
    let visible = scene.surface(0, 1);
    let hidden = scene.surface(0, 2);
    scene.state.surfaces[visible].rect = Some(Rect::new(0, 0, 100, 100));
    scene.state.surfaces[hidden].rect = None;
    scene.state.surfaces[hidden].frames.timing.ready = true;
    scene.state.surfaces[hidden].frames.timing.submitted = true;
    let serial_before = scene.state.serial;

    scene.state.flush_configures();

    assert_eq!(scene.state.serial, serial_before);
    assert!(!scene.state.surfaces[hidden].frames.timing.ready);
    assert!(!scene.state.surfaces[hidden].frames.timing.submitted);
}
