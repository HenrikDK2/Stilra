//! A wl_shm buffer wrapped by udmabuf imports as a linear image the canvas samples.
//! Skips without `/dev/udmabuf` or a Vulkan device. Lavapipe takes any row pitch;
//! RADV wants 256-byte multiples (128 on GFX12), which only hardware can show.
use std::os::fd::AsFd;
use std::rc::Rc;
use stilra_sys::memory::anonymous_file;
use stilra_sys_dmabuf::dmabuf::Udmabuf;
use stilra_sys_dmabuf::shm_dmabuf::wrap;
use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
use stilra_sys_vulkan::vk::{Canvas, Device, Format, QuadPipelines};

const LINEAR: u64 = 0;

fn canvas() -> Option<(Udmabuf, Canvas)> {
    let Ok(device) = Udmabuf::open() else {
        eprintln!("skipped: /dev/udmabuf does not open");
        return None;
    };

    let canvas = Device::open(0)
        .and_then(|device| QuadPipelines::new(Rc::new(device)))
        .and_then(|graphics| Canvas::new(Rc::new(graphics), 64, 48));

    match canvas {
        Ok(canvas) => Some((device, canvas)),
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            None
        }
    }
}

/// The wm's startup check passes on a device that copies from udmabuf sources, and
/// leaves the probed canvas usable.
#[test]
fn the_startup_probe_passes_and_names_no_step() {
    let Some((device, mut canvas)) = canvas() else {
        return;
    };

    let started = std::time::Instant::now();
    canvas.probe_shm_source(&device).unwrap();
    eprintln!("finding: startup probe took {:?}", started.elapsed());

    drop(canvas.uploads().unwrap().paint().submit().unwrap());
    canvas.completed().unwrap();
}

/// A copy that would read past the wrapped pages records nothing.
#[test]
fn copies_outside_the_wrapped_range_are_refused() {
    use stilra_sys_vulkan::vk::Area;

    let Some((device, mut canvas)) = canvas() else {
        return;
    };

    let pool = anonymous_file().unwrap();
    pool.set_len(8192).unwrap();
    stilra_sys::memory::seal_size(&pool).unwrap();

    // 32x64 at stride 128 fills exactly two pages.
    let range = wrap(&device, pool.as_fd(), 0, 8192).unwrap();
    let source = canvas
        .import_shm_source(range.dmabuf.as_fd(), range.len)
        .unwrap();
    let area = |width, height| Area {
        x: 0,
        y: 0,
        width,
        height,
    };

    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(3, 32, 65, true).unwrap();

    assert!(uploads.write_shm(3, area(32, 64), &source, 0, 128).unwrap());
    // One row too many, a start past the first byte, a stride wider than declared,
    // a stride narrower than the rect, and layouts that are not whole pixels.
    assert!(!uploads.write_shm(3, area(32, 65), &source, 0, 128).unwrap());
    assert!(!uploads.write_shm(3, area(32, 64), &source, 4, 128).unwrap());
    assert!(!uploads.write_shm(3, area(32, 64), &source, 0, 132).unwrap());
    assert!(!uploads.write_shm(3, area(32, 64), &source, 0, 64).unwrap());
    assert!(!uploads.write_shm(3, area(32, 64), &source, 2, 128).unwrap());
    assert!(!uploads.write_shm(3, area(32, 64), &source, 0, 130).unwrap());
    assert!(!uploads.write_shm(3, area(33, 64), &source, 0, 128).unwrap());
    assert!(!uploads.write_shm(3, area(0, 64), &source, 0, 128).unwrap());
    assert!(
        !uploads
            .write_shm(3, area(32, 64), &source, usize::MAX - 3, 128)
            .unwrap()
    );

    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();
}

