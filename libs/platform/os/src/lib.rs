//! Small OS helpers every app needs: XDG base directories, atomic file
//! writes, random bytes and the test time scale.
//!
//! ```text
//! use stilra_os::{random, xdg, AtomicWrite};
//!
//! let path = xdg::config_home().unwrap().join("app/config");
//! AtomicWrite::new(&path).mode(0o600).write(b"key = value\n").unwrap();
//!
//! let token = random::hex(8).unwrap();
//! assert_eq!(token.len(), 16);
//! ```

#[cfg(test)]
mod atomic;
pub mod programs;
pub mod usage;

pub use stilra_file_uri as file_uri;
pub use stilra_os_api::{
    AtomicWrite, PreparedWrite, StackBuf, base64, private_socket, random, sha256, time, xdg,
};
pub use stilra_os_files::{archive, file_tree, file_usage, filename, mountinfo, permissions};
