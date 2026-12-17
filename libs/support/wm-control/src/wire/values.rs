//! The value encoding: little-endian integers, length-prefixed strings and lists, a tag
//! byte for options and enums.

use std::{collections::BTreeSet, io, path::PathBuf, sync::Mutex};

pub(super) fn invalid(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("journey-wm wire: bad {what}"),
    )
}

/// An encoded message under construction.
#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        (bytes.len() as u64).put(self);
        self.0.extend_from_slice(bytes);
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// A received payload being decoded.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> io::Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| invalid("length"))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;

        Ok(taken)
    }

    pub fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }

    pub fn bytes(&mut self) -> io::Result<&'a [u8]> {
        let count = usize::try_from(u64::get(self)?).map_err(|_| invalid("length"))?;
        self.take(count)
    }

    /// Fails when bytes are left over.
    pub fn finish(&self) -> io::Result<()> {
        if self.at == self.bytes.len() {
            Ok(())
        } else {
            Err(invalid("trailing bytes"))
        }
    }
}

/// A value with an encoding.
pub trait Wire: Sized {
    fn put(&self, out: &mut Writer);
    fn get(input: &mut Reader<'_>) -> io::Result<Self>;
}

macro_rules! number {
    ($($type:ty),*) => {$(
        impl Wire for $type {
            fn put(&self, out: &mut Writer) {
                out.0.extend_from_slice(&self.to_le_bytes());
            }

            fn get(input: &mut Reader<'_>) -> io::Result<Self> {
                Ok(<$type>::from_le_bytes(input.array()?))
            }
        }
    )*};
}

number!(u8, u16, u32, u64, i32, f64);

impl Wire for () {
    fn put(&self, _: &mut Writer) {}

    fn get(_: &mut Reader<'_>) -> io::Result<Self> {
        Ok(())
    }
}

impl Wire for bool {
    fn put(&self, out: &mut Writer) {
        out.u8(u8::from(*self));
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        match input.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("bool")),
        }
    }
}

impl Wire for usize {
    fn put(&self, out: &mut Writer) {
        (*self as u64).put(out);
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        usize::try_from(u64::get(input)?).map_err(|_| invalid("usize"))
    }
}

impl Wire for String {
    fn put(&self, out: &mut Writer) {
        out.bytes(self.as_bytes());
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        String::from_utf8(input.bytes()?.to_vec()).map_err(|_| invalid("string"))
    }
}

impl Wire for PathBuf {
    fn put(&self, out: &mut Writer) {
        out.bytes(self.as_os_str().as_encoded_bytes());
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        use std::os::unix::ffi::OsStrExt;
        Ok(std::ffi::OsStr::from_bytes(input.bytes()?).into())
    }
}

/// Animation kinds are a handful of compositor constants; each distinct name is leaked
/// once so decoded states keep the `&'static str` the fixture reports.
impl Wire for &'static str {
    fn put(&self, out: &mut Writer) {
        out.bytes(self.as_bytes());
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let name = std::str::from_utf8(input.bytes()?).map_err(|_| invalid("name"))?;
        let mut names = NAMES.lock().unwrap_or_else(|error| error.into_inner());

        if let Some(known) = names.get(name) {
            return Ok(known);
        }

        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.insert(leaked);

        Ok(leaked)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Writer) {
        match self {
            None => out.u8(0),
            Some(value) => {
                out.u8(1);
                value.put(out);
            }
        }
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        match input.u8()? {
            0 => Ok(None),
            1 => Ok(Some(T::get(input)?)),
            _ => Err(invalid("option")),
        }
    }
}

impl<T: Wire, E: Wire> Wire for Result<T, E> {
    fn put(&self, out: &mut Writer) {
        match self {
            Ok(value) => {
                out.u8(0);
                value.put(out);
            }
            Err(error) => {
                out.u8(1);
                error.put(out);
            }
        }
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        match input.u8()? {
            0 => Ok(Ok(T::get(input)?)),
            1 => Ok(Err(E::get(input)?)),
            _ => Err(invalid("result")),
        }
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Writer) {
        self.len().put(out);
        self.iter().for_each(|value| value.put(out));
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        let count = usize::get(input)?;
        // Each element takes at least one byte: a bad count fails before allocating.
        if count > input.bytes.len() - input.at {
            return Err(invalid("list length"));
        }
        (0..count).map(|_| T::get(input)).collect()
    }
}

impl<T: Wire + Copy + Default, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Writer) {
        self.iter().for_each(|value| value.put(out));
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        let mut array = [T::default(); N];

        for slot in &mut array {
            *slot = T::get(input)?;
        }

        Ok(array)
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Writer) {
        self.0.put(out);
        self.1.put(out);
    }

    fn get(input: &mut Reader<'_>) -> io::Result<Self> {
        Ok((A::get(input)?, B::get(input)?))
    }
}
