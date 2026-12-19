//! Which access point property signals NetworkManager sends us.
//!
//! Every access point in range reports `Strength` changes on every scan. The rail only needs
//! the connected one; the other strengths matter while the Wi-Fi list is open. So the shared
//! subscription leaves `AccessPoint` out, the connected point is followed on its own path, and
//! all points are followed only while the list is open (one `GetAll` each on subscribing).

use super::{AP, NM, Network, Pending};
use std::io;
use stilra_dbus::{Connection, object_manager::PROPS};

/// What is subscribed right now.
#[derive(Default)]
pub(super) struct Watched {
    /// The list is open: every access point.
    pub(super) all: bool,
    installed_all: bool,
    /// The connected point's path, subscribed on its own.
    installed_active: Option<String>,
}

fn rule(path: Option<&str>) -> String {
    let path = path
        .map(|path| format!(",path='{path}'"))
        .unwrap_or_default();

    format!(
        "type='signal',sender='{NM}',interface='{PROPS}',member='PropertiesChanged',\
         arg0='{AP}'{path}"
    )
}

impl Network {
    /// Follow every access point (`true`, while the Wi-Fi list is open) or only the connected
    /// one (`false`).
    pub fn watch_access_points(&mut self, bus: &mut Connection, all: bool) -> io::Result<()> {
        self.watched.all = all;
        self.reconcile(bus)
    }

    /// Bring the subscriptions in line with the list state and the connected point.
    pub(super) fn reconcile(&mut self, bus: &mut Connection) -> io::Result<()> {
        let all = self.watched.all;

        let wanted = if all {
            None
        } else {
            self.current()
                .and_then(|network| network.active_wifi())
                .map(|point| point.path.to_owned())
        };

        if all != self.watched.installed_all {
            if all {
                bus.add_match(&rule(None))?;
                self.watched.installed_all = true;
                let points: Vec<_> = self
                    .mirror
                    .objects()
                    .all(AP)
                    .map(|(path, _)| path.to_owned())
                    .collect();

                for path in points {
                    self.request(bus, Pending::Properties(path, AP.into()))?;
                }
            } else {
                bus.remove_match(&rule(None))?;
                self.watched.installed_all = false;
            }
        }

        if wanted != self.watched.installed_active {
            if let Some(old) = self.watched.installed_active.as_deref() {
                bus.remove_match(&rule(Some(old)))?;
                self.watched.installed_active = None;
            }

            if let Some(path) = &wanted {
                bus.add_match(&rule(Some(path)))?;
                self.watched.installed_active = Some(path.clone());
                self.request(bus, Pending::Properties(path.clone(), AP.into()))?;
            }
        }

        Ok(())
    }
}
