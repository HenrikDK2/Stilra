//! Service fakes for journeys and integration tests, replacing the Python peers.
//!
//! | Python (the retired Python journey suite) | Module | Cases |
//! |---|---|---|
//! | `files_udisks_peer.py` | [`udisks`] | files-removable |
//! | `pulse_case.py` | [`pulse`] | volume keys, microphone, panel-dashboard, dock |
//! | greetd socket in `greeter_cases.py` | [`greetd`] | greeter login, session choice |
//! | authority and logind in `polkit_cases.py` | [`polkit`] | polkit dialog |
//! | `keyring_mock.py` | [`keyring`] | nm-secret VPN prompts |
//! | `keyring_prompt.py` bus half | [`prompter`] | keyring-prompt |
//! | `Exchange` in `keyring_prompt.py` | [`exchange`] | keyring-prompt |
//! | `x11_*.py` raw X11 clients | [`x11_clients`] | xwayland-*, windows |
//! | raw X11 clipboard owner and paste client | [`x11_clipboard`] | xwayland_clipboard |
//! | Firefox Ctrl+S in `file_chooser.py` | [`filechooser`] | file-chooser |
//! | foot, zenity, firefox windows | [`wl_window`] | app-id windows in dock, tiling, focus cases |
//! | none | [`logind`] | a compositor on a real DRM device in a guest (nix/tests/monitors.nix) |
//! | NetworkManager side of `network_secrets.py` | [`netsecrets`] | nm-secret VPN prompts |
//!
//! [`udisks`] runs on a [`runner::Service`] thread; [`runner::start`] returns once every name is
//! owned. [`pulse`] and [`greetd`] serve a Unix socket. The scripted fakes work over a
//! [`bus::Peer`] on the test's thread, which the test may move to a thread of its own. Waits
//! block on readiness only; none sleep. The binary `stilra-fakes` serves
//! [`pulse`], zerotier, stress dialogs and `wl_window` to the stress run, and [`logind`] to
//! the monitor test.

pub mod bus;
#[cfg(feature = "polkit")]
pub mod exchange;
pub mod filechooser;
pub mod greetd;
#[cfg(feature = "polkit")]
pub mod keyring;
pub mod logind;
pub mod netsecrets;
pub mod polkit;
pub mod prompter;
pub mod pulse;
pub mod pulse_answer;
pub mod pulse_apps;
pub mod pulse_state;
pub mod pulse_wire;
pub mod runner;
pub mod udisks;
pub mod value;
pub mod wl_window;
pub mod x11;
pub mod x11_clients;
pub mod x11_clipboard;
pub mod zerotier;
