use super::*;

impl State {
    pub fn prepare(&mut self, obj: &WlSurface) -> Option<&mut Surface> {
        self.cleanup();
        self.model.reserve(self.surfaces.len());
        let surface = self.surface_mut(obj)?;
        surface.limits = Default::default();
        surface.pending_limits = Default::default();
        surface.initial_float = None;
        surface.anchor_buffer = (false, false);
        surface.resize_serial = None;
        surface.parent_id = None;
        surface.ever_floated = false;
        surface.prefer_size = false;
        surface.traced_map = false;
        surface.configured = None;
        surface.next_configure = None;
        surface.pixels = PixelStorage::default();
        surface.solid_rows = Vec::new();
        Some(surface)
    }
    pub fn cleanup(&mut self) {
        self.clipboard_cleanup();
        self.keyboards.retain(|k| k.object.is_alive());
        self.outputs.retain(Resource::is_alive);
        self.pointers.retain(Resource::is_alive);
        let mut changed = false;
        self.surfaces.retain_mut(|s| {
            if !s.obj.is_alive()
                || s.dead_sub()
                || s.popup.as_ref().is_some_and(|p| !p.role.is_alive())
                || s.top.as_ref().is_some_and(|o| !o.is_alive())
                || s.layer.as_ref().is_some_and(|o| !o.is_alive())
            {
                if s.mapped {
                    self.model.remove(s.id);
                    if let Some(r) = s.rect.take() {
                        self.dirty.add(r)
                    }
                    changed = true;
                    crate::input::release_window(
                        &mut self.keyboards,
                        s.id,
                        &mut self.serial,
                        self.mods,
                        self.focused.as_ref(),
                        &mut self.trace,
                    );
                    s.mapped = false;
                }
                s.configured = None;
                s.next_configure = None;
                s.image_w = 0;
                s.image_h = 0;
                s.pixels = PixelStorage::default();
                s.solid_rows = Vec::new();
                s.popup = None;
                s.sub = None;
                s.pass_combos.clear();
                s.app_id = None;
                s.title.clear();
                s.top = None;
                s.layer = None;
                s.stack = 0;
            }
            s.obj.is_alive()
        });
        if changed {
            self.arrange()
        }
    }
    pub fn pending_callbacks(&self) -> bool {
        self.surfaces
            .iter()
            .any(|s| s.rect.is_some() && s.committed_callbacks > 0)
    }
    pub fn callbacks(&mut self) {
        let now = (wm_sys::time::monotonic_ns() / 1_000_000) as u32;
        for s in &mut self.surfaces {
            if s.rect.is_some() {
                for cb in s
                    .callbacks
                    .drain(..std::mem::take(&mut s.committed_callbacks))
                {
                    cb.done(now)
                }
            }
        }
    }
}
