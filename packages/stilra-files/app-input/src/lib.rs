//! Pointer/keyboard input, marquee selection, header/column/sidebar gestures,
//! network/sharing dialogs, and file-picker input controllers for `stilra-files`.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod input;
pub mod network;
pub mod picker;

pub use files_app_state::{App, Host};

pub mod prelude {
    pub use crate::{
        input::{
            InputImpl,
            details::DetailsInputImpl,
            dialog_move::DialogMoveImpl,
            feedback::FeedbackImpl,
            focus::FocusImpl,
            focus_loss::FocusLossImpl,
            item_click::ItemClickImpl,
            keys::{KeysImpl, text::KeysTextImpl},
            marquee::{MarqueeImpl, edge::MarqueeEdgeImpl},
            modal::ModalInputImpl,
            pointer::{PointerImpl, context::ContextMenuImpl},
            scrolling::ScrollingImpl,
            sidebar_grip::SidebarGripImpl,
        },
        network::{
            browse::NetworkBrowseImpl, input::NetworkInputImpl, lan::LanImpl,
            notification::NetworkNotificationImpl, pointer::NetworkPointerImpl,
            refresh::NetworkRefreshImpl, scroll::NetworkScrollImpl, service::NetworkServiceImpl,
            sharing::SharingImpl,
        },
        picker::input::{PickerInputImpl, key::PickerKeyImpl},
    };
}

#[expect(
    unused_imports,
    reason = "internal module re-export facade for crate submodules"
)]
pub(crate) mod app {
    pub use crate::{input, network, picker};
    pub use files_app_state::{
        App, Host, Trace, instance, menu, mounts, next_token, pathbar, wayland, window,
    };
    pub use files_dialogs::{self as ops_ui, flash, layout};
    pub use files_menu::{self as bindings, Command, MenuKind};
    pub use files_navigation as navigation;
    pub use files_sidebar as sidebar;
    pub use files_view::{click, filter, grid, list, theme};
}
