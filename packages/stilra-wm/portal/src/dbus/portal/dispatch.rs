//! D-Bus method dispatch and caller authorization for [`Portal`].
use super::{Portal, settings};
use crate::dbus::frontend::ACCESS_DENIED;
use std::io;
use stilra_dbus::Message;
use wm_portal_shortcuts as shortcuts;

const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PEER: &str = "org.freedesktop.DBus.Peer";

#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// Standard D-Bus metadata interfaces open to session-bus peers.
    PublicObject,
    /// `org.stilra.PortalShortcuts` (per-method authorization inside `manage_call`).
    Manage,
    /// Frontend-only portal or unnamed-interface call.
    Frontend,
    /// Caller is not the portal frontend and interface is not public.
    Denied,
}

fn classify_call(interface: Option<&str>, is_frontend: bool) -> Route {
    match interface {
        Some(shortcuts::MANAGE) => Route::Manage,
        Some(INTROSPECTABLE | PROPERTIES | PEER) => Route::PublicObject,
        // Omitting the interface (`None`) lets `ObjectServer::dispatch` match any exported
        // portal method across all interfaces; require the frontend check.
        _ if is_frontend => Route::Frontend,
        _ => Route::Denied,
    }
}

impl Portal {
    pub(super) fn method_call(&mut self, call: &Message) -> io::Result<()> {
        let is_frontend = self.frontend.allows(call.sender.as_deref());

        match classify_call(call.interface.as_deref(), is_frontend) {
            Route::Manage => return self.manage_call(call),
            Route::PublicObject => {
                for reply in self.objects.dispatch(call) {
                    self.bus.send(reply)?;
                }

                return Ok(());
            }
            Route::Denied => {
                return self
                    .bus
                    .send(call.error(ACCESS_DENIED, "caller is not the portal frontend"));
            }
            Route::Frontend => {}
        }

        let interface = call.interface.as_deref().unwrap_or("");
        let is_portal = interface.starts_with("org.freedesktop.impl.portal.");

        if !is_portal || interface == settings::NAME {
            for reply in self.objects.dispatch(call) {
                self.bus.send(reply)?;
            }

            return Ok(());
        }

        if self.handles_access(call) {
            return self.access_call(call);
        }

        if self.screenshots.handles(call) {
            return self.screenshot_call(call);
        }

        if self.shortcuts.handles(call) {
            return self.shortcuts_call(call);
        }

        if self.handles_inhibit(call) {
            return self.inhibit_call(call);
        }

        let (mut services, screencast) = self.services();

        screencast.call(call, &mut services)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{NAME, OBJECT_PATH, portal_objects};
    use super::*;
    use stilra_dbus::{Kind, Value};

    #[test]
    fn missing_interface_is_denied_for_non_frontend_callers() {
        assert_eq!(classify_call(None, false), Route::Denied);
        assert_eq!(classify_call(Some(""), false), Route::Denied);
        assert_eq!(
            classify_call(Some("org.freedesktop.impl.portal.Settings"), false),
            Route::Denied
        );
        assert_eq!(
            classify_call(Some("org.freedesktop.impl.portal.Inhibit"), false),
            Route::Denied
        );
    }

    #[test]
    fn public_dbus_metadata_interfaces_remain_reachable_without_frontend() {
        for iface in [INTROSPECTABLE, PROPERTIES, PEER] {
            assert_eq!(classify_call(Some(iface), false), Route::PublicObject);
        }
        assert_eq!(classify_call(Some(shortcuts::MANAGE), false), Route::Manage);
    }

    #[test]
    fn frontend_retains_access_to_portal_and_unnamed_calls() {
        assert_eq!(classify_call(None, true), Route::Frontend);
        assert_eq!(
            classify_call(Some("org.freedesktop.impl.portal.Settings"), true),
            Route::Frontend
        );
    }

    #[test]
    fn object_server_would_match_settings_read_when_interface_is_none() {
        // Proves why `classify_call(None, false)` MUST return `Route::Denied`:
        // `ObjectServer::dispatch` resolves `Read` across exported portal interfaces
        // if an unprivileged call with `interface == None` reaches it.
        let mut objects = portal_objects(&stilra_config::Theme::default());
        let mut call = Message::call(
            NAME,
            OBJECT_PATH,
            settings::NAME,
            "Read",
            vec![
                Value::String("org.freedesktop.appearance".into()),
                Value::String("color-scheme".into()),
            ],
        );
        call.interface = None;

        assert_eq!(
            classify_call(call.interface.as_deref(), false),
            Route::Denied
        );
        let replies = objects.dispatch(&call);
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].kind, Kind::Return);
    }
}
