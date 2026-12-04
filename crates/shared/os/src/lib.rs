//! Small OS helpers every app needs: XDG base directories, atomic file
//! writes and random bytes. Standard library only.
//!
//! ```no_run
//! use shared_os::{random, xdg, AtomicWrite};
//!
//! let path = xdg::config_home().unwrap().join("app/config");
//! AtomicWrite::new(&path).mode(0o600).write(b"key = value\n").unwrap();
//!
//! let token = random::hex(8).unwrap();
//! assert_eq!(token.len(), 16);
//! ```

mod atomic;
pub mod random;
pub mod xdg;

pub use atomic::AtomicWrite;
