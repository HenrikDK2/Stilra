//! Small OS helpers every app needs: XDG base directories, atomic file
//! writes, random bytes and the test time scale. Standard library only.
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

pub mod archive;
#[cfg(test)]
mod atomic;
pub mod base64;
pub mod file_tree;
pub use stilra_file_uri as file_uri;
pub mod file_usage;
pub mod filename;
mod hex;
pub mod mountinfo;
pub mod permissions;
pub mod programs;
pub mod random;
pub mod sha256;
pub mod usage;

pub use stilra_os_api::{AtomicWrite, PreparedWrite, private_socket, time, xdg};