/// The stride-free path: the same udmabuf as a transfer source, copied on the GPU
/// into an ordinary texture. Later client writes need no second import.
#[test]
fn shm_buffers_copy_into_textures_on_the_gpu() {
    use std::os::unix::fs::FileExt;
    use stilra_sys_vulkan::vk::Area;

    const ID: u32 = 9;

    let Ok(device) = Udmabuf::open() else {
        eprintln!("skipped: /dev/udmabuf does not open");
        return;
    };

    let canvas = Device::open(0)
        .and_then(|device| QuadPipelines::new(Rc::new(device)))
        .and_then(|graphics| Canvas::new(Rc::new(graphics), 64, 48));

    let mut canvas = match canvas {
        Ok(canvas) => canvas,
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };

    // Firefox-shaped (stride = width * 4, not a multiple of 256) and a padded stride
    // at a byte offset inside the pool.
    for (width, height, stride, offset) in [(4372u32, 2498u32, 17488usize, 0u64), (33, 7, 140, 100)]
    {
        let row = width as usize * 4;
        let span = stride * (height as usize - 1) + row;
        let pool = anonymous_file().unwrap();
        pool.set_len((offset + span as u64).next_multiple_of(4096))
            .unwrap();
        stilra_sys::memory::seal_size(&pool).unwrap();

        let line = |y: usize, salt: u8| -> Vec<u8> {
            (0..row).map(|x| (x + y * 7) as u8 ^ salt).collect()
        };

        for y in 0..height as usize {
            pool.write_all_at(&line(y, 0), offset + (y * stride) as u64)
                .unwrap();
        }

        let range = wrap(&device, pool.as_fd(), offset, span as u64).unwrap();
        let started = std::time::Instant::now();
        let source = canvas
            .import_shm_source(range.dmabuf.as_fd(), range.len)
            .unwrap();
        let imported = started.elapsed();
        let full = Area {
            x: 0,
            y: 0,
            width,
            height,
        };

        let started = std::time::Instant::now();
        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(ID, width, height, true).unwrap();
        assert!(
            uploads
                .write_shm(ID, full, &source, range.offset as usize, stride)
                .unwrap()
        );
        let recorded = started.elapsed();
        drop(uploads.paint().submit().unwrap());
        canvas.completed().unwrap();
        let frame = started.elapsed();

        let mut pixels = vec![0; row * height as usize];
        canvas.read_texture(ID, &mut pixels).unwrap();

        for y in 0..height as usize {
            assert_eq!(pixels[y * row..][..row], line(y, 0), "row {y}");
        }

        // The client rewrites two rows; the damage copies from the same import.
        let damage = Area {
            x: 0,
            y: 2,
            width,
            height: 2,
        };

        for y in 2..4 {
            pool.write_all_at(&line(y, 0xa5), offset + (y * stride) as u64)
                .unwrap();
        }

        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(ID, width, height, true).unwrap();
        assert!(
            uploads
                .write_shm(ID, damage, &source, range.offset as usize, stride)
                .unwrap()
        );
        drop(uploads.paint().submit().unwrap());
        canvas.completed().unwrap();
        canvas.read_texture(ID, &mut pixels).unwrap();

        for y in 0..height as usize {
            let salt = if (2..4).contains(&y) { 0xa5 } else { 0 };
            assert_eq!(
                pixels[y * row..][..row],
                line(y, salt),
                "row {y} after damage"
            );
        }

        eprintln!(
            "finding: {width}x{height} stride {stride} offset {offset}: buffer import \
             {imported:?}, main-thread record {recorded:?}, frame to completion {frame:?}, \
             CPU bytes copied 0"
        );
    }
}

#[test]
fn shm_buffers_import_as_linear_images() {
    let Ok(device) = Udmabuf::open() else {
        eprintln!("skipped: /dev/udmabuf does not open");
        return;
    };

    let canvas = Device::open(0)
        .and_then(|device| QuadPipelines::new(Rc::new(device)))
        .and_then(|graphics| Canvas::new(Rc::new(graphics), 64, 48));

    let canvas = match canvas {
        Ok(canvas) => canvas,
        Err(error) => {
            eprintln!("skipped: no Vulkan device: {error}");
            return;
        }
    };

    // (width, height, stride, offset): Firefox at scale 2, a 256-padded stride (Qt),
    // and a buffer packed at a byte offset (SDL, cursors).
    let cases = [
        (4372u32, 2498u32, 4372u32 * 4, 0u64),
        (4372, 2498, 17664, 0),
        (64, 64, 256, 4096 + 256),
        (33, 7, 33 * 4, 100),
    ];

    for (width, height, stride, offset) in cases {
        let span = u64::from(stride) * u64::from(height - 1) + u64::from(width) * 4;
        let pool = anonymous_file().unwrap();
        pool.set_len((offset + span).next_multiple_of(4096))
            .unwrap();
        stilra_sys::memory::seal_size(&pool).unwrap();

        let started = std::time::Instant::now();
        let range = wrap(&device, pool.as_fd(), offset, span).unwrap();
        let pinned = started.elapsed();

        for format in [Format::XR24, Format::AR24] {
            let started = std::time::Instant::now();
            let texture = canvas.import_dmabuf(
                ImageSize { width, height },
                format,
                LINEAR,
                &[Plane {
                    fd: range.dmabuf.as_fd(),
                    offset: range.offset.into(),
                    stride,
                }],
                None,
            );

            eprintln!(
                "finding: {width}x{height} stride {stride} offset {offset} {format:?}: \
                 import {} (udmabuf {pinned:?}, import {:?})",
                texture
                    .as_ref()
                    .map_or_else(|error| format!("failed: {error}"), |_| "ok".into()),
                started.elapsed(),
            );

            assert!(texture.is_ok(), "lavapipe imports any linear layout");
        }
    }
}
