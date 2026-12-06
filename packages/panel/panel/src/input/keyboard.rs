use super::activate_drawer;
use crate::details::Prompt;
use crate::drawer::SliderKey;
use stilra_wlclient::KeyEvent;

// wl_keyboard.key uses Linux evdev keycodes.
pub(crate) const KEY_ESCAPE: u32 = 1;
pub(crate) const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
pub(crate) const KEY_UP: u32 = 103;
pub(crate) const KEY_LEFT: u32 = 105;
pub(crate) const KEY_RIGHT: u32 = 106;
pub(crate) const KEY_DOWN: u32 = 108;
const KEY_HOME: u32 = 102;
const KEY_END: u32 = 107;
const KEY_PAGE_UP: u32 = 104;
const KEY_PAGE_DOWN: u32 = 109;
const KEY_T: u32 = 20;
const KEY_F10: u32 = 68;
const KEY_COMPOSE: u32 = 127;
const KEY_MENU: u32 = 139;

/// Applies one key press to the screen that has keyboard focus.
pub fn press(screen: &mut crate::Screen, event: KeyEvent, serial: u32) {
    let key = event.key;

    if screen.app_menu.is_some() {
        screen.app_menu_key(key);
        return;
    }

    if is_menu_key(&event) && screen.menu_for_focus(serial) {
        return;
    }

    if screen.options.reply.is_some() {
        screen.reply_key(key, event.text);
        return;
    }

    if screen.detail == Some(crate::popup::Detail::Calendar) && calendar_key(screen, key) {
        return;
    }

    if let Some(popup) = screen
        .popup
        .as_mut()
        .filter(|popup| popup.detail == crate::popup::Detail::Status(crate::popup::Control::Media))
    {
        match key {
            KEY_ESCAPE => screen.detail = None,
            KEY_UP => {
                popup.media_page = popup.media_page.saturating_sub(1);
                popup.dirty = true;
            }
            KEY_DOWN => {
                popup.media_page = popup.media_page.saturating_add(1);
                popup.dirty = true;
            }
            _ => {}
        }

        return;
    }

    let slider = match key {
        KEY_LEFT | KEY_DOWN => Some(SliderKey::Step(-5)),
        KEY_RIGHT | KEY_UP => Some(SliderKey::Step(5)),
        KEY_PAGE_UP => Some(SliderKey::Step(10)),
        KEY_PAGE_DOWN => Some(SliderKey::Step(-10)),
        KEY_HOME => Some(SliderKey::Minimum),
        KEY_END => Some(SliderKey::Maximum),
        _ => None,
    };

    if !event.mods.shift() && slider.is_some_and(|key| screen.adjust_slider(key)) {
        return;
    }

    if screen.detail.is_some() && !screen.options.rows.is_empty() {
        match key {
            KEY_UP => screen.options.selected = screen.options.step(screen.options.selected, false),
            KEY_TAB if !screen.options.keyboard => {
                screen.options.selected = screen.options.first_selectable()
            }
            KEY_TAB if event.mods.shift() => {
                screen.options.selected = screen.options.step(screen.options.selected, false)
            }
            KEY_DOWN | KEY_TAB => {
                screen.options.selected = screen.options.step(screen.options.selected, true)
            }
            KEY_ENTER | KEY_SPACE => {
                screen.choose();
                return;
            }
            _ => {}
        }

        if matches!(key, KEY_UP | KEY_DOWN | KEY_TAB) {
            screen.options.keyboard = true;
            screen.damage_detail();
            return;
        }
    }

    navigate(screen, key, event.mods.shift());
}

/// The Menu key, or Shift+F10.
fn is_menu_key(event: &KeyEvent) -> bool {
    matches!(event.key, KEY_COMPOSE | KEY_MENU) || (event.key == KEY_F10 && event.mods.shift())
}

