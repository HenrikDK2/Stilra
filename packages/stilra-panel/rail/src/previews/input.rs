//! Dock preview pointer and keyboard input logic on [`Previews`].

use super::{Previews, Step, Target};
use panel_session::Desktop;
use stilra_ui::interact::PointerHit;
use stilra_wlclient::{BUTTON_LEFT, PointerEvent, monotonic_ns};
use wayland_client::Proxy;

/// Result of handling a preview pointer or key event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputOutcome {
    Ignored,
    Handled { dirty: bool, close: bool },
}

impl Previews {
    /// The popup has painted the latest pictures, so the windows may draw the next ones.
    pub fn capture_next(&mut self) {
        for (_, thumbnail) in &mut self.sources {
            thumbnail.capture_next();
        }
    }

    pub fn target(&self) -> Option<Target> {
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

    pub fn handle_pointer(&mut self, event: PointerEvent, desktop: &Desktop) -> InputOutcome {
        if let Some((x, y)) = event.position() {
            self.pointer = Some((x.floor() as i32, y.floor() as i32));
        }

        let now = monotonic_ns();
        let mut changed = false;

        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed,
            ..
        } = event
        {
            let hit = self.target().map_or(PointerHit::None, PointerHit::Action);
            let (repaint, target) = self.feedback.button(hit, pressed, now);
            changed = repaint;

            match target {
                Some(Target::Activate(id)) if let Some(handle) = self.window(id) => {
                    desktop.activate_window(handle);
                    return InputOutcome::Handled {
                        dirty: false,
                        close: true,
                    };
                }
                Some(Target::Close(id)) if let Some(handle) = self.window(id) => {
                    handle.close();
                }
                Some(Target::Scrollbar) => {
                    if let Some(target) = self
                        .pointer
                        .and_then(|(x, y)| self.layout.seek_offset(x, y))
                    {
                        self.scroll_to(target, now);
                        changed = true;
                    }
                }
                _ => {}
            }
        } else if let PointerEvent::Scroll { .. } = event {
            changed = self.scroll_input(event);
        } else if event == PointerEvent::Leave {
            self.pointer = None;
        }

        let target = self.target();
        self.peek.pointer(self.pointer.is_some(), target);
        changed |= self.retarget(now);

        InputOutcome::Handled {
            dirty: changed,
            close: false,
        }
    }

    pub fn handle_key(&mut self, key: u32, desktop: &Desktop) -> InputOutcome {
        use stilra_input::keys::{
            KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_UP,
        };

        match key {
            KEY_ESC => InputOutcome::Handled {
                dirty: false,
                close: true,
            },
            KEY_LEFT | KEY_UP | KEY_RIGHT | KEY_DOWN => {
                self.select(match key {
                    KEY_LEFT => Step::Left,
                    KEY_RIGHT => Step::Right,
                    KEY_UP => Step::Up,
                    _ => Step::Down,
                });
                self.peek.keyboard = true;
                self.peek.window = self
                    .selected
                    .and_then(|index| self.window_at(index))
                    .map(|handle| handle.id().protocol_id());
                InputOutcome::Handled {
                    dirty: true,
                    close: false,
                }
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                let index = self
                    .selected
                    .filter(|index| self.layout.visible().contains(index))
                    .unwrap_or_else(|| self.layout.visible().start);

                if let Some(handle) = self.window_at(index) {
                    desktop.activate_window(handle);
                    return InputOutcome::Handled {
                        dirty: false,
                        close: true,
                    };
                }

                InputOutcome::Handled {
                    dirty: false,
                    close: false,
                }
            }
            _ => InputOutcome::Ignored,
        }
    }
}
