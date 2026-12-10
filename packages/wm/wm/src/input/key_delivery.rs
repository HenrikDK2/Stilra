use crate::state::State;
use wayland_server::{Resource, protocol::wl_keyboard::KeyState};

impl State {
    #[cold]
    pub(super) fn profile_dispatch_delay(&self, key: u32, dispatch: &stilra_trace::profile::Span) {
        if self.fake_kms_clock
            && std::env::var("WM_TEST_FRAME_PROFILE_DELAY").as_deref() == Ok("input")
        {
            let _delay = stilra_trace::profile::span!(
                "input-dispatch-delay",
                [dispatch.timestamp_ns(), u64::from(key), 0, 0]
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub(super) fn deliver_key(
        &mut self,
        time: u32,
        key: u32,
        down: bool,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) {
        let i = key as usize;
        self.serial = self.serial.wrapping_add(1);

        let held = self
            .x
            .focus
            .hold(self.serial, time, key, down, self.seat.mods);

        self.record_key_grab(key, down && !held);

        for keyboard in &mut self.seat.keyboards {
            let k = &keyboard.object;
            let mask = 1u64 << (i % 64);
            keyboard.focused_presses[i / 64] &= !mask;

            if self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                if down {
                    keyboard.focused_presses[i / 64] |= mask;
                }

                if held {
                    continue;
                }

                k.key(
                    self.serial,
                    time,
                    key,
                    if down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                );
                stilra_trace::profile::instant!(
                    "key-delivery-surface",
                    [
                        self.focused
                            .as_ref()
                            .and_then(|focused| self.surfaces.iter().find(|s| s.obj == *focused))
                            .map_or(0, |surface| u64::from(surface.id)),
                        u64::from(key),
                        u64::from(self.serial),
                        dispatch.map_or(0, stilra_trace::profile::Span::timestamp_ns),
                    ]
                );

                #[cfg(feature = "input-trace")]
                if down {
                    self.trace.keyboard_queued(key);
                }
            }
        }
    }
}
