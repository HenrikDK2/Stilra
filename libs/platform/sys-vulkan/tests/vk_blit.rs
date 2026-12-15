//! Sampling, alpha and clipping must agree across the two public image draws.
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;
use stilra_sys::scheduling::process_cpu_ns;
use stilra_sys_vulkan::{
    shaders::Rounded,
    vk::{Area, Canvas, Device, Paint, QuadPipelines, profile_pipelines},
};

fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn pixels(size: Area) -> Vec<u8> {
    (0..size.width * size.height)
        .flat_map(|i| {
            let alpha = (i.wrapping_mul(29).wrapping_add(17) % 256) as u8;
            let channel = |factor| (i.wrapping_mul(factor) % (u32::from(alpha) + 1)) as u8;
            [channel(13), channel(7), channel(3), alpha]
        })
        .collect()
}

fn upload(canvas: &mut Canvas, size: Area, linear: bool, alpha: bool) {
    let mut uploads = canvas.uploads().unwrap();
    if linear {
        uploads
            .linear_texture(1, size.width, size.height, alpha)
            .unwrap();
    } else {
        uploads.texture(1, size.width, size.height, alpha).unwrap();
    }
    uploads.write(1, size, &pixels(size), &[]).unwrap();
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();
}

fn image(paint: &mut Paint<'_>, viewport: Area, clip: Area, opacity: f32, square: bool) {
    if square {
        paint
            .rounded(
                1,
                viewport,
                clip,
                Rounded {
                    border: [0.; 4],
                    size: [viewport.width as f32, viewport.height as f32],
                    radius: 0.,
                    width: 0.,
                    opacity,
                },
            )
            .unwrap();
    } else {
        paint.blit(1, viewport, clip, opacity).unwrap();
    }
}

fn difference(blit: &[u8], rounded: &[u8], width: u32) -> String {
    let mut count = 0;
    let mut first = None;
    let pixels = blit
        .as_chunks::<4>()
        .0
        .iter()
        .zip(rounded.as_chunks::<4>().0);
    for (index, (left, right)) in pixels.enumerate() {
        if left != right {
            count += 1;
            first.get_or_insert((index % width as usize, index / width as usize, left, right));
        }
    }
    format!(
        "{count} pixels differ; sizes {} / {}; first (x, y, blit BGRA, rounded BGRA): {first:?}",
        blit.len(),
        rounded.len()
    )
}

#[test]
fn blits_preserve_sampling_alpha_and_scissors_at_fractional_scales() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let full = area(0, 0, 193, 97);
    let mut canvas = Canvas::new(graphics, full.width, full.height).unwrap();
    let source = area(0, 0, 67, 37);
    let viewports = [
        source,
        area(5, 3, 77, 43),
        area(11, 7, 134, 74),
        area(-9, 7, 53, 29),
        area(81, -7, 109, 91),
    ];
    for (linear, alpha) in [(false, false), (false, true), (true, false), (true, true)] {
        upload(&mut canvas, source, linear, alpha);
        for opacity in [1., 0.73, 0.] {
            for viewport in viewports {
                for clip in [full, area(14, 11, 166, 73)] {
                    let mut render = |square| {
                        let mut paint = canvas.begin().unwrap();
                        paint.overwrite(full, [0.2, 0.3, 0.7, 1.]).unwrap();
                        image(&mut paint, viewport, clip, opacity, square);
                        drop(paint.submit().unwrap());
                        canvas.completed().unwrap();
                        canvas.dump().unwrap()
                    };
                    let blit = render(false);
                    let rounded = render(true);
                    assert!(
                        blit == rounded,
                        "linear={linear}, alpha={alpha}, opacity={opacity}, viewport={:?}, clip={:?}: {}",
                        (viewport.x, viewport.y, viewport.width, viewport.height),
                        (clip.x, clip.y, clip.width, clip.height),
                        difference(&blit, &rounded, full.width),
                    );
                }
            }
        }
    }
}

