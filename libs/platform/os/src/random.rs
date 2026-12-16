//! Random bytes from the kernel (`/dev/urandom`).
//!
//! ```no_run
//! let seed = u64::from_ne_bytes(stilra_os::random::bytes().unwrap());
//! let id = stilra_os::random::hex(16).unwrap();
//! ```

use std::{
    fs::File,
    io::{self, Read},
};

/// Kernel random source.
const RANDOM_DEVICE: &str = "/dev/urandom";

/// Fill `buffer` with random bytes.
pub fn fill(buffer: &mut [u8]) -> io::Result<()> {
    File::open(RANDOM_DEVICE)?.read_exact(buffer)
}

/// `N` random bytes.
pub fn bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut buffer = [0; N];
    fill(&mut buffer)?;

    Ok(buffer)
}

/// Lowercase hex of `count` random bytes, `2 * count` characters.
pub fn hex(count: usize) -> io::Result<String> {
    let mut buffer = vec![0; count];
    fill(&mut buffer)?;

    Ok(crate::hex::lower(&buffer))
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_has_two_lowercase_digits_per_byte() {
        let text = super::hex(33).unwrap();
        assert_eq!(text.len(), 66);
        assert!(
            text.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
    }
}
