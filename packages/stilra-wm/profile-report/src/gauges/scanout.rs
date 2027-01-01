//! KMS scanout swapchain counters: images now, grow events and frames that found no free image.
//! The backend only counts; nothing here changes what it does.
use std::{
    io::{self, Write},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

static IMAGES: AtomicU64 = AtomicU64::new(0);
static GROWS: AtomicU64 = AtomicU64::new(0);
static NO_FREE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub images: u64,
    pub grow_events: u64,
    pub no_free_frames: u64,
}

/// The swapchain now holds `images` images.
pub fn images(images: usize) {
    IMAGES.store(images as u64, Relaxed);
}

/// The chain grew by one image.
pub fn grew() {
    GROWS.fetch_add(1, Relaxed);
}

/// A frame found every image busy.
pub fn no_free_image() {
    NO_FREE.fetch_add(1, Relaxed);
}

/// Start a fresh observation window. Image count is current state.
pub fn reset() {
    GROWS.store(0, Relaxed);
    NO_FREE.store(0, Relaxed);
}

pub fn read() -> Counts {
    Counts {
        images: IMAGES.load(Relaxed),
        grow_events: GROWS.load(Relaxed),
        no_free_frames: NO_FREE.load(Relaxed),
    }
}

/// `"scanout":{"images":…,"grow_events":…,"no_free_image_frames":…}`
pub fn write(out: &mut impl Write, counts: Counts) -> io::Result<()> {
    write!(
        out,
        r#""scanout":{{"images":{},"grow_events":{},"no_free_image_frames":{}}}"#,
        counts.images, counts.grow_events, counts.no_free_frames
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn counters_read_back_and_format() {
        images(2);
        grew();
        no_free_image();
        no_free_image();

        let counts = read();

        assert_eq!(counts.images, 2);
        assert!(counts.grow_events >= 1);
        assert!(counts.no_free_frames >= 2);
        reset();
        assert_eq!(
            read(),
            Counts {
                images: 2,
                ..Counts::default()
            }
        );

        let mut out = Vec::new();
        write(
            &mut out,
            Counts {
                images: 3,
                grow_events: 1,
                no_free_frames: 4,
            },
        )
        .unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#""scanout":{"images":3,"grow_events":1,"no_free_image_frames":4}"#
        );
    }
}
