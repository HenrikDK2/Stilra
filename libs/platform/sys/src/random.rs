//! Kernel random bytes via `getrandom(2)`.

use std::{ffi::c_void, io};

unsafe extern "C" {
    fn getrandom(buf: *mut c_void, buflen: usize, flags: u32) -> isize;
}

/// Fill `buffer` with random bytes from the kernel CSPRNG.
///
/// Retries on `EINTR` and loops on short reads.
pub fn fill(mut buffer: &mut [u8]) -> io::Result<()> {
    while !buffer.is_empty() {
        // SAFETY: `buffer` is valid for writes of `buffer.len()` bytes.
        let n = unsafe { getrandom(buffer.as_mut_ptr().cast(), buffer.len(), 0) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "getrandom returned zero bytes",
            ));
        }
        buffer = &mut buffer[n as usize..];
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn fill_handles_empty_and_large_buffers() {
        fill(&mut []).unwrap();

        let mut buf = vec![0u8; 512];
        fill(&mut buf).unwrap();
        assert!(buf.iter().any(|&b| b != 0));
    }
}
