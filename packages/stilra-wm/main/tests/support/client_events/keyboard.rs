use super::*;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1 as panel_protocol;

#[derive(Default)]
pub(crate) struct LayoutProbe {
    keymap: Option<stilra_keymap::Keymap>,
    modifiers: stilra_keymap::ModifierState,
}

events!(
    panel_protocol::WmPanelV1,
    |_state, _obj, event, _connection, _queue| {
        if let panel_protocol::Event::KeyboardLayout { index, name } = event {
            eprintln!(
                "layout indicator {index} {}",
                name.as_deref().unwrap_or("none")
            );
        }
    }
);

impl LayoutProbe {
    pub(crate) fn bind(
        globals: &wayland_client::globals::GlobalList,
        queue: &QueueHandle<Client>,
    ) -> Result<Option<Self>, wayland_client::globals::BindError> {
        if std::env::args().nth(2).as_deref() != Some("keyboard-layout") {
            return Ok(None);
        }

        let _: panel_protocol::WmPanelV1 = globals.bind(queue, 4..=4, ())?;

        Ok(Some(Self::default()))
    }

    fn set_keymap(&mut self, fd: std::os::fd::OwnedFd, size: u32) {
        use std::{fs::File, os::unix::fs::FileExt};

        let mut bytes = vec![0; size as usize];
        File::from(fd)
            .read_exact_at(&mut bytes, 0)
            .expect("keymap fd");
        self.keymap = Some(stilra_keymap::Keymap::from_bytes(&bytes).expect("XKB keymap"));
    }

    fn key(&self, key: u32) {
        if let Some(text) = self
            .keymap
            .as_ref()
            .and_then(|map| map.lookup(key, &self.modifiers))
            .and_then(|lookup| lookup.text)
        {
            eprintln!("layout text {text}");
        }
    }
}

events!(wl_keyboard::WlKeyboard, |s, _o, e, connection, queue| {
    match e {
        wl_keyboard::Event::Keymap { fd, size, .. } => {
            if let Some(probe) = &mut s.layout_probe {
                probe.set_keymap(fd, size);
            }
        }
        wl_keyboard::Event::Enter { surface, .. } => {
            // Announced after a sync: commits made in reply to configures
            // received so far are handled before a flow reads the line.
            if s.popup
                .as_ref()
                .is_some_and(|(_, child, _)| child == &surface)
            {
                Announce::after_sync(connection, queue, "menu entered")
            } else {
                Announce::after_sync(connection, queue, "entered")
            }
        }
        wl_keyboard::Event::Modifiers {
            mods_depressed,
            mods_latched,
            mods_locked,
            group,
            ..
        } => {
            eprintln!("mods {mods_depressed}");

            if let Some(probe) = &mut s.layout_probe {
                probe.modifiers = stilra_keymap::ModifierState {
                    depressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                };
            }
        }
        wl_keyboard::Event::Key {
            key,
            state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Released),
            ..
        } => eprintln!("release {key}"),
        wl_keyboard::Event::Key {
            key,
            serial,
            state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } => {
            if let Some(probe) = &s.layout_probe {
                probe.key(key);
            }

            if let Some((top, _)) = &s.title {
                if key == 19 {
                    top.set_title("Renamed".into());
                    top.set_app_id("renamed-app".into());
                }

                if key == 2 {
                    top.set_maximized();
                    connection.display().sync(queue, "maximize");
                }

                if key == 3 {
                    top.unset_maximized();
                    connection.display().sync(queue, "unmaximize");
                }
            }

            if let Some(top) = &s.fullscreen {
                match key {
                    2 => top.set_fullscreen(None),
                    3 => top.unset_fullscreen(),
                    _ => {}
                }
            }

            if key == 32
                && let Some(role) = &s.layer
            {
                role.set_size(76, 0);
                s.surface.commit();
            }

            if key == 22 && std::env::args().nth(2).as_deref() == Some("rail") {
                s.surface.attach(None, 0, 0);
                s.surface.commit();
            }

            s.primary_key(key, serial);

            if key == 46 {
                s.data_device.set_selection(Some(&s.source), serial);
            }

            if key == 47 && s.uri_manager.is_some() {
                s.uri_paste(connection).unwrap();
            }

            s.serial = serial;
            eprintln!("key {key}");

            if key == 1 {
                s.done = true
            }
        }
        _ => {}
    }
});
