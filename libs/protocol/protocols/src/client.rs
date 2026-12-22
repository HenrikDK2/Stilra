//! Client bindings.

/// `wm_share_v1`: the portal's private connection to wm.
pub mod share {
    use ::wayland_client;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        wayland_scanner::generate_interfaces!("xml/wm-share-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/wm-share-v1.xml");
}

/// `wm_panel_v1`: the panel's private connection to wm.
pub mod panel {
    use super::share::wm_share_session_v1;
    use ::wayland_client;
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_token_v1;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        use super::super::share::__interfaces::*;
        use wayland_protocols::xdg::activation::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("xml/wm-panel-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/wm-panel-v1.xml");
}

/// `wm_monitors_v1`: which monitor is the primary one, for the lock and login screens.
pub mod monitors {
    use ::wayland_client;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        wayland_scanner::generate_interfaces!("xml/wm-monitors-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/wm-monitors-v1.xml");
}

/// `wm_share_launcher_v1`: public global used by `wm-portal --ensure`.
pub mod share_launcher {
    use ::wayland_client;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        wayland_scanner::generate_interfaces!("xml/wm-share-launcher-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/wm-share-launcher-v1.xml");
}

/// KDE blur.
pub mod blur {
    use ::wayland_client;
    use wayland_client::protocol::*;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("xml/blur.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/blur.xml");
}

/// `stilra_test_control_v1`: tier-2 journey control (compositor side: `testing` builds).
pub mod test_control {
    use ::wayland_client;

    #[doc(hidden)]
    pub mod __interfaces {
        #![allow(
            unused_imports,
            reason = "scanner-generated interface modules import the whole set"
        )]
        wayland_scanner::generate_interfaces!("xml/stilra-test-control-v1.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("xml/stilra-test-control-v1.xml");
}
