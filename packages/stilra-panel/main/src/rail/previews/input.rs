//! Route dock preview pointer and keyboard input.

use super::{Desktop, Detail, Screen, Step, Target};
use stilra_ui::interact::PointerHit;
use stilra_wlclient::{BUTTON_LEFT, PointerEvent, monotonic_ns};
use wayland_client::Proxy;

impl crate::State {
    /// Steps every preview scroll animation to `now`; the monotonic time the next frame is due,
    /// or `None` when every scroll is at rest so the loop sleeps.
    pub fn preview_scroll_deadline(&mut self, now: u64) -> Option<u64> {
        let mut next = None;

        for (_, screen) in self.screens.iter_mut() {
            let Some(previews) = screen.previews.as_mut().filter(|p| p.scrolling_active()) else {
                continue;
            };

            let (moved, more) = previews.scroll_tick(now);

            if moved {
                screen.dirty_previews();
            }

            if more {
                next = Some(now + stilra_app::SCROLL_FRAME_NS);
            }
        }

        next
    }
}

impl Screen {
    pub fn preview_pointer_over_action(&self) -> bool {
        self.previews
            .as_ref()
            .is_some_and(|previews| previews.target().is_some())
    }

    pub fn preview_pointer(&mut self, event: PointerEvent, desktop: &Desktop) -> bool {
        let Some((previews, _)) = self
            .previews
            .as_mut()
            .zip(self.popup.as_ref())
            .filter(|(_, popup)| matches!(popup.detail, Detail::Previews(_)))
        else {
            return false;
        };

        if let Some((x, y)) = event.position() {
            previews.pointer = Some((x.floor() as i32, y.floor() as i32));
        }

        let now = monotonic_ns();
        let mut changed = false;

        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            ..
        } = event
        {
            let hit = previews
                .target()
                .map_or(PointerHit::None, PointerHit::Action);
            let (repaint, target) = previews.feedback.button(hit, pressed, now);
            changed = repaint;

            match target {
                Some(Target::Activate(id)) if let Some(handle) = previews.window(id) => {
                    desktop.activate_window(handle);
                    self.tip_hovered(None);
                    return true;
                }
                Some(Target::Close(id)) if let Some(handle) = previews.window(id) => {
                    handle.close();
                }
                Some(Target::Scrollbar) => {
                    if let Some(target) = previews
                        .pointer
                        .and_then(|(x, y)| previews.layout.seek_offset(x, y))
                    {
                        previews.scroll_to(target, now);
                        changed = true;
                    }
                }
                _ => {}
            }
        } else if let PointerEvent::Scroll { .. } = event {
            changed = previews.scroll_input(event);
        } else if event == PointerEvent::Leave {
            previews.pointer = None;
        }

        let target = previews.target();
        previews.peek.pointer(previews.pointer.is_some(), target);
        changed |= previews.retarget(now);

        if changed {
            self.dirty_previews();
        }

        true
    }

    pub fn preview_key(&mut self, key: u32, desktop: &Desktop) -> bool {
        use stilra_input::keys::{
            KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_UP,
        };

        let Some(previews) = self.previews.as_mut() else {
            return false;
        };

        match key {
            KEY_ESC => self.tip_hovered(None),
            KEY_LEFT | KEY_UP | KEY_RIGHT | KEY_DOWN => {
                previews.select(match key {
                    KEY_LEFT => Step::Left,
                    KEY_RIGHT => Step::Right,
                    KEY_UP => Step::Up,
                    _ => Step::Down,
                });
                previews.peek.keyboard = true;
                previews.peek.window = previews
                    .selected
                    .and_then(|index| previews.window_at(index))
                    .map(|handle| handle.id().protocol_id());
                self.dirty_previews();
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                let index = previews
                    .selected
                    .filter(|index| previews.layout.visible().contains(index))
                    .unwrap_or_else(|| previews.layout.visible().start);

                if let Some(handle) = previews.window_at(index) {
                    desktop.activate_window(handle);
                    self.tip_hovered(None);
                }
            }
            _ => return false,
        }

        true
    }
}

impl super::Previews {
    pub(super) fn target(&self) -> Option<Target> {
        let (x, y) = self.pointer?;

        if self.layout.scrollbar_hit(x, y) {
            return Some(Target::Scrollbar);
        }

        match self.layout.hit_action(x, y)? {
            stilra_ui::widgets::PreviewAction::Activate(index) => {
                Some(Target::Activate(self.window_at(index)?.id().protocol_id()))
            }
            stilra_ui::widgets::PreviewAction::Close(index) => {
                Some(Target::Close(self.window_at(index)?.id().protocol_id()))
            }
        }
    }
}
