//! `wm_panel_v1` events: layout sketches, urgency, the show request and capture state.

use super::*;
use std::collections::BTreeMap;
use std::{ffi::OsString, os::unix::ffi::OsStringExt};
use stilra_icons_pixels::PixelIcon;
use stilra_icons_themes::WindowIcon;

#[derive(Default)]
pub struct WindowIcons {
    windows: BTreeMap<u32, (String, WindowIcon)>,
    pub changed: bool,
}

impl WindowIcons {
    pub fn process_for_app(&self, app_id: &str) -> Option<u32> {
        self.windows
            .values()
            .find_map(|(id, icon)| (id == app_id && icon.pid != 0).then_some(icon.pid))
    }

    /// Processes that own the windows of `app_id`.
    pub fn processes<'a>(&'a self, app_id: &'a str) -> impl Iterator<Item = u32> + 'a {
        self.windows
            .values()
            .filter(move |(id, icon)| id == app_id && icon.pid != 0)
            .map(|(_, icon)| icon.pid)
    }

    fn apply(&mut self, event: panel::Event) -> Option<panel::Event> {
        match event {
            panel::Event::WindowIcon {
                window,
                app_id,
                pid,
                name,
            } => {
                self.windows.insert(
                    window,
                    (
                        app_id,
                        WindowIcon {
                            pid,
                            name,
                            pixels: None,
                        },
                    ),
                );
            }
            panel::Event::WindowIconPixels {
                window,
                side,
                pixels,
            } => {
                if let Some((_, icon)) = self.windows.get_mut(&window) {
                    icon.pixels = PixelIcon::read_argb(side, pixels.into());
                }
            }
            panel::Event::WindowIconRemoved { window } => {
                self.windows.remove(&window);
            }
            other => return Some(other),
        }

        self.changed = true;

        None
    }

    pub fn for_groups(
        &mut self,
        groups: &[stilra_desktop_entries::AppGroup],
    ) -> Option<HashMap<String, WindowIcon>> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }

        let mut sources = HashMap::new();

        for app in groups {
            let mut candidates = self.windows.values().filter(|(id, _)| app.ids.contains(id));
            let Some((_, first)) = candidates.next() else {
                continue;
            };

            let mut source = first.clone();

            for (_, candidate) in candidates {
                if source.pixels.is_none() {
                    source.pixels.clone_from(&candidate.pixels);
                }

                if source.name.is_empty() {
                    source.name.clone_from(&candidate.name);
                }

                if source.pid == 0 {
                    source.pid = candidate.pid;
                }
            }

            for id in app.ids.iter().filter(|id| **id != app.key) {
                sources.insert(id.clone(), source.clone());
            }

            sources.insert(app.key.clone(), source);
        }

        Some(sources)
    }
}

impl Desktop {
    pub fn finish_sketch(&mut self, mut on_workspace_dirty: impl FnMut(usize)) {
        let mut sketches = 0;
        let mut marks_changed = false;

        for (i, changed) in self.changed_sketch.iter_mut().enumerate() {
            if !std::mem::take(changed) {
                continue;
            }

            std::mem::swap(&mut self.pending_sketch[i], &mut self.sketch[i]);
            // Geometry and mode only affect the popup. Urgency also changes rail marks.
            sketches += 1;
            marks_changed |= self.pending_urgent[i] != self.urgent[i];
            std::mem::swap(&mut self.pending_urgent[i], &mut self.urgent[i]);
            on_workspace_dirty(i + 1);
        }

        self.changed |= marks_changed;
        self.modes = self.pending_modes;
        stilra_app::profiling::milestone(
            "panel-sketch",
            [sketches, marks_changed.into(), self.changed.into()],
        );
    }

    /// Handles desktop-owned `wm_panel_v1` events; returns `Some(event)` for host-owned events.
    pub fn handle_panel_event(&mut self, event: panel::Event) -> Option<panel::Event> {
        match event {
            panel::Event::LaunchStarted { id, app_id } => {
                self.launches.started(Some(id), app_id, None);
                None
            }
            panel::Event::LaunchAppImageStarted { id, app_id, path } => {
                let path = OsString::from_vec(path).into();
                self.launches.started(Some(id), app_id, Some(path));
                None
            }
            panel::Event::LaunchMapped { id } => {
                self.launches.matched(id);
                None
            }
            panel::Event::LaunchAppImageMapped { id, app_id } => {
                self.launches.matched_app_image(id, app_id);
                None
            }
            panel::Event::NotificationHold { .. } => None,
            panel::Event::KeyboardLayoutSwitchable { switchable } => {
                self.layout_switchable = switchable != 0;
                None
            }
            panel::Event::KeyboardLayout { name, .. } => {
                let next = name
                    .as_deref()
                    .filter(|_| self.layout_switchable)
                    .map(LayoutLabel::new);

                if self.layout != next {
                    self.layout = next;
                    self.updates.layout = true;
                }
                None
            }
            panel::Event::Workspace { workspace, mode } if (1..=10).contains(&workspace) => {
                let index = workspace as usize - 1;
                self.pending_workspace = index;
                self.pending_sketch[index].clear();
                self.pending_urgent[index].clear();
                self.changed_sketch[index] = true;
                self.pending_modes[workspace as usize - 1] =
                    mode == wayland_client::WEnum::Value(panel::Mode::Floating);
                None
            }
            panel::Event::Window {
                x,
                y,
                width,
                height,
                app_id,
                ..
            } => {
                self.last_app = app_id;
                self.pending_sketch[self.pending_workspace].push(stilra_ui::Rect::new(
                    x as i32,
                    y as i32,
                    width as i32,
                    height as i32,
                ));
                None
            }
            panel::Event::Urgent => {
                let app = std::mem::take(&mut self.last_app);
                self.pending_urgent[self.pending_workspace].push(app);
                None
            }
            event => match self.window_icons.apply(event) {
                Some(event) => Some(event),
                None => {
                    self.changed = true;
                    None
                }
            },
        }
    }
}

pub fn show_output<I: Iterator<Item = u32>>(
    candidates: [Option<u32>; 3],
    available: impl Fn() -> I,
) -> Option<u32> {
    candidates
        .into_iter()
        .flatten()
        .find(|id| available().any(|shown| shown == *id))
        .or_else(|| available().next())
}

#[test]
fn show_prefers_compositor_output_and_skips_stale_history() {
    let shown = || [1, 2, 3].into_iter();
    assert_eq!(show_output([Some(3), Some(2), Some(1)], shown), Some(3));
    assert_eq!(show_output([Some(7), Some(8), Some(2)], shown), Some(2));
    assert_eq!(show_output([None, None, None], shown), Some(1));
    assert_eq!(show_output([Some(1), None, None], std::iter::empty), None);
}
