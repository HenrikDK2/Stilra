mod browse;
mod input;
mod lan;
mod notification;
mod pointer;
mod refresh;
mod scroll;
mod service;
mod sharing;

use std::ops::{Deref, DerefMut};

use stilra_app::system_bus::SystemHandle;

pub(super) use files_network_ui::{
    Active, Dialog, Focus, Phase, Target, discovery, is_address, layout, mount, omit_known_servers,
    status,
};

use super::App;

#[derive(Default)]
pub(super) struct Network {
    pub ui: files_network_ui::Network,
    pub service: Option<SystemHandle<'static, App, mount::MountService>>,
    pub lan: Option<SystemHandle<'static, App, stilra_network_client::Network>>,
    pub owners: Option<sharing::Owners>,
}

impl Deref for Network {
    type Target = files_network_ui::Network;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.ui
    }
}

impl DerefMut for Network {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ui
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        if let Some(service) = &self.service
            && let Err(error) = service.command(|mount, bus| mount.cancel(bus, self.ui.token))
        {
            stilra_log::info!("network", "mount cancel on drop failed: {error}");
        }
    }
}

#[cfg(test)]
#[test]
fn smb_input_bypasses_local_completion_without_changing_local_paths() {
    use std::path::Path;
    use stilra_app::ui::TextEdit;

    let mut pathbar = crate::app::pathbar::PathBar::default();

    for address in ["smb://server/share", "SMB://server", " smb://server "] {
        pathbar.edit = Some(TextEdit::new(address.into(), 0));
        assert!(is_address(address));
        assert!(!pathbar.can_complete(Path::new("/tmp")));
    }

    pathbar.edit = Some(TextEdit::new("/tmp/smb-folder".into(), 0));
    assert!(pathbar.can_complete(Path::new("/tmp")));
    assert!(!is_address("/tmp/smb://server"));
}
