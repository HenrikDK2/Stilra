//! Each imported reference owns its current child relationships independently.
use super::{exported, imported, wl_surface};
use std::hash::RandomState;

pub(super) struct Export {
    pub handle: String,
    pub object: exported::ZxdgExportedV2,
    pub surface: wl_surface::WlSurface,
}

pub(super) struct Import {
    pub handle: String,
    pub object: imported::ZxdgImportedV2,
    pub children: Vec<wl_surface::WlSurface>,
}

/// Exported handles, imported references, and the parentings they still own.
#[derive(Default)]
pub struct Registry {
    pub(super) keys: RandomState,
    pub(super) count: u64,
    pub(super) exports: Vec<Export>,
    pub(super) imports: Vec<Import>,
}

impl Registry {
    pub(crate) fn is_empty(&self) -> bool {
        self.exports.is_empty() && self.imports.is_empty()
    }
}

impl Registry {
    /// A new foreign/native parent or role replaces the previous foreign owner.
    pub(crate) fn forget_child(&mut self, child: &wl_surface::WlSurface) {
        for import in &mut self.imports {
            import.children.retain(|owned| owned != child);
        }
    }
}
