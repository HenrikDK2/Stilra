//! `zxdg_exporter_v2` and `zxdg_importer_v2`: one client exports a toplevel
//! as a handle string, another imports it and parents its own toplevel to it
//! (file chooser portals over the app that asked for them).
//!
//! `set_parent_of` does what `xdg_toplevel.set_parent` does: the child floats
//! centered on the exported window. Destroying the imported object, or the
//! export, or the exported surface, ends the parenting.
use crate::handlers::shell::xdg_dialog::DialogState as _;
use crate::handlers::*;
use crate::state::access::AccessState as _;
use crate::state::arrange::ArrangeState as _;
use crate::state::window::WindowSurface as _;
use crate::user_data::Data;
use std::hash::BuildHasher;
use wayland_protocols::xdg::foreign::zv2::server::zxdg_exported_v2 as exported;
use wayland_protocols::xdg::foreign::zv2::server::zxdg_exporter_v2 as exporter;
use wayland_protocols::xdg::foreign::zv2::server::zxdg_imported_v2 as imported;
use wayland_protocols::xdg::foreign::zv2::server::zxdg_importer_v2 as importer;

use wm_surface_model::foreign::Export;
use wm_surface_model::foreign::Import;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, exporter::ZxdgExporterV2, _>(1, Data(()));
    display.create_global::<State, importer::ZxdgImporterV2, _>(1, Data(()));
}

global!(exporter::ZxdgExporterV2);
global!(importer::ZxdgImporterV2);

requests!(
    exporter::ZxdgExporterV2,
    Data<()>,
    |state, object, req, _data, init| {
        let exporter::Request::ExportToplevel { id, surface } = req else {
            return;
        };

        let is_toplevel = state
            .surface_mut(&surface)
            .is_some_and(|surface| surface.window.toplevel.is_some());

        if !is_toplevel {
            object.post_error(exporter::Error::InvalidSurface, "surface is not a toplevel");
            return;
        }

        let registry = &mut state.shell.links;
        registry.count += 1;
        let secret = registry.keys.hash_one((registry.count, surface.id()));
        let handle = format!("wm-fg-{secret:016x}-{}", registry.count);

        let object = init.init(id, Data(handle.clone()));
        object.handle(handle.clone());
        registry.exports.push(Export {
            handle,
            object,
            surface,
        });
    }
);

requests!(
    exported::ZxdgExportedV2,
    Data<String>,
    |state, _object, req, handle, _init| {
        if matches!(req, exported::Request::Destroy) {
            state.unexport(handle);
        }
    }
);

requests!(
    importer::ZxdgImporterV2,
    Data<()>,
    |state, _object, req, _data, init| {
        let importer::Request::ImportToplevel { id, handle } = req else {
            return;
        };

        let object = init.init(id, Data(handle.clone()));
        let exists = state.shell.links.exports.iter().any(|export| {
            export.handle == handle && export.object.is_alive() && export.surface.is_alive()
        });

        if exists {
            state.shell.links.imports.push(Import {
                handle,
                object,
                children: Vec::new(),
            });
        } else {
            object.destroyed();
        }
    }
);

requests!(
    imported::ZxdgImportedV2,
    Data<String>,
    |state, object, req, handle, _init| {
        match req {
            imported::Request::SetParentOf { surface } => {
                state.parent_to_export(object, handle, surface);
            }
            imported::Request::Destroy => state.unlink(object),
            _ => {}
        }
    }
);

pub(crate) trait ForeignLinkState {
    /// Invalidate dead handles before cleanup removes their surfaces.
    fn cleanup_foreign_links(&mut self);
}

impl ForeignLinkState for State {
    fn cleanup_foreign_links(&mut self) {
        while let Some(handle) = self.shell.links.exports.iter().find_map(|export| {
            (!export.object.is_alive() || !export.surface.is_alive()).then(|| export.handle.clone())
        }) {
            self.unexport(&handle);
        }

        let mut index = 0;
        while index < self.shell.links.imports.len() {
            let import = &mut self.shell.links.imports[index];
            if import.object.is_alive() {
                import.children.retain(Resource::is_alive);
                index += 1;
            } else {
                let import = self.shell.links.imports.remove(index);
                self.clear_foreign_children(import.children);
            }
        }
    }
}

