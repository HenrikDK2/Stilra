//! Kernel random bytes for callers that do not need filesystem operations.

use std::io;

pub use stilra_sys::random::fill;

/// `N` random bytes.
pub fn bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut buffer = [0; N];
    fill(&mut buffer)?;

    Ok(buffer)
}
