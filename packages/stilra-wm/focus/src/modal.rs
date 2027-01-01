//! Which windows a modal dialog blocks, for the hit test and for focus.

use std::collections::HashSet;
use wm_state::{State, Surface, SurfaceIndex};
use wm_surface_model::roles::Dialog;

pub trait ModalState {
    /// Mapped modal dialogs with the window each one blocks.
    fn blocking_dialogs(&self) -> impl Iterator<Item = (u32, u32)>;

    /// What a pointer must pass over while a modal dialog is mapped; `None` without one.
    fn modal_blocks(&self) -> Option<ModalBlocks>;
}

impl ModalState for State {
    #[inline]
    fn blocking_dialogs(&self) -> impl Iterator<Item = (u32, u32)> {
        self.surfaces
            .iter()
            .filter(|s| s.window.dialog == Dialog::Modal && s.rect.is_some())
            .filter_map(|s| Some((s.window.parent_id?, s.id)))
    }

    #[inline]
    fn modal_blocks(&self) -> Option<ModalBlocks> {
        self.surfaces
            .iter()
            .any(|s| s.window.dialog == Dialog::Modal && s.mapped)
            .then(|| ModalBlocks {
                windows: self.blocking_dialogs().map(|(window, _)| window).collect(),
                parents: SurfaceIndex::build(&self.surfaces),
            })
    }
}

/// Windows blocked by a modal dialog, resolved once for a whole hit test.
pub struct ModalBlocks {
    windows: HashSet<u32>,
    parents: SurfaceIndex,
}

impl ModalBlocks {
    /// Whether pointer input must skip surface `index`: the window it, or the
    /// popup or subsurface chain it hangs from, belongs to has a modal child.
    #[inline]
    pub fn blocks(&self, surfaces: &[Surface], index: usize) -> bool {
        surfaces[self.parents.root(surfaces, index)]
            .focusable_window()
            .is_some_and(|window| self.windows.contains(&window))
    }
}
