#![forbid(unsafe_code)]

mod flows {
    pub mod backpressure;
    pub mod clipboard;
    pub mod managed_window;
    pub mod metadata;
    pub mod window_policy;
}

mod support;

use std::io;
use support::private;

#[test]
fn managed_window() -> io::Result<()> {
    private("managed_window", true, flows::managed_window::run)
}

#[test]
fn window_policy() -> io::Result<()> {
    private("window_policy", true, flows::window_policy::run)
}

#[test]
fn metadata() -> io::Result<()> {
    private("metadata", false, flows::metadata::run)
}

#[test]
fn clipboard() -> io::Result<()> {
    private("clipboard", false, flows::clipboard::run)
}

#[test]
fn backpressure() -> io::Result<()> {
    private("backpressure", true, flows::backpressure::run)
}
