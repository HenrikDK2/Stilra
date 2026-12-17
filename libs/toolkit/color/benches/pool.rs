//! Row conversion of a 5120x1440 frame on the worker pool, by kernel, band height and worker
//! count. Run side by side with `just bench stilra-color`.

use stilra_color::{
    ColorDescription, Input, Luminance, MasteringDisplay, Options, Primaries, Transfer, Transform,
};
use stilra_microbench::{Bench, black_box};

/// Knuth's multiplicative hash, used to fill rows with mixed pixels.
const PIXEL_HASH: u32 = 2654435761;
const FRAME_WIDTH: usize = 5120;
const FRAME_HEIGHT: usize = 1440;

type Kernel<'a> = &'a (dyn Fn(&[u32], &mut [u32]) + Sync);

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

/// Convert the rows of `band`, which starts at row `first` of `frame`.
fn convert_band(kernel: Kernel<'_>, frame: &[u32], first: usize, band: &mut [u32]) {
    for (i, dst) in band.as_chunks_mut::<FRAME_WIDTH>().0.iter_mut().enumerate() {
        let at = (first + i) * FRAME_WIDTH;
        kernel(black_box(&frame[at..at + FRAME_WIDTH]), dst);
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let sdr = Transform::new(&ColorDescription::default(), &pq(600.), Options::default())
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(stilra_sys_pixels::color::sdr);
    let hdr = Transform::new(&hdr(), &pq(600.), Options::default())
        .rows()
        .with_kernel(stilra_sys_pixels::color_hdr::hdr);
    let frame: Vec<_> = (0..FRAME_WIDTH * FRAME_HEIGHT)
        .map(|i| (i as u32).wrapping_mul(PIXEL_HASH))
        .collect();
    let mut out = vec![0; frame.len()];
    let kernels: [(&str, Kernel<'_>); 2] = [
        ("sdr", &|s, d| sdr.xrgb2101010(s, d)),
        ("hdr", &|s, d| hdr.xrgb2101010(s, d, Input::Xrgb)),
    ];

    for (name, kernel) in kernels {
        for height in [2, 4, 8, 16, FRAME_HEIGHT] {
            for threads in [1, 2, 4, 8] {
                // Short bands only matter for SDR on one or two workers.
                if height != FRAME_HEIGHT && (name == "hdr" || threads > 2) {
                    continue;
                }

                let pool = stilra_sys_dmabuf::pool::Pool::new(threads).unwrap();
                let rows = &mut out[..FRAME_WIDTH * height];

                bench.run(&format!("pool_{name}/h{height}-t{threads}"), || {
                    pool.run_rows_mut(rows, FRAME_WIDTH, 1, |first, band| {
                        convert_band(kernel, &frame, first, band);
                    });
                });
            }
        }
    }
}
