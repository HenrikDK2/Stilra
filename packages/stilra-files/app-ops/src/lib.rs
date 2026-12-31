//! File operations, context menus, properties, open-with, flash, and embedded viewer
//! controller logic for `stilra-files` on top of `files-app-state::App<D>`.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod flash;
pub mod menu;
pub mod open_with;
pub mod ops_ui;
pub mod properties;
pub mod viewer;

pub use files_app_state::{App, Host};

pub mod prelude {
    pub use crate::{
        flash::FlashImpl,
        menu::{
            keys::MenuKeysImpl, kinds::MenuKindsImpl, run::MenuRunImpl, submenu::MenuSubmenuImpl,
        },
        open_with::OpenWithImpl,
        ops_ui::{
            OpsUiImpl,
            compress::{CompressImpl, input::CompressInputImpl},
            creation::CreationImpl,
            dialog::{OpsDialogImpl, confirm::DialogConfirmImpl},
            extract::{
                ExtractImpl, folder::ExtractFolderImpl, keys::ExtractKeysImpl,
                probe::ExtractProbeImpl,
            },
            names::NamesImpl,
            queue::QueueImpl,
            trash_drop::TrashDropImpl,
        },
        properties::PropertiesImpl,
        viewer::ViewerImpl,
    };
}

#[expect(
    unused_imports,
    reason = "internal module re-export facade for crate submodules"
)]
pub(crate) mod app {
    pub use crate::{flash, menu, open_with, ops_ui, properties, viewer};
    pub use files_app_state::{
        App, Host, Trace, input, instance, mounts, next_token, pathbar, wayland, window,
    };
    pub use files_dialogs::layout;
    pub use files_menu::bindings;
    pub use files_navigation as navigation;
    pub use files_sidebar as sidebar;
    pub use files_view::{filter, grid, list, theme};
}
