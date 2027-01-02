//! Running one commit: staged state and the buffer attach, and the window
//! placement a first buffer needs, the queue of deferred commits and subsurface trees.
//! The crate above supplies [`CommitHooks`].
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]

pub mod apply;
pub mod drain;
pub mod subsurfaces;
pub mod timing;
pub mod toplevel;
pub mod window;

use wm_state::State;

/// What a commit asks of the window manager above this crate; dispatched statically.
pub trait CommitHooks {
    /// The surface lost its buffer; `true` when the layout changed.
    fn unmap_surface(state: &mut State, index: usize) -> bool;
    /// A size hint moved a toplevel without changing what is mapped.
    fn arrange_after_hint(state: &mut State);
    /// The commit changed the layout; `mapped_layer` is the exclusivity of a newly mapped layer.
    fn arrange_after_commit(state: &mut State, mapped_layer: Option<bool>);
    /// A layer surface was mapped under the pointer.
    fn layer_pointer_mapped(state: &mut State, exclusive: bool);
}

#[cfg(test)]
mod tests;
