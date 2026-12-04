use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;

pub(super) fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

pub(super) fn number(out: &mut Vec<u8>, n: u32) {
    out.push(b'L');
    out.extend(n.to_be_bytes())
}

pub(super) fn string(out: &mut Vec<u8>, value: &str) {
    out.push(b't');
    out.extend(value.bytes());
    out.push(0)
}

pub(super) fn blob(out: &mut Vec<u8>, value: &[u8]) {
    out.push(b'x');
    out.extend((value.len() as u32).to_be_bytes());
    out.extend(value)
}

pub(super) struct Fields<'a>(pub &'a [u8]);
impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (item, rest) = self.0.split_at_checked(n).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(item)
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn tag(&mut self, expected: u8) -> io::Result<()> {
        if self.byte()? != expected {
            return Err(invalid());
        }
        Ok(())
    }

    fn raw(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn num(&mut self) -> io::Result<u32> {
        self.tag(b'L')?;
        self.raw()
    }

    pub fn text(&mut self) -> io::Result<Option<&'a str>> {
        match self.byte()? {
            b'N' => Ok(None),
            b't' => {
                let end = self.0.iter().position(|b| *b == 0).ok_or_else(invalid)?;
                let bytes = self.take(end + 1)?;
                Ok(Some(
                    std::str::from_utf8(&bytes[..end]).map_err(|_| invalid())?,
                ))
            }
            _ => Err(invalid()),
        }
    }

    pub fn fixed(&mut self, expected: u8, len: usize) -> io::Result<()> {
        self.tag(expected)?;
        self.take(len)?;
        Ok(())
    }

    pub fn channels(&mut self) -> io::Result<()> {
        self.tag(b'm')?;
        let n = self.byte()?;
        self.take(n.into())?;
        Ok(())
    }

    pub fn volume(&mut self) -> io::Result<Vec<u32>> {
        self.tag(b'v')?;
        let n = self.byte()?;
        if !(1..=32).contains(&n) {
            return Err(invalid());
        }
        (0..n).map(|_| self.raw()).collect()
    }

    pub fn boolean(&mut self) -> io::Result<bool> {
        match self.byte()? {
            b'1' => Ok(true),
            b'0' => Ok(false),
            _ => Err(invalid()),
        }
    }

    pub fn app_name(&mut self) -> io::Result<Option<String>> {
        self.tag(b'P')?;
        let mut app = None;
        while let Some(key) = self.text()? {
            let size = self.num()?;
            self.tag(b'x')?;
            if self.raw()? != size {
                return Err(invalid());
            }
            let data = self.take(size as usize)?;
            if key == "application.name"
                && let Some(s) = data
                    .strip_suffix(&[0])
                    .and_then(|v| std::str::from_utf8(v).ok())
            {
                app = Some(s.into())
            }
        }
        Ok(app)
    }
}

pub(super) struct Wire {
    pub socket: UnixStream,
    output: Vec<u8>,
    input: Vec<u8>,
    next: u32,
}

impl Wire {
    pub fn new(socket: UnixStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            output: vec![],
            input: vec![],
            next: 0,
        })
    }

    pub fn wants_write(&self) -> bool {
        !self.output.is_empty()
    }

    pub fn send(&mut self, cmd: u32, args: &[u8]) -> io::Result<u32> {
        let tag = self.next;
        self.next = self.next.wrapping_add(1);
        self.output.extend(((10 + args.len()) as u32).to_be_bytes());
        self.output.extend(u32::MAX.to_be_bytes());
        self.output.extend([0; 12]);
        number(&mut self.output, cmd);
        number(&mut self.output, tag);
        self.output.extend(args);
        self.flush()?;
        Ok(tag)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        while !self.output.is_empty() {
            match self.socket.write(&self.output) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.output.drain(..n);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn packets(&mut self) -> io::Result<Vec<Vec<u8>>> {
        self.flush()?;
        let mut packets = vec![];
        let mut buf = [0; 8192];
        loop {
            match self.socket.read(&mut buf) {
                Ok(0) if !packets.is_empty() => break,
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.input.extend(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
            let mut used = 0;
            while self.input.len() - used >= 20 {
                let frame = &self.input[used..];
                let size = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
                if size > 16 * 1024 * 1024 || frame[4..8] != [255; 4] || frame[16..20] != [0; 4] {
                    return Err(invalid());
                }
                if frame.len() < 20 + size {
                    break;
                }
                packets.push(frame[20..20 + size].to_vec());
                used += 20 + size;
            }
            self.input.drain(..used);
        }
        Ok(packets)
    }
}
