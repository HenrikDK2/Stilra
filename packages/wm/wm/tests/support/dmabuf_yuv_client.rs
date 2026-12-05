//! `dma-yuv:<format>[+d]:<matrix>:<range>[:<chroma location>]`: a 320x240 Y'CbCr udmabuf in
//! four flat quadrants, committed with a color representation; `+d` puts each plane in its
//! own udmabuf (a disjoint buffer). `r` on stdin re-attaches the same buffer with BT.601
//! full range, `c` sets BT.601 full range and commits without attaching, `x` ends.
//!
//! Quadrant codes (8-bit Y, Cb, Cr; P010 scales them to 10 bits):
//! top-left 180/100/160, top-right 60/140/90, bottom-left 16/128/128, bottom-right 250/90/240.
use super::*;
use wayland_protocols::wp::color_representation::v1::client::{
    wp_color_representation_manager_v1 as repr_manager, wp_color_representation_surface_v1 as repr,
};

delegate_noop!(Client: ignore repr_manager::WpColorRepresentationManagerV1);
delegate_noop!(Client: ignore repr::WpColorRepresentationSurfaceV1);

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const QUADRANTS: [[u8; 3]; 4] = [
    [180, 100, 160],
    [60, 140, 90],
    [16, 128, 128],
    [250, 90, 240],
];

/// Plane offsets and strides of `format` in one dma-buf, and the sample encoder.
struct Layout {
    fourcc: [u8; 4],
    planes: Vec<(u32, u32)>,
}

fn layout(format: &str) -> Result<Layout> {
    let luma_size = (WIDTH * HEIGHT) as u32;

    Ok(match format {
        "nv12" => Layout {
            fourcc: *b"NV12",
            planes: vec![(0, WIDTH as u32), (luma_size, WIDTH as u32)],
        },
        "p010" => Layout {
            fourcc: *b"P010",
            planes: vec![(0, 2 * WIDTH as u32), (2 * luma_size, 2 * WIDTH as u32)],
        },
        "yuyv" => Layout {
            fourcc: *b"YUYV",
            planes: vec![(0, 2 * WIDTH as u32)],
        },
        "yu12" => Layout {
            fourcc: *b"YU12",
            planes: vec![
                (0, WIDTH as u32),
                (luma_size, WIDTH as u32 / 2),
                (luma_size + luma_size / 4, WIDTH as u32 / 2),
            ],
        },
        _ => return Err("unknown YCbCr format".into()),
    })
}

fn codes(x: usize, y: usize) -> [u8; 3] {
    QUADRANTS[usize::from(y >= HEIGHT / 2) * 2 + usize::from(x >= WIDTH / 2)]
}

/// The buffer bytes for `layout`, quadrant codes at every sample.
fn contents(layout: &Layout, size: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; size];
    let sample = |bytes: &mut [u8], at: usize, code: u8, ten: bool| {
        if ten {
            let word = (u16::from(code) * 4) << 6;
            bytes[at..at + 2].copy_from_slice(&word.to_le_bytes());
        } else {
            bytes[at] = code;
        }
    };

    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let [luma, cb, cr] = codes(x, y);

            match &layout.fourcc {
                b"NV12" | b"P010" => {
                    let ten = &layout.fourcc == b"P010";
                    let width = if ten { 2 } else { 1 };
                    let (luma_at, luma_stride) = layout.planes[0];
                    sample(
                        &mut bytes,
                        luma_at as usize + y * luma_stride as usize + x * width,
                        luma,
                        ten,
                    );

                    if x % 2 == 0 && y % 2 == 0 {
                        let (chroma_at, chroma_stride) = layout.planes[1];
                        let at = chroma_at as usize + y / 2 * chroma_stride as usize + x * width;
                        sample(&mut bytes, at, cb, ten);
                        sample(&mut bytes, at + width, cr, ten);
                    }
                }
                b"YUYV" => {
                    let at = y * layout.planes[0].1 as usize + x * 2;
                    bytes[at] = luma;
                    bytes[at + 1] = if x % 2 == 0 { cb } else { cr };
                }
                _ => {
                    bytes[y * WIDTH + x] = luma;

                    if x % 2 == 0 && y % 2 == 0 {
                        let row = y / 2 * (WIDTH / 2) + x / 2;
                        bytes[layout.planes[1].0 as usize + row] = cb;
                        bytes[layout.planes[2].0 as usize + row] = cr;
                    }
                }
            }
        }
    }

    bytes
}

