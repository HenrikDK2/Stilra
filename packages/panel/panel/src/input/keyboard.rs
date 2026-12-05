use super::*;

// wl_keyboard.key uses Linux evdev keycodes.
const KEY_ESCAPE: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event::*;

        match event {
            Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                use std::os::unix::fs::FileExt;
                let file = std::fs::File::from(fd);
                state.keymap = None;

                if size <= 4 * 1024 * 1024
                    && file
                        .metadata()
                        .is_ok_and(|meta| meta.is_file() && meta.len() >= u64::from(size))
                {
                    let mut bytes = vec![0; size as usize];

                    if file.read_exact_at(&mut bytes, 0).is_ok() {
                        state.keymap = stilra_keymap::Keymap::from_bytes(&bytes).ok();
                    }
                }
            }
            Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                state.modifiers = stilra_keymap::ModifierState {
                    depressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                };
            }
            Enter { surface, .. } => {
                state.keyboard_output = state.output(&surface);
            }
            Leave { .. } => {
                if let Some(screen) = state
                    .keyboard_output
                    .take()
                    .and_then(|id| state.screens.get_mut(&id))
                {
                    screen.interaction(true, None)
                }
            }
            Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                let Some(screen) = state
                    .keyboard_output
                    .and_then(|id| state.screens.get_mut(&id))
                else {
                    return;
                };

                if screen.options.reply.is_some() {
                    let text = state
                        .keymap
                        .as_ref()
                        .and_then(|map| map.lookup(key, &state.modifiers))
                        .and_then(|lookup| lookup.text);
                    screen.reply_key(key, text);
                    return;
                }

                if screen.detail.is_some() && !screen.options.rows.is_empty() {
                    match key {
                        KEY_UP => {
                            screen.options.selected = screen.options.selected.saturating_sub(1)
                        }
                        KEY_DOWN | KEY_TAB => {
                            screen.options.selected =
                                (screen.options.selected + 1).min(screen.options.rows.len() - 1)
                        }
                        KEY_ENTER | KEY_SPACE => {
                            screen.choose();
                            return;
                        }
                        _ => {}
                    }

                    if matches!(key, KEY_UP | KEY_DOWN | KEY_TAB) {
                        screen.damage_detail();
                        return;
                    }
                }

                navigate(screen, key);
            }
            _ => (),
        }
    }
}

fn navigate(screen: &mut crate::Screen, key: u32) {
    let Some(rail) = &screen.rail else { return };

    if matches!(key, KEY_DOWN | KEY_UP)
        && let Some(popup) = &mut screen.popup
        && popup.detail == crate::popup::Detail::Status(crate::popup::Control::Media)
    {
        popup.page(key == KEY_DOWN);
        return;
    }

    if key == KEY_ESCAPE && screen.detail.take().is_some() {
        if screen.drawer.is_some() {
            screen.dirty[rail.widgets.len() + 3] = true;
        }

        return;
    }

    if key == KEY_ESCAPE && screen.drawer.is_some() {
        screen.set_drawer(None);
        return;
    }

    if screen.drawer.is_some() {
        let index = screen.drawer_focus.unwrap_or(0);

        let next = match key {
            KEY_UP | KEY_LEFT => index.saturating_sub(1),
            KEY_RIGHT => {
                screen.drawer_detail(index);
                return;
            }
            KEY_DOWN | KEY_TAB if screen.drawer_focus.is_none() => 0,
            KEY_DOWN | KEY_TAB => (index + 1) % crate::drawer::CONTROLS.len(),
            28 | 57 => {
                screen.activate_control(index, None);
                return;
            }
            _ => return,
        };

        screen.drawer_interaction(true, Some(next));
        return;
    }

    if matches!(key, 28 | 57) {
        activate_drawer(screen, true);
        return;
    }

    let pos = rail.focus.unwrap_or(0);

    let index = match key {
        KEY_UP | KEY_DOWN | KEY_LEFT | KEY_RIGHT | KEY_TAB if rail.focus.is_none() => Some(0),
        KEY_UP => Some(pos.saturating_sub(if (3..=10).contains(&pos) { 2 } else { 1 })),
        KEY_DOWN => {
            Some((pos + if (1..=8).contains(&pos) { 2 } else { 1 }).min(rail.widgets.len() - 1))
        }
        KEY_LEFT => Some(pos.saturating_sub(1)),
        KEY_RIGHT | KEY_TAB => Some((pos + 1).min(rail.widgets.len() - 1)),
        KEY_ESCAPE => None,
        _ => return,
    };

    let index = index.map(|mut index| {
        while matches!(rail.widgets[index].kind, crate::widgets::Kind::Hidden) {
            if index < pos {
                index -= 1;
            } else {
                index += 1;
            }
        }

        index
    });

    screen.interaction(true, index)
}

impl crate::Screen {
    fn reply_key(&mut self, key: u32, text: Option<char>) {
        let Some((_, entry)) = &mut self.options.reply else {
            return;
        };

        match key {
            KEY_ESCAPE => self.options.reply = None,
            KEY_ENTER => {
                if let Some((id, message)) = self.options.reply.take()
                    && !message.is_empty()
                {
                    self.commands
                        .push(crate::drawer::Command::Reply(id, message));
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