trait ForeignLinkStateLocal {
    /// Parents `child` to the surface exported as `handle`, if it still exists.
    fn parent_to_export(
        &mut self,
        object: &imported::ZxdgImportedV2,
        handle: &str,
        child: wl_surface::WlSurface,
    );

    /// Ends every parenting still owned by `object`.
    fn unlink(&mut self, object: &imported::ZxdgImportedV2);

    /// Withdraws the export `handle`: imports go inert and children lose the parent.
    fn unexport(&mut self, handle: &str);

    fn clear_foreign_children(&mut self, children: Vec<wl_surface::WlSurface>);

    /// Sets the transient parent of window `id`; a new parent floats it.
    fn set_parent_id(&mut self, id: u32, parent: Option<u32>);
}

impl ForeignLinkStateLocal for State {
    fn parent_to_export(
        &mut self,
        object: &imported::ZxdgImportedV2,
        handle: &str,
        child: wl_surface::WlSurface,
    ) {
        let Some(index) = self
            .shell
            .links
            .imports
            .iter()
            .position(|import| import.object == *object)
        else {
            return;
        };

        let parent = self
            .shell
            .links
            .exports
            .iter()
            .find(|export| {
                export.handle == handle && export.object.is_alive() && export.surface.is_alive()
            })
            .map(|export| export.surface.clone());

        let ids = parent.and_then(|parent| {
            let parent = self.surfaces.iter().find(|s| s.obj == parent)?;
            let child = self
                .surfaces
                .iter()
                .find(|s| s.obj == child && s.window.toplevel.is_some())?;

            Some((parent.id, child.id))
        });

        let Some((parent_id, child_id)) = ids else {
            if !self
                .surfaces
                .iter()
                .any(|s| s.obj == child && s.window.toplevel.is_some())
            {
                object.post_error(imported::Error::InvalidSurface, "surface is not a toplevel");
            }

            return;
        };

        self.shell.links.forget_child(&child);
        self.shell.links.imports[index].children.push(child);
        self.set_parent_id(child_id, Some(parent_id));
    }

    fn unlink(&mut self, object: &imported::ZxdgImportedV2) {
        let Some(index) = self
            .shell
            .links
            .imports
            .iter()
            .position(|import| import.object == *object)
        else {
            return;
        };

        let import = self.shell.links.imports.remove(index);
        self.clear_foreign_children(import.children);
    }

    fn unexport(&mut self, handle: &str) {
        self.shell
            .links
            .exports
            .retain(|export| export.handle != handle);

        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shell.links.imports)
            .into_iter()
            .partition(|import| import.handle == handle);
        self.shell.links.imports = kept;

        for import in gone {
            if import.object.is_alive() {
                import.object.destroyed();
            }
            self.clear_foreign_children(import.children);
        }
    }

    fn clear_foreign_children(&mut self, children: Vec<wl_surface::WlSurface>) {
        for child in children {
            // perf-ok: children of one dead import, a handful, each also re-parented linearly.
            if let Some(id) = self
                .surfaces
                .iter()
                .find(|surface| surface.obj == child && child.is_alive())
                .map(|surface| surface.id)
            {
                self.set_parent_id(id, None);
            }
        }
    }

    fn set_parent_id(&mut self, id: u32, parent: Option<u32>) {
        if parent.is_some_and(|p| !self.parent_allowed(id, p)) {
            return;
        }

        let Some(surface) = self.surfaces.iter_mut().find(|s| s.id == id) else {
            return;
        };

        surface.window.parent_id = parent;
        self.shell.foreign.changed();

        if parent.is_some()
            && surface.float_from_hint(&mut self.model, &self.style.apps, &mut self.trace)
        {
            self.arrange_after_hint();
        }
    }
}

#[cfg(feature = "unit-tests")]
mod test_client;
#[cfg(feature = "unit-tests")]
mod tests;
