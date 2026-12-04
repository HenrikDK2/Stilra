use std::{
    io::{self, Read},
    os::unix::net::UnixStream,
};

pub(super) struct Notice {
    fd: UnixStream,
    line: [u8; 8],
    used: usize,
}

impl Notice {
    pub fn new(fd: UnixStream) -> io::Result<Self> {
        fd.set_nonblocking(true)?;
        Ok(Self {
            fd,
            line: [0; 8],
            used: 0,
        })
    }

    pub fn complete(&mut self, number: &[u8]) -> io::Result<bool> {
        let n = match self.fd.read(&mut self.line[self.used..]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(false);
            }

            other => other?,
        };

        self.used += n;
        let line = &self.line[..self.used];

        if line.strip_suffix(b"\n") == Some(number) {
            return Ok(true);
        }

        if number.starts_with(line) {
            return Ok(false);
        }

        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Xwayland displayfd notification",
        ))
    }
}
