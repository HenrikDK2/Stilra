//! Window manager binary: I/O, protocols, devices, surfaces and the State they drive.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
fn main() -> std::process::ExitCode {
    wm::main()
}
