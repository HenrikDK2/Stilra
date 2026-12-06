//! Measures wallpaper decode, placement, resampling and the first slide frame separately.

use std::{env, fs, hint::black_box, os::unix::fs::FileExt, time::Instant};
use stilra_image::{
    Image, Mode, decode, render,
    transition::{Effect, Slide, Transition},
};

use stilra_sys::memory::{OutputMemory, pixel_bytes};

fn main() {
    let mut args = env::args().skip(1);
    let operation = args.next().unwrap();
    let count: usize = args.next().unwrap().parse().unwrap();
    let bytes = fs::read(args.next().unwrap()).unwrap();
    let source = decode(&bytes).unwrap();
    let (width, height) = (source.width, source.height);

    match operation.as_str() {
        "decode" => sample(count, || decode(black_box(&bytes)).unwrap()),
        "scale" => sample(count, || {
            render(Some(black_box(&source)), width, height, Mode::Fill, 0).unwrap()
        }),
        "resample" => {
            let size = args.next().unwrap();
            let (width, height) = size.split_once('x').unwrap();
            let width = width.parse().unwrap();
            let height = height.parse().unwrap();
            sample(count, || {
                render(Some(black_box(&source)), width, height, Mode::Fill, 0).unwrap()
            });
        }
        "slide" => {
            let mut next = source.pixels.clone();
            next.reverse();
            let slide = Slide {
                old: Some(&source.pixels),
                new: &next,
                width,
                effect: Effect::Slide,
                duration_ns: 600_000_000,
            };

            let (mut output, _file) = OutputMemory::new(width * height * 4).unwrap();
            output.copy_pixels(0, &source.pixels);
            sample(count, || {
                Transition::default().paint((&mut output, &mut None), Slide { ..slide }, 0)
            });
        }
        "verify" => verify(&source, &bytes),
        _ => panic!("unknown wallpaper operation {operation}"),
    }
}

fn verify(source: &Image, ppm: &[u8]) {
    let (width, height) = (source.width, source.height);
    let count = width * height;
    let raster = &ppm[ppm.len() - count * 3..];

    for (rgb, pixel) in raster.as_chunks::<3>().0.iter().zip(&source.pixels) {
        assert_eq!(u32::from_be_bytes([255, rgb[0], rgb[1], rgb[2]]), *pixel);
    }

    for mode in [
        Mode::Fill,
        Mode::Fit,
        Mode::Stretch,
        Mode::Center,
        Mode::Tile,
    ] {
        let placed = render(Some(source), width, height, mode, 0).unwrap();
        assert!(
            placed == source.pixels,
            "native-size placement changed a pixel"
        );
    }

    let mut next = source.pixels.clone();
    next.reverse();
    let (mut output, file) = OutputMemory::new(count * 4).unwrap();
    let mut drawn = None;
    let mut transition = Transition::default();
    let slide = Slide {
        old: Some(&source.pixels),
        new: &next,
        width,
        effect: Effect::Slide,
        duration_ns: 600_000_000,
    };

    let mut pixels = vec![0; count * 4];
    let damage = transition.paint((&mut output, &mut drawn), Slide { ..slide }, 0);
    file.read_exact_at(&mut pixels, 0).unwrap();
    assert!(damage.is_empty());
    assert!(
        pixels == pixel_bytes(&source.pixels),
        "first slide changed a pixel"
    );

    transition.paint((&mut output, &mut drawn), slide, 300_000_000);
    file.read_exact_at(&mut pixels, 0).unwrap();
    let half = width / 2;

    for (row, (old, new)) in pixels.chunks_exact(width * 4).zip(
        source
            .pixels
            .chunks_exact(width)
            .zip(next.chunks_exact(width)),
    ) {
        assert!(row[..(width - half) * 4] == *pixel_bytes(&old[half..]));
        assert!(row[(width - half) * 4..] == *pixel_bytes(&new[..half]));
    }
}

fn sample<T>(count: usize, mut run: impl FnMut() -> T) {
    black_box(run());

    for _ in 0..count {
        let start = Instant::now();
        let result = black_box(run());
        let elapsed = start.elapsed().as_nanos();
        drop(result);
        println!("{elapsed}");
    }
}