fn matrix(name: &str) -> Option<repr::Coefficients> {
    match name {
        "bt601" => Some(repr::Coefficients::Bt601),
        "bt709" => Some(repr::Coefficients::Bt709),
        "bt2020" => Some(repr::Coefficients::Bt2020),
        _ => None,
    }
}

fn location(name: &str) -> Option<repr::ChromaLocation> {
    use repr::ChromaLocation::*;

    [Type0, Type1, Type2, Type3, Type4, Type5]
        .into_iter()
        .zip(["t0", "t1", "t2", "t3", "t4", "t5"])
        .find_map(|(location, label)| (label == name).then_some(location))
}

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    globals: &GlobalList,
    queue: &mut wayland_client::EventQueue<Client>,
    manager: &manager::ZwpLinuxDmabufV1,
) -> Result<()> {
    let q = &queue.handle();
    let mut parts = mode.split(':').skip(1);
    let name = parts.next().ok_or("missing format")?;
    let (name, disjoint) = name
        .strip_suffix("+d")
        .map_or((name, false), |name| (name, true));
    let format = layout(name)?;
    let coefficients = matrix(parts.next().ok_or("missing matrix")?);

    let range = match parts.next() {
        Some("full") => repr::Range::Full,
        _ => repr::Range::Limited,
    };

    let chroma_location = parts.next().and_then(location);

    let size = 320 * 240 * 4;
    let bytes = contents(&format, size);
    let params = manager.create_params(q, ());

    // Disjoint: plane n starts at offset zero of its own udmabuf.
    let regions: Vec<(usize, usize)> = if disjoint {
        let mut starts: Vec<usize> = format.planes.iter().map(|&(at, _)| at as usize).collect();
        starts.push(size);
        starts.windows(2).map(|pair| (pair[0], pair[1])).collect()
    } else {
        vec![(0, size)]
    };

    let mut fds = Vec::new();

    for &(start, end) in &regions {
        let pages = (end - start).div_ceil(4096) * 4096;
        let (mut backing, mem) = OutputMemory::wayland_pool(pages)?;
        backing.copy(0, &bytes[start..end])?;
        fds.push(Udmabuf::open()?.create(mem.as_fd(), 0, pages as u64)?);
    }

    for (index, (offset, stride)) in format.planes.iter().enumerate() {
        let (fd, offset) = if disjoint {
            (&fds[index], 0)
        } else {
            (&fds[0], *offset)
        };

        params.add(fd.as_fd(), index as u32, offset, *stride, 0, 0);
    }

    let buffer = params.create_immed(
        WIDTH as i32,
        HEIGHT as i32,
        u32::from_le_bytes(format.fourcc),
        params::Flags::empty(),
        q,
        (),
    );

    let representation: repr_manager::WpColorRepresentationManagerV1 =
        globals.bind(q, 1..=1, ())?;
    let object = representation.get_surface(&client.surface, q, ());

    if let Some(coefficients) = coefficients {
        object.set_coefficients_and_range(coefficients, range);
    }

    if let Some(location) = chroma_location {
        object.set_chroma_location(location);
    }

    client.surface.attach(Some(&buffer), 0, 0);
    client.surface.damage(0, 0, WIDTH as i32, HEIGHT as i32);
    client.surface.frame(q, ());
    client.done = false;
    client.surface.commit();
    queue.roundtrip(client)?;
    eprintln!("dma commit");

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    eprintln!("dma frame");

    let mut go = [0];
    std::io::stdin().read_exact(&mut go)?;

    if go[0] == b'r' {
        object.set_coefficients_and_range(repr::Coefficients::Bt601, repr::Range::Full);
        client.surface.attach(Some(&buffer), 0, 0);
        client.surface.damage(0, 0, 1, 1);
        client.surface.frame(q, ());
        client.done = false;
        client.surface.commit();
        queue.roundtrip(client)?;

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("dma replaced");
        std::io::stdin().read_exact(&mut go)?;
    }

    if go[0] == b'c' {
        object.set_coefficients_and_range(repr::Coefficients::Bt601, repr::Range::Full);
        client.surface.frame(q, ());
        client.done = false;
        client.surface.commit();
        queue.roundtrip(client)?;

        while !client.done {
            queue.blocking_dispatch(client)?;
        }

        eprintln!("dma reconverted");
        std::io::stdin().read_exact(&mut go)?;
    }

    Ok(())
}
