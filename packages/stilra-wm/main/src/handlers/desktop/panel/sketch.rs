use super::{Mode, WmPanelV1};
use crate::handlers::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Sketch {
    floating: bool,
    windows: Vec<Window>,
}

#[derive(Default)]
struct Window {
    rect: [u32; 4],
    app_id: String,
    focused: bool,
    urgent: bool,
}

impl Sketch {
    pub(super) fn send(&self, obj: &WmPanelV1, index: usize) {
        obj.workspace(
            index as u32 + 1,
            if self.floating {
                Mode::Floating
            } else {
                Mode::Tiling
            },
        );

        for w in &self.windows {
            let [x, y, width, height] = w.rect;
            // The generated event writer converts this String to a NUL-terminated CString.
            let mut app_id = String::with_capacity(w.app_id.len() + 1);
            app_id.push_str(&w.app_id);
            obj.window(x, y, width, height, app_id, w.focused.into());

            if w.urgent && obj.version() >= 3 {
                obj.urgent();
            }
        }
    }
}

fn normalized(pixel: i32, extent: i32) -> u32 {
    (i64::from(pixel.clamp(0, extent)) * 65535 / i64::from(extent.max(1))) as u32
}

impl State {
    /// Index in `State::surfaces` of each surface id, the first winning as `find` would.
    pub(super) fn surface_indices(&self) -> HashMap<u32, usize> {
        let mut surfaces = HashMap::with_capacity(self.surfaces.len());

        for (index, surface) in self.surfaces.iter().enumerate() {
            surfaces.entry(surface.id).or_insert(index);
        }

        surfaces
    }

    /// `surfaces` maps each surface id to its index in `State::surfaces`.
    pub(super) fn refresh_sketch(
        &mut self,
        workspace: usize,
        surfaces: &HashMap<u32, usize>,
    ) -> bool {
        let sketch = &mut self.panel.sketches[workspace];
        let floating = self.model.floating_mode(workspace);
        let mut changed = sketch.floating != floating;
        sketch.floating = floating;

        let mut count = 0;

        for (id, model_rect) in self.model.workspace_windows(workspace) {
            let Some(surface) = surfaces.get(&id).map(|&index| &self.surfaces[index]) else {
                continue;
            };

            let rect = surface.rect.unwrap_or(model_rect);
            let x = normalized(rect.x, self.w);
            let y = normalized(rect.y, self.h);
            let right = normalized(rect.x.saturating_add(rect.w), self.w);
            let bottom = normalized(rect.y.saturating_add(rect.h), self.h);
            let coordinates = [x, y, right - x, bottom - y];
            let focused = self.focused.as_ref() == Some(&surface.obj);
            let app_id = surface.window.app_id.as_deref().unwrap_or_default();

            if count == sketch.windows.len() {
                sketch.windows.push(Window::default());
                changed = true;
            }

            let window = &mut sketch.windows[count];
            let urgent = self.shell.activation.is_urgent(id);
            changed |=
                coordinates != window.rect || focused != window.focused || urgent != window.urgent;
            window.urgent = urgent;
            window.rect = coordinates;
            window.focused = focused;

            if app_id != window.app_id {
                app_id.clone_into(&mut window.app_id);
                changed = true;
            }

            count += 1;
        }

        changed |= count != sketch.windows.len();
        sketch.windows.truncate(count);

        changed
    }
}