/// Month navigation of the calendar popup; false when `key` is not one of its keys.
fn calendar_key(screen: &mut crate::Screen, key: u32) -> bool {
    match key {
        KEY_LEFT | KEY_PAGE_UP => screen.calendar.month.step(-1),
        KEY_RIGHT | KEY_PAGE_DOWN => screen.calendar.month.step(1),
        KEY_HOME | KEY_T => screen.calendar.month.show_today(),
        _ => return false,
    }

    if let Some(popup) = &mut screen.popup {
        popup.dirty = true;
    }

    true
}

fn navigate(screen: &mut crate::Screen, key: u32, shift: bool) {
    let Some(rail) = &screen.rail else { return };

    if key == KEY_ESCAPE && screen.detail.take().is_some() {
        if screen.drawer.is_some() {
            screen.dirty[rail.widgets.len() + 3] = true;
        }

        return;
    }

    if key == KEY_ESCAPE && screen.drawer.is_some() {
        screen.close_drawer();
        return;
    }

    if screen.drawer.is_some() {
        let current = screen.drawer_focus.current();
        let index = current
            .or_else(|| screen.drawer_step(None, true))
            .unwrap_or(0);

        let change = match key {
            KEY_TAB if shift => screen.drawer_focus.set(screen.drawer_step(current, false)),
            KEY_UP | KEY_LEFT => screen.drawer_focus.set(screen.drawer_step(current, false)),
            KEY_RIGHT => {
                screen.drawer_detail(index);
                return;
            }
            KEY_DOWN | KEY_TAB => screen.drawer_focus.set(screen.drawer_step(current, true)),
            28 | 57 => {
                screen.activate_control(index, None);
                return;
            }
            _ => return,
        };

        screen.mark_drawer(change);
        return;
    }

    if matches!(key, 28 | 57) {
        activate_drawer(screen, true);
        return;
    }

    let pos = rail.focus.current().unwrap_or(0);

    let index = match key {
        KEY_UP | KEY_DOWN | KEY_LEFT | KEY_RIGHT | KEY_TAB if rail.focus.current().is_none() => {
            Some(0)
        }
        KEY_UP | KEY_LEFT => Some(pos.saturating_sub(1)),
        KEY_DOWN | KEY_RIGHT | KEY_TAB => Some((pos + 1).min(rail.widgets.len() - 1)),
        KEY_ESCAPE => None,
        _ => return,
    };

    // Skip hidden widgets in the direction of travel; stay put at either end.
    let index = match index {
        Some(mut index) => {
            let forward = index >= pos;

            while rail.widgets[index].invisible() {
                match (forward, index) {
                    (true, i) if i + 1 < rail.widgets.len() => index += 1,
                    (false, i) if i > 0 => index -= 1,
                    _ => return,
                }
            }

            Some(index)
        }
        None => None,
    };

    screen.focus_rail(index)
}

impl crate::Screen {
    fn reply_key(&mut self, key: u32, text: Option<char>) {
        if matches!(self.options.reply, Some((Prompt::Bluetooth(..), _)))
            && matches!(key, KEY_ESCAPE | KEY_ENTER)
        {
            self.answer_pairing(key == KEY_ENTER);
            return;
        }

        let Some((_, entry)) = &mut self.options.reply else {
            return;
        };

        match key {
            KEY_ESCAPE => self.options.reply = None,
            KEY_ENTER => {
                if let Some((prompt, message)) = self.options.reply.take()
                    && !message.is_empty()
                {
                    self.commands.push(match prompt {
                        Prompt::Reply(id) => crate::drawer::Command::Reply(id, message),
                        Prompt::Password(path) => crate::drawer::Command::Connect(path, message),
                        Prompt::Bluetooth(..) => unreachable!(),
                    });
                }
            }
            KEY_BACKSPACE => {
                entry.pop();
            }
            _ => {
                if let Some(ch) = text
                    && !ch.is_control()
                    && entry.len() < 4096
                {
                    entry.push(ch);
                }
            }
        }

        self.damage_detail();
    }
}
