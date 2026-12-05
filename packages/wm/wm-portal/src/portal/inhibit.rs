//! Idle inhibition requests from the portal frontend.

use super::{OBJECT_PATH, Portal};
use std::io;
use stilra_dbus::{Interface, Message, Value};

pub(super) const NAME: &str = "org.freedesktop.impl.portal.Inhibit";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const IDLE: u32 = 8;

pub(super) fn interface() -> Interface {
    let mut interface = Interface::default();
    interface.property("version", Value::U32(1), false);
    interface
        .method("Inhibit", "ossua{sv}", "", |_| Ok(Vec::new()))
        .unwrap();

    interface
}

impl Portal {
    pub(super) fn handles_inhibit(&self, call: &Message) -> bool {
        call.interface.as_deref() == Some(NAME)
            || call.interface.as_deref() == Some(REQUEST)
                && call
                    .path
                    .as_ref()
                    .is_some_and(|path| self.inhibits.contains(path))
    }

    pub(super) fn inhibit_call(&mut self, call: &Message) -> io::Result<()> {
        let reply = match (
            call.interface.as_deref(),
            call.member.as_deref(),
            call.body.as_slice(),
        ) {
            (
                Some(NAME),
                Some("Inhibit"),
                [
                    Value::Path(handle),
                    Value::String(_),
                    Value::String(_),
                    Value::U32(flags),
                    options,
                ],
            ) if call.path.as_deref() == Some(OBJECT_PATH)
                && options.ty().signature() == "a{sv}" =>
            {
                if *flags == IDLE
                    && self
                        .wm
                        .as_mut()
                        .is_some_and(|wm| wm.idle_inhibit(handle, true))
                {
                    if self.inhibits.insert(handle.clone()) {
                        let mut request = Interface::default();
                        request.method("Close", "", "", |_| Ok(Vec::new())).unwrap();
                        self.objects.export(handle, REQUEST, request);
                    }

                    call.reply(Vec::new())
                } else {
                    call.error(
                        "org.freedesktop.DBus.Error.NotSupported",
                        "idle inhibition unavailable for these flags",
                    )
                }
            }

            (Some(REQUEST), Some("Close"), []) => {
                if let Some(path) = &call.path {
                    self.release_inhibit(path);
                }

                call.reply(Vec::new())
            }
            _ => call.error(
                "org.freedesktop.DBus.Error.InvalidArgs",
                "invalid inhibit request",
            ),
        };

        self.bus.send(reply)
    }

    fn release_inhibit(&mut self, path: &str) {
        self.inhibits.remove(path);
        self.objects.remove(path, REQUEST);

        if let Some(wm) = &mut self.wm {
            wm.idle_inhibit(path, false);
        }
    }

    pub(super) fn clear_inhibits(&mut self) {
        for path in std::mem::take(&mut self.inhibits) {
            self.release_inhibit(&path);
        }
    }
}
