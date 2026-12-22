//! Shared authorization for privileged seat protocols. Wayland global filters
//! have no State reference, so existing clients share the current grant list.
use super::{Image, Origin, Policy, identity};
use std::sync::{Arc, RwLock};
use wayland_server::{Client, Resource};
use wm_core::config::{App, Direct};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Panel,
    VirtualInput,
    Clipboard,
    InputMethod,
}

#[derive(Default, Clone)]
pub(super) struct Grants(Arc<RwLock<Vec<(Access, Image)>>>);

fn settings(app: &App) -> [(Access, Option<bool>); 4] {
    [
        (Access::Panel, app.panel_control),
        (Access::VirtualInput, app.virtual_input),
        (Access::Clipboard, app.clipboard_control),
        (Access::InputMethod, app.input_method),
    ]
}

fn restrictions(apps: &[App]) -> Vec<(Access, String)> {
    let mut denied = Vec::new();
    for app in apps {
        for (access, setting) in settings(app) {
            if setting == Some(false) {
                denied.push((access, app.pattern.clone()));
                if let Some(alias) = identity::alias(&app.pattern) {
                    denied.push((access, alias));
                }
            }
        }
    }
    denied
}

impl Policy {
    pub(super) fn approved(&self, origin: &Origin, name: &str) -> bool {
        origin.sandbox.is_none()
            && self
                .pins
                .get(name)
                .and_then(Option::as_ref)
                .is_some_and(|pin| pin.path == origin.exe && Some(pin) == origin.image())
    }

    pub(crate) fn panel_allowed(&self, origin: &Origin, panel_pid: Option<u32>) -> bool {
        origin.is_panel(panel_pid)
            || self
                .panel_control
                .iter()
                .any(|name| self.approved(origin, name))
    }

    pub(super) fn configure_grants(&mut self, apps: &[App]) {
        let mut previous = std::mem::take(&mut self.pins);
        let mut grants = Vec::new();
        self.panel_control.clear();
        let denied = restrictions(apps);
        for app in apps {
            if app.share_direct != Some(Direct::Allow)
                && !settings(app)
                    .iter()
                    .any(|(_, setting)| *setting == Some(true))
            {
                continue;
            }
            let target = self.pins.entry(app.pattern.clone()).or_insert_with(|| {
                previous
                    .remove(&app.pattern)
                    .unwrap_or_else(|| identity::resolve(&app.pattern))
            });
            let Some(image) = target else { continue };
            let basename = image.path.rsplit('/').next().unwrap_or_default();
            for (access, setting) in settings(app) {
                if setting != Some(true)
                    || denied.iter().any(|(scope, pattern)| {
                        *scope == access
                            && (pattern == &app.pattern
                                || pattern == &image.path
                                || pattern == basename)
                    })
                {
                    continue;
                }
                if access == Access::Panel {
                    self.panel_control.push(app.pattern.clone());
                } else {
                    grants.push((access, image.clone()));
                }
            }
        }

        // Only a provisioned test build can enable its private benchmark driver.
        if let Some(image) = stilra_sys::fixture_var!("WM_TEST_VIRTUAL_INPUT")
            .and_then(|path| path.into_string().ok())
            .filter(|path| path.starts_with('/'))
            .and_then(|path| identity::resolve(&path))
        {
            grants.push((Access::VirtualInput, image));
        }
        *self.grants.0.write().unwrap_or_else(|e| e.into_inner()) = grants;
    }
}

fn approved(client: &Client, access: Access) -> bool {
    let Some(origin) = client
        .get_data::<Origin>()
        .filter(|origin| origin.sandbox.is_none())
    else {
        return false;
    };
    let Ok(grants) = origin.grants.0.read() else {
        return false;
    };
    grants.iter().any(|(scope, image)| {
        *scope == access && image.path == origin.exe && Some(image) == origin.image()
    })
}

pub(crate) fn virtual_input(client: &Client) -> bool {
    approved(client, Access::VirtualInput)
}

pub(crate) fn can_inject(state: &crate::state::State, object: &impl Resource) -> bool {
    !state.session.greeter
        && !state.session.lock.locked()
        && object.client().as_ref().is_some_and(virtual_input)
}

pub(crate) fn can_use_method(object: &impl Resource) -> bool {
    object
        .client()
        .is_some_and(|client| approved(&client, Access::InputMethod))
}

fn png_writer(client: &Client) -> bool {
    client.get_data::<Origin>().is_some_and(|origin| {
        origin.role == super::ClientRole::PngWriter
            && origin.sandbox.is_none()
            && origin.image().is_some()
    })
}

pub(crate) fn clipboard(client: &Client) -> bool {
    approved(client, Access::Clipboard) || png_writer(client)
}

pub(crate) fn can_manage(object: &impl Resource) -> bool {
    object
        .client()
        .is_some_and(|client| approved(&client, Access::Clipboard))
}

/// Managed screenshot clients can only publish a PNG, never subscribe or clear.
pub(crate) fn can_publish(object: &impl Resource, mime: &str) -> bool {
    object.client().is_some_and(|client| {
        approved(&client, Access::Clipboard) || (mime == "image/png" && png_writer(&client))
    })
}

impl super::Origin {
    /// Only set on the public socket while the notifications companion's child PID is held by wm.
    pub(crate) fn identify_notifications(&mut self, pid: Option<u32>) {
        if pid.is_some() && self.pid == pid {
            self.role = super::ClientRole::Notifications;
        }
    }

    /// The launched notifications daemon: it may only receive `notification_hold`.
    pub(crate) fn is_notifications(&self, pid: Option<u32>) -> bool {
        self.role == super::ClientRole::Notifications && self.pid == pid && self.sandbox.is_none()
    }
}
