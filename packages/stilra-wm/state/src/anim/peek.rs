//! Levels of the dock-preview peek.

use super::Clock;
use crate::{Surface, SurfaceIndex};
use std::collections::{HashMap, HashSet};
use wm_core_api::layout::Rect;
use wm_view_model::animation_path::Visual;

pub use wm_effects::LIFT_MAX;

/// Opacity in percent of a window fully faded for a peek.
pub const FADED: f32 = 8.0;

pub struct Owner {
    pub id: u32,
    /// Windows currently covering the owner.
    pub covers: HashSet<u32>,
    pub from: f32,
    pub level: f32,
    pub to: f32,
    pub clock: Option<Clock>,
}

#[derive(Default)]
pub struct Peek {
    /// Lift order, lowest first.
    pub owners: Vec<Owner>,
    pub applied: HashMap<u32, (Option<Visual>, Visual)>,
    pub applied_scratch: HashMap<u32, (Option<Visual>, Visual)>,
    pub lifted: Vec<u32>,
    pub index: SurfaceIndex,
}

impl Peek {
    pub fn active(&self) -> bool {
        self.owners.iter().any(|owner| owner.clock.is_some())
    }

    /// A peek is held or still fading: shortcuts that present a client image 1:1 stay off.
    pub fn shown(&self) -> bool {
        !self.owners.is_empty() || !self.applied.is_empty() || !self.lifted.is_empty()
    }

    pub fn level(&self, id: u32) -> f32 {
        self.owners
            .iter()
            .find(|owner| owner.id == id)
            .map_or(0.0, |owner| owner.level)
    }

    /// How far the peeks fade `id`: 0 = untouched, 1 = fully faded.
    pub fn fade(&self, id: u32) -> f32 {
        self.owners
            .iter()
            .filter(|owner| owner.id != id && owner.covers.contains(&id))
            .map(|owner| owner.level)
            .fold(0.0, f32::max)
            * (1.0 - self.level(id))
    }

    pub fn covered(&self, id: u32) -> bool {
        self.owners
            .iter()
            .any(|owner| owner.id != id && owner.level > 0.0 && owner.covers.contains(&id))
    }
}

/// Where `surface` is drawn this frame.
pub fn drawn(surface: &Surface) -> Option<(Rect, Rect)> {
    surface
        .visual
        .map(|visual| (visual.tile, visual.visible()))
        .or(surface.rect.map(|rect| (rect, rect)))
}
