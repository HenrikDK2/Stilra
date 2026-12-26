//! `wm_panel_v1` events: layout sketches, urgency, the show request and capture state.

use super::*;
use std::collections::BTreeMap;
use std::{ffi::OsString, os::unix::ffi::OsStringExt};
use stilra_icons::{PixelIcon, WindowIcon};

#[derive(Default)]
pub(crate) struct WindowIcons {
    windows: BTreeMap<u32, (String, WindowIcon)>,
    pub(crate) changed: bool,
}

impl WindowIcons {
    pub(crate) fn process_for_app(&self, app_id: &str) -> Option<u32> {
        self.windows
            .values()
            .find_map(|(id, icon)| (id == app_id && icon.pid != 0).then_some(icon.pid))
    }

    /// Processes that own the windows of `app_id`.
    pub(crate) fn processes<'a>(&'a self, app_id: &'a str) -> impl Iterator<Item = u32> + 'a {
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

    pub(crate) fn for_groups(
        &mut self,
        groups: &[stilra_desktop::AppGroup],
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

impl State {
    fn finish_sketch(&mut self) {
        let desktop = &mut self.desktop;
        let mut sketches = 0;
        let mut marks_changed = false;

        for (i, changed) in desktop.changed_sketch.iter_mut().enumerate() {
            if !std::mem::take(changed) {
                continue;
            }

            std::mem::swap(&mut desktop.pending_sketch[i], &mut desktop.sketch[i]);
            // Geometry and mode only affect the popup. Urgency also changes rail marks.
            sketches += 1;
            marks_changed |= desktop.pending_urgent[i] != desktop.urgent[i];
            std::mem::swap(&mut desktop.pending_urgent[i], &mut desktop.urgent[i]);

            for (_, screen) in self.screens.iter_mut() {
                if let Some(popup) = &mut screen.popup
                    && popup.detail == crate::dashboard::popup::Detail::Workspace(i + 1)
                {
                    popup.dirty = true;
                }
            }
        }

        desktop.changed |= marks_changed;
        desktop.modes = desktop.pending_modes;
        stilra_app::profiling::milestone(
            "panel-sketch",
            [sketches, marks_changed.into(), desktop.changed.into()],
        );
    }

    fn show_panel(&mut self, origin: panel::Origin) {
        let focused = self
            .screens
            .outputs()
            .iter()
            .find(|output| !self.focused_output.is_empty() && output.name() == self.focused_output)
            .map(|output| output.id());
        let output = show_output(
            [
                focused,
                self.seat.keyboard_focus().map(|key| key.output),
                self.seat.pointer_focus().map(|key| key.output),
            ],
            || self.screens.iter().map(|(id, _)| id),
        );

        if let Some(screen) = output.and_then(|id| self.screens.get_mut(id)) {
            screen.show(origin);
        }
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        object: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        stilra_app::profiling::wire_milestone("panel-event", || {
            let category = match event {
                panel::Event::Workspace { .. } => 1,
                panel::Event::Window { .. } => 2,
                panel::Event::Urgent => 3,
                panel::Event::Done => 4,
                panel::Event::NotificationHold { .. } => 5,
                _ => 6,
            };
            [category, 0, 0, 0]
        });
        match event {
            panel::Event::LaunchStarted { id, app_id } => {
                state.desktop.launches.started(Some(id), app_id, None)
            }
            panel::Event::LaunchAppImageStarted { id, app_id, path } => {
                let path = OsString::from_vec(path).into();
                state.desktop.launches.started(Some(id), app_id, Some(path));
            }
            panel::Event::LaunchMapped { id } => state.desktop.launches.matched(id),
            panel::Event::LaunchAppImageMapped { id, app_id } => {
                state.desktop.launches.matched_app_image(id, app_id);
            }
            panel::Event::NotificationHold { .. } => {}
            panel::Event::FocusedOutput { name } => state.focused_output = name,
            panel::Event::PrimaryOutput { name } => state.primary = name,
            panel::Event::SessionActions { lock, power } => {
                state.session_actions = crate::dashboard::drawer::Header {
                    lock: lock != 0,
                    power: power != 0,
                };
            }
            panel::Event::Brightness { percent } => {
                state.desktop.updates.brightness = true;
                state.color.brightness = u8::try_from(percent).ok();
            }
            panel::Event::NightLight { on, .. } => state.color.night_light = Some(on != 0),
            panel::Event::NightLightSchedule { scheduled } => {
                state.color.scheduled = scheduled != 0;
            }
            panel::Event::KeyboardLayoutSwitchable { switchable } => {
                state.desktop.layout_switchable = switchable != 0;
            }
            panel::Event::KeyboardLayout { name, .. } => {
                let desktop = &mut state.desktop;
                let next = name
                    .as_deref()
                    .filter(|_| desktop.layout_switchable)
                    .map(crate::rail::widgets::status::LayoutLabel::new);

                if desktop.layout != next {
                    desktop.layout = next;
                    desktop.updates.layout = true;
                }
            }
            panel::Event::Show {
                origin: wayland_client::WEnum::Value(origin),
            } => state.show_panel(origin),
            panel::Event::Workspace { workspace, mode } if (1..=10).contains(&workspace) => {
                let index = workspace as usize - 1;
                state.desktop.pending_workspace = index;
                state.desktop.pending_sketch[index].clear();
                state.desktop.pending_urgent[index].clear();
                state.desktop.changed_sketch[index] = true;
                state.desktop.pending_modes[workspace as usize - 1] =
                    mode == wayland_client::WEnum::Value(panel::Mode::Floating)
            }
            panel::Event::Window {
                x,
                y,
                width,
                height,
                app_id,
                ..
            } => {
                state.desktop.last_app = app_id;
                state.desktop.pending_sketch[state.desktop.pending_workspace].push(
                    stilra_ui::Rect::new(x as i32, y as i32, width as i32, height as i32),
                );
            }
            panel::Event::Urgent => {
                let desktop = &mut state.desktop;
                let app = std::mem::take(&mut desktop.last_app);

                desktop.pending_urgent[desktop.pending_workspace].push(app);
            }
            panel::Event::Done => state.finish_sketch(),
            event => match state.desktop.window_icons.apply(event) {
                Some(event) => state.live.handle(object, event),
                None => state.desktop.changed = true,
            },
        }
    }
}

fn show_output<I: Iterator<Item = u32>>(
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
