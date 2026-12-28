//! SHADOW converts a sampled dma-buf exactly as it converts the same words
//! uploaded as a texture: ten-bit where the device exports linear AR30
//! (lavapipe does not), else eight-bit. Needs the `flow-client` producer.
#![cfg(feature = "flow-client")]
use std::os::fd::AsFd;
use std::rc::Rc;
use stilra_sys_vulkan::shaders::Color;
use stilra_sys_vulkan::vk::external::producer::{Content, export_image_as};
use stilra_sys_vulkan::vk::external::{ImageSize, Plane};
use stilra_sys_vulkan::vk::{
    Area, Canvas, Device, DmabufDraw, Format, Modifier, QuadPipelines, WriteFence,
};

const WIDTH: u32 = 40;
const HEIGHT: u32 = 24;

fn area(x: i32, width: u32) -> Area {
    Area {
        x,
        y: 0,
        width,
        height: HEIGHT,
    }
}

/// Premultiplied ARGB2101010 or ARGB8888 words with varied coverage.
fn bytes(ten_bit: bool) -> Vec<u8> {
    let (bits, alpha) = if ten_bit { (10, 3) } else { (8, 255) };
    let codes = (1 << bits) - 1;

    (0..WIDTH * HEIGHT)
        .flat_map(|i| {
            let coverage = i * 7 % (alpha + 1);
            let channel = |factor: u32| (i.wrapping_mul(factor) % (codes + 1)) * coverage / alpha;
            let word = coverage << (3 * bits)
                | channel(37) << (2 * bits)
                | channel(101) << bits
                | channel(13);
            word.to_le_bytes()
        })
        .collect()
}

/// PQ BT.2020 light to gamma 2.2 SDR codes at 203 cd/m², without tone mapping.
fn pq_to_sdr() -> Color {
    let weights = [0.2627, 0.678, 0.0593];
    Color {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        src: [203., 10000., 1., 0.],
        dst: [203., 203., 1., 0.],
        src_y: weights,
        src_tf: 1,
        dst_y: weights,
        dst_tf: 3,
        tone: [0.; 4],
    }
}

#[test]
fn dmabuf_and_texture_sources_convert_alike() {
    let device = match Device::open(0) {
        Ok(device) => Rc::new(device),
        Err(error) => return eprintln!("skipped: no Vulkan device: {error}"),
    };
    let linear = Modifier {
        value: 0,
        planes: 1,
        importable: true,
        exportable: true,
    };
    let exported = [Format::AR30, Format::AR24].into_iter().find_map(|format| {
        let bytes = bytes(format == Format::AR30);
        let content = Content::Pixels(&bytes);
        let exported = export_image_as(&device, (format, linear), WIDTH, HEIGHT, content);
        exported.ok().map(|exported| (format, bytes, exported))
    });
    let Some((format, bytes, (fd, planes))) = exported else {
        return eprintln!("skipped: no linear AR30 or AR24 export");
    };
    eprintln!("exported {format:?}");
    let graphics = Rc::new(QuadPipelines::new(device).unwrap());
    let mut canvas = Canvas::new(graphics, WIDTH * 2, HEIGHT).unwrap();
    let (offset, stride) = planes[0];
    let size = ImageSize {
        width: WIDTH,
        height: HEIGHT,
    };
    let plane = Plane {
        fd: fd.as_fd(),
        offset,
        stride,
    };
    let imported = canvas
        .import_dmabuf(size, format, 0, &[plane], None)
        .unwrap();
    let color = pq_to_sdr();

    let mut uploads = canvas.uploads().unwrap();
    let draw = DmabufDraw {
        alpha: true,
        signal_gain: 1.,
        writes: WriteFence::Implicit,
        crop: None,
        linear: false,
    };
    uploads.dmabuf(5, &imported, draw).unwrap();
    uploads.texture_as(1, WIDTH, HEIGHT, true, format).unwrap();
    uploads.write(1, area(0, WIDTH), &bytes, &[]).unwrap();

    for (source, target) in [(5, 2), (1, 3)] {
        assert!(uploads.shadow_target(target, WIDTH, HEIGHT).unwrap());
        uploads.convert(source, target, &color).unwrap();
    }

    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area(0, WIDTH * 2), [0.; 4]).unwrap();
    paint.blit(2, area(0, WIDTH), area(0, WIDTH), 1.).unwrap();
    paint
        .blit(3, area(WIDTH as i32, WIDTH), area(WIDTH as i32, WIDTH), 1.)
        .unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();

    let dump = canvas.dump().unwrap();
    let row = WIDTH as usize * 8;
    let (mut lit, mut differ) = (0, 0);

    for line in dump.chunks(row) {
        let (dmabuf, texture) = line.split_at(row / 2);
        lit += dmabuf.iter().filter(|byte| **byte != 0).count();
        differ += dmabuf.iter().zip(texture).filter(|(a, b)| a != b).count();
    }

    assert!(lit > 0, "the dma-buf shadow is drawn");
    assert_eq!(differ, 0, "dma-buf and texture shadows differ");
}