thread_local! {
    static PIPELINES: Cell<(u32, u64)> = const { Cell::new((0, 0)) };
}

fn rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
    })
}

fn measure(canvas: &mut Canvas, viewport: Area, opacity: f32) -> (u128, u64) {
    let start = Instant::now();
    let full = area(0, 0, 2560, 1440);
    let mut paint = canvas.begin().unwrap();
    paint.overwrite(full, [0.2, 0.3, 0.7, 1.]).unwrap();
    paint.gpu_boundary("background", 0);
    for y in (0..1440).step_by(viewport.height as usize) {
        for x in (0..2560).step_by(viewport.width as usize) {
            image(&mut paint, Area { x, y, ..viewport }, full, opacity, false);
        }
    }
    paint.gpu_boundary("images", 0);
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
    let wall = start.elapsed().as_nanos();
    let mut gpu = 0;
    canvas.gpu_timings(|timing| {
        if timing.stage == "images" {
            gpu += timing.duration_ns;
        }
    });
    (wall, gpu)
}

/// Native release comparison; excludes upload and pipeline creation from frames.
#[test]
#[ignore = "manual native Vulkan timing comparison"]
fn repeated_native_scaled_scene_blits() {
    let device = Device::open(0).expect("benchmark requires a Vulkan software device");
    eprintln!("Vulkan: {} ({})", device.name(), device.driver());
    let before_rss = rss_kib();
    let before_cpu = process_cpu_ns();
    let start = Instant::now();
    PIPELINES.set((0, 0));
    let graphics = profile_pipelines(
        0,
        |timing| {
            let (count, ns) = PIPELINES.get();
            PIPELINES.set((count + 1, ns + timing.duration_ns));
        },
        || Rc::new(QuadPipelines::new(Rc::new(device)).unwrap()),
    );
    let (count, pipeline_ns) = PIPELINES.get();
    eprintln!(
        "setup wall_ns={} cpu_ns={} pipeline_count={count} pipeline_ns={pipeline_ns} rss_delta_kib={}",
        start.elapsed().as_nanos(),
        process_cpu_ns() - before_cpu,
        rss_kib().saturating_sub(before_rss),
    );
    let mut canvas = Canvas::new(graphics, 2560, 1440).unwrap();
    canvas.profile_gpu(true);
    for (name, source, viewport, linear, alpha, opacity) in [
        (
            "linear_opaque",
            area(0, 0, 2170, 260),
            area(0, 0, 1248, 150),
            true,
            false,
            1.,
        ),
        (
            "linear_alpha",
            area(0, 0, 2170, 260),
            area(0, 0, 1248, 150),
            true,
            true,
            1.,
        ),
        (
            "nearest_opaque",
            area(0, 0, 1248, 150),
            area(0, 0, 1248, 150),
            false,
            false,
            1.,
        ),
        (
            "opacity_fallback",
            area(0, 0, 2170, 260),
            area(0, 0, 1248, 150),
            true,
            true,
            0.73,
        ),
    ] {
        upload(&mut canvas, source, linear, alpha);
        for _ in 0..8 {
            measure(&mut canvas, viewport, opacity);
        }
        let before_cpu = process_cpu_ns();
        let samples: Vec<_> = (0..40)
            .map(|_| measure(&mut canvas, viewport, opacity))
            .collect();
        let cpu = process_cpu_ns() - before_cpu;
        let wall: u128 = samples.iter().map(|sample| sample.0).sum();
        let gpu: u64 = samples.iter().map(|sample| sample.1).sum();
        let frame = canvas.dump().unwrap();
        eprintln!(
            "case={name} frames={} cpu_ns={cpu} wall_ns={wall} image_gpu_ns={gpu} checksum={:016x}",
            samples.len(),
            checksum(&frame),
        );
        if let Some(directory) = std::env::var_os("STILRA_BLIT_DUMP") {
            let path = std::path::Path::new(&directory).join(format!("{name}.bgra"));
            std::fs::write(path, &frame).unwrap();
        }
    }
}
