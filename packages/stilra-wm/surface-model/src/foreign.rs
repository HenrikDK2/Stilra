//! The xdg-foreign exports and imports. Each imported reference owns its current child
//! relationships independently.
use std::hash::RandomState;
use wayland_protocols::xdg::foreign::zv2::server::{
    zxdg_exported_v2 as exported, zxdg_imported_v2 as imported,
};
use wayland_server::protocol::wl_surface;

pub struct Export {
    pub handle: String,
    pub object: exported::ZxdgExportedV2,
    pub surface: wl_surface::WlSurface,
}

pub struct Import {
    pub handle: String,
    pub object: imported::ZxdgImportedV2,
    pub children: Vec<wl_surface::WlSurface>,
}

/// Exported handles, imported references, and the parentings they still own.
#[derive(Default)]
pub struct Registry {
    pub keys: RandomState,
    pub count: u64,
    pub exports: Vec<Export>,
    pub imports: Vec<Import>,
}

impl Registry {
    pub fn is_empty(&self) -> bool {
        self.exports.is_empty() && self.imports.is_empty()
    }
}

impl Registry {
    /// A new foreign/native parent or role replaces the previous foreign owner.
    pub fn forget_child(&mut self, child: &wl_surface::WlSurface) {
        for import in &mut self.imports {
            import.children.retain(|owned| owned != child);
        }
    }
}
