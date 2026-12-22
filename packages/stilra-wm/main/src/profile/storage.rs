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

pub(crate) fn visibility(surface: &Surface, visible: bool) {
    if surface.rect.is_some() != visible {
        backing(surface, if visible { Change::Show } else { Change::Hide });
    }
}

pub(crate) fn backing(surface: &Surface, change: Change) {
    profile::observe(false, || {
        let main = surface.image.pixels.backing_len() as u64;
        let parked = surface.scaling.other.as_ref().map_or(0, |p| p.pixels.len()) as u64;
        let reader = surface
            .scaling
            .gpu_pixels
            .as_ref()
            .and_then(|c| c.get())
            .map_or(0, |p| p.len()) as u64;
        let flags = change as u64
            | u64::from(surface.mapped) << 8
            | u64::from(surface.image.upload.lazy) << 9
            | u64::from(surface.scaling.placement.is_some()) << 10
            | u64::from(surface.dma.current.is_some()) << 11;
        if reader != 0 {
            profile::instant!(
                "reader-storage",
                [surface.id.into(), reader, flags, surface.map_generation]
            );
        }
        Some((
            "surface-storage",
            [
                surface.id.into(),
                main,
                parked,
                flags | (surface.map_generation << 16),
            ],
        ))
    });
}

/// Publish the host stages after the download has completed or retained its endpoints.
pub(crate) fn download(
    span: &mut profile::Span,
    id: u32,
    success: bool,
    timing: stilra_sys_vulkan::vk::TextureReadTiming,
) {
    let outcome = if success { 1 } else { 2 };
    let route = if timing.staging.is_some() {
        2
    } else if timing.import.is_some() {
        1
    } else {
        0
    };
    span.set_arg(2, outcome);
    span.set_arg(3, route);
    for (stage, interval) in [
        (1, timing.previous),
        (2, timing.allocation),
        (3, timing.import),
        (4, timing.staging),
        (5, timing.record),
        (6, timing.queue),
        (7, timing.export),
        (8, timing.fence),
        (9, timing.copy),
        (10, timing.overlay),
    ] {
        if let Some(time) = interval
            && let Some(duration) = time.end.checked_sub(time.start)
        {
            profile::interval(
                "texture-stage",
                time.start,
                duration,
                [id.into(), route, stage, outcome],
            );
        }
    }
}
