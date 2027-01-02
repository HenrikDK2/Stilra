use crate::drag::DragState as _;
use crate::drag::float::DragFloatState as _;
use crate::handlers::shell::xdg_dialog::DialogState as _;
use crate::handlers::*;
use crate::render::effects::EffectsState as _;
use crate::state::Configure;
use crate::trace::Event;
use crate::user_data::Data;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::toplevel::ToplevelSurface as _;
use crate::window_management::window::{WindowState as _, WindowSurface as _};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use wm_shell_model::positioner::Positioner;
use wm_surface_model::roles::Opening;

pub(in crate::handlers) struct Toplevel {
    pub(super) surface: wl_surface::WlSurface,
    // Set while a decoration object exists for this toplevel.
    pub(super) decorated: AtomicBool,
    // Set once an xdg_dialog_v1 object was made for this toplevel.
    pub(super) dialog: AtomicBool,
}

impl crate::handlers::pending::BoundSurface<Data<()>> for Toplevel {
    #[inline]
    fn bound_surface(&self) -> Option<wayland_server::protocol::wl_surface::WlSurface> {
        Some(self.surface.clone())
    }
}

impl Toplevel {
    pub(in crate::handlers) fn new(surface: wl_surface::WlSurface) -> Self {
        Self {
            surface,
            decorated: AtomicBool::new(false),
            dialog: AtomicBool::new(false),
        }
    }
}

/// The data of objects made for a toplevel, such as its decoration and its dialog.
pub(in crate::handlers) struct OfToplevel(pub(in crate::handlers) xdg_toplevel::XdgToplevel);

