//! Hand one generated Samba password to `smbpasswd -s`, which reads it twice.

use std::io::{self, Read, Write};
use stilra_samba_admin::Error;
use stilra_sys::secret;

// smbpasswd -s reads each reply into a 256-byte fstring, including LF and NUL.
const MAX_BYTES: usize = 254;

struct Line([u8; MAX_BYTES + 2]);

impl Drop for Line {
    fn drop(&mut self) {
        secret::erase(&mut self.0);
    }
}

impl Line {
    fn read(&mut self, mut reader: impl Read) -> Result<&[u8], Error> {
        let mut used = 0;
        while used < self.0.len() {
            let count = reader
                .read(&mut self.0[used..])
                .map_err(|_| Error::Invalid)?;
            if count == 0 {
                break;
            }
            used += count;
        }

        let bytes = self.0[..used].strip_suffix(b"\n").ok_or(Error::Invalid)?;
        if bytes.is_empty()
            || bytes.len() > MAX_BYTES
            || std::str::from_utf8(bytes)
                .map_err(|_| Error::Invalid)?
                .chars()
                .any(char::is_control)
        {
            return Err(Error::Invalid);
        }
        Ok(bytes)
    }
}

pub(super) fn replacement(input: impl Read) -> Result<io::PipeReader, Error> {
    let mut line = Line([0; MAX_BYTES + 2]);
    let password = line.read(input)?;
    let (reader, mut writer) = io::pipe().map_err(|_| Error::Failed)?;
    for _ in 0..2 {
        writer
            .write_all(password)
            .and_then(|()| writer.write_all(b"\n"))
            .map_err(|_| Error::Failed)?;
    }
    Ok(reader)
}

#[cfg(test)]
mod tests;
