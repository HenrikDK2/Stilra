//! Navigation, pathbar, grid/thumbnail orchestration, painting, search, and sidebar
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

pub mod grid;
pub mod navigation;
pub mod paint;
pub mod pathbar;
pub mod search;
pub mod sidebar;

pub use files_app_state::{App, Host};

pub mod prelude {
    pub use crate::{
        grid::{
            GridImpl,
            expand::GridExpandImpl,
            thumbnails::{ThumbnailsImpl, video::VideoImpl},
        },
        navigation::{
            NavigationImpl,
            folder_sizes::{FolderSizesImpl, apply::FolderSizeApplyImpl},
            metadata::MetadataImpl,
            size_cache::SizeCacheImpl,
        },
        paint::{PaintImpl, idle::IdleMemoryImpl},
        pathbar::{PathBarImpl, query::PathQueryImpl},
        search::SearchImpl,
        sidebar::{
            SidebarImpl, bookmarks_drag::BookmarksDragImpl, bookmarks_glue::BookmarksGlueImpl,
            devices_glue::DevicesGlueImpl,
        },
    };
}

#[expect(
    unused_imports,
    reason = "internal module re-export facade for crate submodules"
)]
pub(crate) mod app {
    pub use crate::{grid, navigation, paint, pathbar, search, sidebar};
    pub use files_app_state::{
        App, Host, Trace, input, instance, menu, mounts, next_token, viewer, wayland, window,
    };
    pub use files_dialogs::{self as ops_ui, flash, layout};
    pub use files_menu::{self as bindings, Command, MenuKind};
    pub use files_network_ui as network;
    pub use files_picker as picker;
    pub use files_view::{filter, list, theme, viewport};
}
