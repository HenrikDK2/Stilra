pub mod browse;
pub mod input;
pub mod lan;
pub mod notification;
pub mod pointer;
pub mod refresh;
pub mod scroll;
pub mod service;
pub mod sharing;

pub use files_app_state::{App, Host, network::Network};
pub use files_network_ui::{
    Active, Dialog, Focus, Phase, Target, discovery, is_address, layout, mount, omit_known_servers,
    status,
};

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
