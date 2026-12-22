//! Xwayland journeys in one test binary, sharing the real-Xwayland helpers in `xwayland/`.
//! Cases are named `<file>::<case>`.

mod xwayland;

mod journey_xwayland;
mod journey_xwayland_clipboard;
mod journey_xwayland_clipboard_policy;
mod journey_xwayland_monitors;
mod journey_xwayland_present;
mod journey_xwayland_resources;
mod journey_xwayland_sizing;
