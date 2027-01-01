use crate::commit::cursor_surface::CursorSurfaceSurfaceOps as _;
use crate::commit::subsurfaces::Subsurface;
use crate::commit::subsurfaces::SubsurfacesStateOps as _;
use crate::commit::subsurfaces::cache::SubsurfacesCacheStateOps as _;
use crate::handlers::*;
use crate::render::Damage;
use crate::state::NestingError;
use crate::state::access::AccessState as _;
use crate::state::check_nesting;
use crate::state::lifecycle::LifecycleState as _;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::state::window::WindowSurface as _;
use crate::user_data::Data;
use wl_surface::WlSurface;

#[cfg(feature = "unit-tests")]
mod depth_tests;
pub(crate) mod place;
#[cfg(feature = "unit-tests")]
mod place_tests;

global!(wl_subcompositor::WlSubcompositor);
requests!(
    wl_subcompositor::WlSubcompositor,
    Data<()>,
    |s, obj, req, _ud, init| {
        if let wl_subcompositor::Request::GetSubsurface {
            id,
            surface,
            parent,
        } = req
        {
            // Request-created objects use Resource::post_error on the sender.
            // DataInit::post_error only handles global binds.
            let role = init.init(id, Data(surface.clone()));

            let nesting = check_nesting(
                &s.surfaces,
                &surface,
                &parent,
                |w| &w.obj,
                |w| w.sub.as_ref().map(|sub| &sub.parent),
            );

            match nesting {
                Ok(()) => {}
                Err(NestingError::Cycle) => {
                    obj.post_error(wl_subcompositor::Error::BadParent, "cyclic subsurface");
                    return;
                }
                Err(NestingError::TooDeep) => {
                    obj.post_error(
                        wl_subcompositor::Error::BadParent,
                        "subsurface chain too deep",
                    );
                    return;
                }
            }

            if s.surface_mut(&surface)
                .is_some_and(|surface| surface.has_role())
            {
                obj.post_error(
                    wl_subcompositor::Error::BadSurface,
                    "surface already has a role",
                );
                return;
            }

            let damage = Damage::new(s.w, s.h);

            if let Some(index) = s.surfaces.iter().position(|w| w.obj == surface) {
                // New subsurfaces start above their parent and siblings, even
                // when the client created the child wl_surface first.
                let mut w = s.surfaces.remove(index);
                w.inherit_roleless_pixels();
                w.sub = Some(Box::new(Subsurface {
                    role,
                    parent,
                    sync: true,
                    offset: (0, 0),
                    next_offset: None,
                    place: None,
                    place_dirty: false,
                    cached: false,
                    scale: Default::default(),
                    opaque: None,
                    input_region: Default::default(),
                    buffer: Default::default(),
                    lease: None,
                    damage,
                    callbacks: 0,
                }));
                s.surfaces.push(w);
            }
        }
    }
);
tracked_requests!(
    wl_subsurface::WlSubsurface,
    Data<WlSurface>,
    |s, obj, req, surface, _init| {
        let Some(parent) = s
            .surfaces
            .iter()
            .find(|w| w.obj == surface.0)
            .and_then(|w| w.sub.as_ref())
            .filter(|sub| sub.role == *obj)
            .map(|sub| sub.parent.clone())
        else {
            return;
        };

        match req {
            wl_subsurface::Request::Destroy => s.destroy_subsurface(surface),
            wl_subsurface::Request::SetPosition { x, y } => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.next_offset = Some((x, y));
                }
            }
            wl_subsurface::Request::SetSync => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.sync = true;
                }
            }
            wl_subsurface::Request::SetDesync => {
                if let Some(sub) = s.surface_mut(surface).and_then(|w| w.sub.as_mut()) {
                    sub.sync = false;
                }

                if !s.synchronized(surface) {
                    s.commit_tree(surface, true);
                }
            }
            wl_subsurface::Request::PlaceAbove { sibling } => {
                place::stage_place(s, obj, surface, &parent, sibling, true);
            }
            wl_subsurface::Request::PlaceBelow { sibling } => {
                place::stage_place(s, obj, surface, &parent, sibling, false);
            }
            _ => {}
        }
    }
);