impl std::ops::Deref for OfToplevel {
    type Target = xdg_toplevel::XdgToplevel;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl crate::handlers::pending::BoundSurface<Data<()>> for OfToplevel {
    #[inline]
    fn bound_surface(&self) -> Option<wl_surface::WlSurface> {
        toplevel_surface(&self.0)
    }
}

/// The surface of an object whose user data is an xdg_toplevel role.
pub(in crate::handlers) fn toplevel_surface<I: Resource>(
    object: &I,
) -> Option<wl_surface::WlSurface> {
    object.data::<Toplevel>().map(|role| role.surface.clone())
}

fn request_fullscreen(state: &mut State, index: usize, on: bool) {
    let bounds = state.bounds();
    let top = &mut state.surfaces[index];
    let id = top.id;
    state.trace.push(Event::Number(
        if on { "fullscreen" } else { "unfullscreen" },
        id.into(),
    ));

    if !top.mapped {
        top.window.opening = if on {
            Opening::Fullscreen
        } else {
            Opening::Windowed
        };

        if top.configures.sent.is_some() || top.configures.next.is_some() {
            top.queue_initial_toplevel_configure(&state.model, bounds, &state.style.apps);
        }

        return;
    }

    state.model.set_fullscreen(id, on);

    if on && state.model.current() != Some(id) {
        state.model.focus(id);
    }

    state.arrange();
    let top = &mut state.surfaces[index];
    // A client request needs a configure even when the effective state is unchanged.
    top.configures.sent = None;

    if top.rect.is_none() {
        top.configures.next = Some(Configure {
            w: 0,
            h: 0,
            active: false,
            fullscreen: false,
        });
    }
}

global!(xdg_wm_base::XdgWmBase);
requests!(
    xdg_wm_base::XdgWmBase,
    Data<()>,
    |_s, obj, req, _ud, init| {
        match req {
            xdg_wm_base::Request::GetXdgSurface { id, surface } => {
                if _s.surface_mut(&surface).is_some_and(|surface| {
                    surface.has_role() || surface.xdg.as_ref().is_some_and(Resource::is_alive)
                }) {
                    obj.post_error(xdg_wm_base::Error::Role, "surface already has a role");
                    return;
                }

                let role = init.init(id, Data(surface.clone()));

                if let Some(surf) = _s.surface_mut(&surface) {
                    surf.xdg = Some(role);
                } else {
                    role.post_error(0u32, "missing surface")
                }
            }
            xdg_wm_base::Request::CreatePositioner { id } => {
                init.init(id, Data(Mutex::new(Positioner::default())));
            }
            _ => {}
        }
    }
);
tracked_requests!(
    xdg_toplevel::XdgToplevel,
    Toplevel,
    |s, _obj, req, role, _init| {
        let surface = &role.surface;
        let Some(index) = s
            .surfaces
            .iter()
            .position(|w| w.obj == *surface && w.window.toplevel.as_ref() == Some(_obj))
        else {
            return;
        };
        let top = &mut s.surfaces[index];

        match req {
            xdg_toplevel::Request::SetAppId { app_id } => {
                let app_id = wm_core::text::clamp(&app_id).to_owned();
                top.window.pass_combos.clear();
                top.window.pass_combos.extend(
                    s.seat
                        .keys
                        .pass
                        .iter()
                        .filter(|r| r.matches(&app_id))
                        .map(|r| r.combo),
                );
                top.window.pass_combos.sort_unstable();
                top.window.pass_combos.dedup();

                if top.window.app_id.as_deref() != Some(&app_id) {
                    stilra_log::info!(
                        "client",
                        client = top.obj.client().map(|client| client.id()),
                        surface = top.id,
                        app_id = app_id,
                        "client set app ID"
                    );
                }

                top.window.app_id = Some(app_id);
                top.material.settings = s.style.effects.resolve(&s.style.apps, top.window());
                top.set_outline(s.style.outline);
                s.shell.foreign.changed();

                if top.mapped {
                    s.panel.dirty = true;
                    s.resolve_effects();
                }
            }
            xdg_toplevel::Request::SetParent { parent } => {
                s.shell.links.forget_child(surface);
                s.shell.foreign.changed();
                let child_id = s.surfaces[index].id;
                let parent = parent
                    .and_then(|p| {
                        s.surfaces
                            .iter()
                            .find(|w| w.window.toplevel.as_ref() == Some(&p))
                            .map(|w| w.id)
                    })
                    .filter(|&p| s.parent_allowed(child_id, p));
                let top = &mut s.surfaces[index];
                top.window.parent_id = parent;

                if parent.is_some()
                    && top.float_from_hint(&mut s.model, &s.style.apps, &mut s.trace)
                {
                    s.arrange_after_hint();
                }
            }
            xdg_toplevel::Request::SetMinSize { width, height } => {
                top.window.pending_limits.min = (width, height);
            }
            xdg_toplevel::Request::SetMaxSize { width, height } => {
                top.window.pending_limits.max = (width, height);
            }
            xdg_toplevel::Request::SetMinimized => {
                let id = top.id;
                s.set_minimized(id, true);
            }
            // Even unchanged or refused maximize requests require a configure.
            xdg_toplevel::Request::SetMaximized => {
                top.configures.resend = true;
                top.window.initial_float = Some(false);
                let id = top.id;
                s.set_floating(id, false, None);
            }
            xdg_toplevel::Request::UnsetMaximized => {
                top.configures.resend = true;
                top.window.initial_float = Some(true);
                let id = top.id;
                s.client_set_floating(id, true);
            }
            xdg_toplevel::Request::SetFullscreen { .. }
            | xdg_toplevel::Request::UnsetFullscreen => request_fullscreen(
                s,
                index,
                matches!(req, xdg_toplevel::Request::SetFullscreen { .. }),
            ),
            xdg_toplevel::Request::Move { serial, .. }
            | xdg_toplevel::Request::Resize { serial, .. } => {
                let id = top.id;

                if let Some((owner, button, press)) = s.seat.pressed_button
                    && owner == id
                    && press == serial
                {
                    s.start_interactive(
                        id,
                        button,
                        matches!(req, xdg_toplevel::Request::Resize { .. }),
                        false,
                    );
                }
            }
            xdg_toplevel::Request::SetTitle { title } if top.window.title != title => {
                top.window.title = wm_core::text::clamp(&title).to_owned();
                s.shell.foreign.changed();
            }
            _ => {}
        }
    }
);
