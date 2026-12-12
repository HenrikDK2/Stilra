//! Shared authorization for privileged seat protocols. Wayland global filters
//! have no State reference, so existing clients share the current grant list.
use super::{Image, Origin, Policy, identity};
use std::sync::{Arc, RwLock};
use wayland_server::{Client, Resource};
use wm_core::config::{App, Direct};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    VirtualInput,
    Clipboard,
    InputMethod,
}

#[derive(Default, Clone)]
pub(super) struct Grants(Arc<RwLock<Vec<(Access, Image)>>>);

impl Policy {
    pub(super) fn configure_grants(&mut self, apps: &[App]) {
        let mut previous = std::mem::take(&mut self.pins);
        let mut grants = Vec::new();
        for app in apps {
            if !app.panel_control
                && app.share_direct != Some(Direct::Allow)
                && !app.virtual_input
                && !app.clipboard_control
                && !app.input_method
            {
                continue;
            }
            let target = self.pins.entry(app.pattern.clone()).or_insert_with(|| {
                previous
                    .remove(&app.pattern)
                    .unwrap_or_else(|| identity::resolve(&app.pattern))
            });
            let Some(image) = target else { continue };
            if app.input_method {
                grants.push((Access::InputMethod, image.clone()));
            }
            if app.clipboard_control {
                grants.push((Access::Clipboard, image.clone()));
            }
            if app.virtual_input {
                grants.push((Access::VirtualInput, image.clone()));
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
    !state.greeter
        && !state.session_lock.locked()
        && object.client().as_ref().is_some_and(virtual_input)
}

pub(crate) fn can_use_method(object: &impl Resource) -> bool {
    object
        .client()
        .is_some_and(|client| approved(&client, Access::InputMethod))
}

fn png_writer(client: &Client) -> bool {
    client.get_data::<Origin>().is_some_and(|origin| {
        origin.png_writer && origin.sandbox.is_none() && origin.image().is_some()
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
