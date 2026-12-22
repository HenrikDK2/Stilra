//! Idle inhibition requests from the portal frontend.

use super::{OBJECT_PATH, Portal};
use std::{collections::HashMap, io};
use stilra_dbus::{Interface, Message, Value};

pub(super) const NAME: &str = "org.freedesktop.impl.portal.Inhibit";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const IDLE: u32 = 8;
const MAX_INHIBITS_PER_APP: usize = 32;
const MAX_INHIBITS_GLOBAL: usize = 128;

#[derive(Default)]
pub(super) struct Inhibits {
    entries: HashMap<String, String>,
    per_app: HashMap<String, usize>,
}

impl Inhibits {
    pub(super) fn contains(&self, handle: &str) -> bool {
        self.entries.contains_key(handle)
    }

    pub(super) fn can_insert(&self, handle: &str, app_id: &str) -> bool {
        self.entries.contains_key(handle)
            || (self.entries.len() < MAX_INHIBITS_GLOBAL
                && self.per_app.get(app_id).copied().unwrap_or(0) < MAX_INHIBITS_PER_APP)
    }

    pub(super) fn insert(&mut self, handle: String, app_id: String) -> bool {
        if self.entries.contains_key(&handle) {
            return false;
        }
        *self.per_app.entry(app_id.clone()).or_insert(0) += 1;
        self.entries.insert(handle, app_id);
        true
    }

    pub(super) fn remove(&mut self, handle: &str) -> bool {
        let Some(app_id) = self.entries.remove(handle) else {
            return false;
        };
        if let Some(count) = self.per_app.get_mut(&app_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.per_app.remove(&app_id);
            }
        }
        true
    }

    pub(super) fn drain(&mut self) -> Vec<String> {
        self.per_app.clear();
        self.entries.drain().map(|(handle, _)| handle).collect()
    }
}

pub(super) fn interface() -> Interface {
    let mut interface = Interface::default();
    interface.property("version", Value::U32(1), false);
    interface
        .method("Inhibit", "ossua{sv}", "", |_| Ok(Vec::new()))
        .expect("valid Inhibit signatures");

    interface
}

impl Portal {
    pub(super) fn handles_inhibit(&self, call: &Message) -> bool {
        call.interface.as_deref() == Some(NAME)
            || call.interface.as_deref() == Some(REQUEST)
                && call
                    .path
                    .as_deref()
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
                    Value::String(app_id),
                    Value::String(_),
                    Value::U32(flags),
                    options,
                ],
            ) if call.path.as_deref() == Some(OBJECT_PATH)
                && options.ty().signature() == "a{sv}" =>
            {
                // The frontend tells the app it worked whatever we answer. Many apps ask for
                // more than idle, so the part we offer must hold.
                if *flags & IDLE == 0 {
                    call.error(
                        "org.freedesktop.DBus.Error.NotSupported",
                        "idle inhibition unavailable for these flags",
                    )
                } else if !self.inhibits.can_insert(handle, app_id) {
                    call.error(
                        "org.freedesktop.DBus.Error.LimitsExceeded",
                        "idle inhibitor limit reached",
                    )
                } else if self
                    .wm
                    .as_mut()
                    .is_some_and(|wm| wm.idle_inhibit(handle, true))
                {
                    if self.inhibits.insert(handle.clone(), app_id.clone()) {
                        let mut request = Interface::default();
                        request
                            .method("Close", "", "", |_| Ok(Vec::new()))
                            .expect("valid Close signatures");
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
        for path in self.inhibits.drain() {
            self.release_inhibit(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_inhibits_enforce_per_app_and_global_caps_and_cleanup() {
        let mut inhibits = Inhibits::default();
        for i in 0..MAX_INHIBITS_PER_APP {
            let handle = format!("/request/app/{i}");
            assert!(inhibits.can_insert(&handle, "org.example.app"));
            assert!(inhibits.insert(handle, "org.example.app".into()));
        }
        // Cap + 1 for the same app is rejected; duplicate handle remains idempotent.
        assert!(!inhibits.can_insert("/request/app/overflow", "org.example.app"));
        assert!(inhibits.can_insert("/request/app/0", "org.example.app"));
        assert!(!inhibits.insert("/request/app/0".into(), "org.example.app".into()));

        // Releasing one handle frees a slot.
        assert!(inhibits.remove("/request/app/0"));
        assert!(inhibits.can_insert("/request/app/overflow", "org.example.app"));
        assert!(inhibits.insert("/request/app/overflow".into(), "org.example.app".into()));

        // Fill up to global cap across distinct apps.
        let apps = MAX_INHIBITS_GLOBAL / MAX_INHIBITS_PER_APP;
        for app in 1..apps {
            let app_id = format!("org.example.app{app}");
            for i in 0..MAX_INHIBITS_PER_APP {
                let handle = format!("/request/{app}/{i}");
                assert!(inhibits.can_insert(&handle, &app_id));
                assert!(inhibits.insert(handle, app_id.clone()));
            }
        }
        assert!(!inhibits.can_insert("/request/global/overflow", "org.example.extra"));

        // Drain (frontend disconnect) clears all entries and per-app counts.
        let drained = inhibits.drain();
        assert_eq!(drained.len(), MAX_INHIBITS_GLOBAL);
        assert!(inhibits.can_insert("/request/fresh", "org.example.app"));
    }
}
