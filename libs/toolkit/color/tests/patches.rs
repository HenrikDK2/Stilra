use stilra_color::{
    ColorDescription, Input, Luminance, MasteringDisplay, Options, Primaries, Transfer, Transform,
};

fn pq(peak: f32) -> ColorDescription {
    let sdr = ColorDescription::default();
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            max: peak,
            ..sdr.luminance
        },
        ..sdr
    }
}

fn hdr() -> ColorDescription {
    ColorDescription {
        mastering: Some(MasteringDisplay {
            primaries: Primaries::DisplayP3,
            min: 0.,
            max: 1000.,
        }),
        ..pq(4000.)
    }
}

/// Knuth's multiplicative hashes, used to fill rows with mixed pixels.
const PIXEL_HASH: u32 = 2654435761;
/// Benchmark frame size (5120x1440).
const FRAME_WIDTH: usize = 5120;
const FRAME_HEIGHT: usize = 1440;

fn sdr_to_pq() -> Transform {
    Transform::new(&ColorDescription::default(), &pq(600.), Options::default())
}

fn hdr_to_pq() -> Transform {
    Transform::new(&hdr(), &pq(600.), Options::default())
}

#[path = "patches/pool.rs"]
mod pool;
