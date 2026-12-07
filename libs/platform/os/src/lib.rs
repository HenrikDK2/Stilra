//! Small OS helpers every app needs: XDG base directories, atomic file
//! writes, random bytes and the test time scale. Standard library only.
//!
//! ```no_run
//! use stilra_os::{random, xdg, AtomicWrite};
//!
//! let path = xdg::config_home().unwrap().join("app/config");
//! AtomicWrite::new(&path).mode(0o600).write(b"key = value\n").unwrap();
//!
//! let token = random::hex(8).unwrap();
//! assert_eq!(token.len(), 16);
//! ```

pub mod archive;
mod atomic;
pub mod file_tree;
pub mod file_uri;
pub mod file_usage;
pub mod filename;
pub mod mountinfo;
pub mod permissions;
pub mod random;
pub mod time;
pub mod usage;
pub mod xdg;

pub use atomic::{AtomicWrite, PreparedWrite};

/// Read a fixture override only inside a system provisioned for headless tests.
pub fn fixture_var(name: &str) -> Option<std::ffi::OsString> {
    let value = std::env::var_os(name)?;
    std::path::Path::new("/etc/stilra/headless-fixtures")
        .is_file()
        .then_some(value)
}
