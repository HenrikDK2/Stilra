//! Ends `xdg_foreign` parenting. Surface cleanup and the protocol requests both call it, and it
//! writes only `Surface` and shell records, so it sits beside its contract.
use crate::state::State;
use crate::state::contracts::ForeignLinkState;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface;

impl ForeignLinkState for State {
    #[inline]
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
            if let Some(surface) = self
                .surfaces
                .iter_mut()
                .find(|surface| surface.obj == child && child.is_alive())
            {
                // Clearing a parent needs no permission check, float hint or arrange.
                surface.window.parent_id = None;
                self.shell.foreign.changed();
            }
        }
    }
}
