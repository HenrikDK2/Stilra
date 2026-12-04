#![forbid(unsafe_code)]

mod inflate;

pub type Error = &'static str;

mod jpeg;
mod png;
mod pnm;

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Straight alpha, 0xAARRGGBB.
    pub pixels: Vec<u32>,
}

fn spawn_worker<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    work: Box<dyn FnOnce() + Send + 'scope>,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, ()>> {
    std::thread::Builder::new().spawn_scoped(scope, work)
}

fn dimensions(w: usize, h: usize) -> Result<usize, Error> {
    w.checked_mul(h)
        .filter(|&n| n != 0 && n <= 64 * 1024 * 1024)
        .ok_or("unsupported image dimensions")
}

pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png::decode(&bytes[8..])
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg::decode(bytes)
    } else {
        pnm::decode(bytes)
    }
}

mod scale;
pub use scale::{Mode, render};
