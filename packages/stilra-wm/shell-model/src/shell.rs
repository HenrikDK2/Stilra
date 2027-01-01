//! What desktop programs see of the windows, and the sandboxes that see less.

use crate::{activation::Activation, foreign_toplevel::Lists, listeners::Listeners};
use wm_surface_model::{foreign::Registry, icon::ToplevelIcons};

#[derive(Default)]
pub struct ShellState {
    pub foreign: Lists,
    pub links: Registry,
    pub activation: Activation,
    pub icons: ToplevelIcons,
    pub security: Listeners,
}
