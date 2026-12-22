//! Generated bindings for wm's private and extra Wayland protocols, scanned once here so
//! editing the compositor never re-expands them. Enable `server` for the compositor side and
//! `client` for the connecting side; each side has one module per protocol:
//! `share` (`wm_share_v1`), `panel` (`wm_panel_v1`), `monitors` (`wm_monitors_v1`),
//! `share_launcher`, `blur` (KDE) and `test_control` (`stilra_test_control_v1`). The XML lives in `xml/`.

// The scanner macros do not register the XML as a build input; including it makes cargo
// rebuild the bindings when a protocol changes.
const _: [&[u8]; 6] = [
    include_bytes!("../xml/wm-share-v1.xml"),
    include_bytes!("../xml/wm-panel-v1.xml"),
    include_bytes!("../xml/wm-monitors-v1.xml"),
    include_bytes!("../xml/wm-share-launcher-v1.xml"),
    include_bytes!("../xml/blur.xml"),
    include_bytes!("../xml/stilra-test-control-v1.xml"),
];

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;
