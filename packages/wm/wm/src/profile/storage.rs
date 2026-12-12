//! Per-owner logical sizes, independent of residency and deferred device releases.
use crate::state::Surface;
use stilra_trace::profile;

#[derive(Clone, Copy)]
pub(crate) enum Read {
    Close = 1,
    Capture,
    Preview,
    Corners,
    Scale,
    Hdr,
    Shm,
    Replacement,
    Renderer,
}

pub(crate) fn read(surface: &Surface, seq: u64, cause: Read) -> Option<profile::Span> {
    profile::span!(
        "texture-request",
        [
            surface.id.into(),
            surface.commit_generation,
            seq,
            cause as u64
        ]
    )
}

#[derive(Clone, Copy)]
pub(crate) enum Change {
    Commit = 1,
    Hide,
    Show,
    Detach,
    RoleLoss,
    Destroy,
    Scale,
    Sample,
    Restore,
}

pub(crate) fn backing(s: &Surface, change: Change) {
    profile::observe(false, || {
        let main = s.pixels.len() as u64;
        let parked = s.scaling.other.as_ref().map_or(0, |p| p.pixels.len()) as u64;
        let reader = s
            .scaling
            .gpu_pixels
            .as_ref()
            .and_then(|c| c.get())
            .map_or(0, |p| p.len()) as u64;
        let flags = change as u64
            | u64::from(s.mapped) << 8
            | u64::from(s.lazy) << 9
            | u64::from(s.scaling.placement.is_some()) << 10
            | u64::from(s.dma.current.is_some()) << 11;
        if reader != 0 {
            profile::instant!(
                "reader-storage",
                [s.id.into(), reader, flags, s.map_generation]
            );
        }
        Some((
            "surface-storage",
            [s.id.into(), main, parked, flags | (s.map_generation << 16)],
        ))
    });
}
