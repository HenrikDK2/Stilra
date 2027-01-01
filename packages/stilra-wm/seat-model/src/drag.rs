//! The window drag in progress: what is dragged, by which button and where a tile would drop.
//! No `State`.

use crate::fixed_axis::FixedAxis;
use wm_core_api::floating::Grab;
use wm_desktop_model::focus::TileDrop;

#[derive(Clone, Copy)]
pub struct Drag {
    pub id: u32,
    pub button: u32,
    pub consumed: bool,
    pub resize: bool,
    pub geometry: Grab,
    pub edge: FixedAxis,
    pub placement: Placement,
}

#[derive(Clone, Copy)]
pub struct Placement {
    pub target: Option<TileDrop>,
    pub enabled: bool,
    pub key_held: bool,
}

impl Placement {
    #[must_use]
    pub fn new(key_held: bool) -> Self {
        Self {
            target: None,
            enabled: key_held,
            key_held,
        }
    }
}
