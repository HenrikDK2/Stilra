//! Window facts for the test control: listing, change detection and the settled predicate.

use super::stilra_test_control_v1::StilraTestControlV1;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::render::gpu::GpuModState as _;
use crate::render::white_ease::WhiteEaseState as _;
use crate::state::{State, Surface};
use wm_input::space::canvas_to_logical;

/// Mapped toplevels: the same filter the foreign-toplevel lists use.
fn listed(surface: &Surface) -> bool {
    surface.mapped
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some() && !surface.x.override_redirect)
}

/// One window as the protocol reports it, in logical pixels.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fact {
    pub id: u32,
    pub app_id: String,
    pub title: String,
    pub rect: [i32; 4],
    pub focused: bool,
}

fn facts(state: &State) -> Vec<Fact> {
    state
        .surfaces
        .iter()
        .filter(|surface| listed(surface))
        .map(|surface| {
            let rect = surface.rect.map_or([0; 4], |rect| {
                let logical =
                    |x, y| canvas_to_logical(&state.outputs, (f64::from(x), f64::from(y)));
                let (x0, y0) = logical(rect.x, rect.y);
                let (x1, y1) = logical(rect.x + rect.w, rect.y + rect.h);
                [
                    x0.round() as i32,
                    y0.round() as i32,
                    (x1 - x0).round() as i32,
                    (y1 - y0).round() as i32,
                ]
            });

            Fact {
                id: surface.id,
                app_id: surface.window.app_id.clone().unwrap_or_default(),
                title: surface.window.title.clone(),
                rect,
                focused: state.focused.as_ref() == Some(&surface.obj),
            }
        })
        .collect()
}

pub fn find(state: &State, id: u32) -> Option<&Surface> {
    state
        .surfaces
        .iter()
        .find(|surface| surface.id == id && listed(surface))
}

pub fn send(state: &State, object: &StilraTestControlV1, generation: u32) {
    for fact in facts(state) {
        let [x, y, width, height] = fact.rect;
        object.window(
            fact.id,
            fact.app_id,
            fact.title,
            x,
            y,
            width,
            height,
            fact.focused.into(),
        );
    }

    object.windows_done(generation);
}

/// The last reported window facts and a generation that counts their changes.
#[derive(Default)]
pub struct Watch {
    last: Vec<Fact>,
    generation: u32,
}

impl Watch {
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// The new generation when the facts differ from the last pass.
    pub fn changed(&mut self, state: &State) -> Option<u32> {
        let now = facts(state);

        if now == self.last {
            return None;
        }

        self.last = now;
        self.generation = self.generation.wrapping_add(1);

        Some(self.generation)
    }
}

/// Nothing animating, fading, drawing or awaiting the GPU: the frame recorder's settled check.
pub fn settled(state: &State) -> bool {
    !state.render.anim.active()
        && !state.render.night.fading()
        && !state.white_ease_active()
        && !state.session.idle.veil.fading()
        && !state.gpu_busy()
        && !state.lease_import_pending()
        && state.dirty.is_empty()
}
