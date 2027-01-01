//! Dma-buf frames, through the crates the facade is built from.
#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
#![expect(unsafe_code, reason = "Frame tests build the unsafe inner canvas.")]

use std::io::Result;
use std::os::fd::AsFd;
use std::rc::Rc;
use stilra_sys_vulkan_device::{Device, Format};
use stilra_sys_vulkan_effects::prelude::*;
use stilra_sys_vulkan_frame::canvas::{Area, Canvas};
use stilra_sys_vulkan_frame::dmabuf_frame::*;
use stilra_sys_vulkan_frame::profile_fences::Dependency;
use stilra_sys_vulkan_hdr::prelude::*;
use stilra_sys_vulkan_import::external::{ImageSize, Plane};
use stilra_sys_vulkan_pipelines::QuadPipelines;
use stilra_sys_vulkan_resources::dmabuf_texture::DmabufTexture;

#[test]
fn completed_images_release_without_clearing_profiler_dependencies() {
    let mut frame = DmabufFrame::default();
    frame.profile_dependencies.push(Dependency {
        surface: 7,
        observed_ns: 31,
        fence: None,
    });
    frame.complete();
    assert_eq!(frame.profile_dependencies.len(), 1);
    assert_eq!(frame.profile_dependencies[0].surface, 7);
    frame.rewind();
    assert!(frame.profile_dependencies.is_empty());
}

struct ImportedFrame {
    producer: Canvas,
    canvas: Canvas,
    texture: DmabufTexture,
}

fn imported() -> Result<ImportedFrame> {
    let device = Device::open(0)?;
    if !device.copy_supported() {
        return Err(std::io::Error::other("external copy unsupported"));
    }
    Ok(import_on(device).expect("linear dma-buf fixture on a modifier-capable device"))
}

fn import_on(device: Device) -> Result<ImportedFrame> {
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device))?);
    // SAFETY: the canvas is private to this function or test.
    let mut producer = unsafe { Canvas::new(graphics.clone(), 32, 16) }?;
    producer.make_scanout(Format::AR24, Some(&[0]), 1)?;
    let mut paint = producer.begin()?;
    paint.overwrite(
        Area {
            x: 0,
            y: 0,
            width: 32,
            height: 16,
        },
        [0.2, 0.4, 0.6, 1.],
    )?;
    paint.overwrite(
        Area {
            x: 16,
            y: 0,
            width: 16,
            height: 16,
        },
        [1., 0., 0., 1.],
    )?;
    drop(paint.submit()?);
    producer.reap_completed()?;
    let source = producer.export(0)?;
    // SAFETY: the canvas is private to this function or test.
    let canvas = unsafe { Canvas::new(graphics, 32, 16) }?;
    let planes: Vec<_> = source
        .planes
        .iter()
        .map(|&(offset, stride)| Plane {
            fd: source.fd.as_fd(),
            offset: offset.into(),
            stride,
        })
        .collect();
    let texture = canvas.import_dmabuf(
        ImageSize {
            width: 32,
            height: 16,
        },
        Format::AR24,
        source.modifier,
        &planes,
        None,
    )?;
    Ok(ImportedFrame {
        producer,
        canvas,
        texture,
    })
}

#[test]
fn the_last_frame_import_reference_drops_at_confirmed_completion() {
    let ImportedFrame {
        producer: _producer,
        mut canvas,
        texture,
    } = match imported() {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("skipped: Vulkan dma-buf retention unavailable: {error}");
            return;
        }
    };

    let weak = texture.downgrade();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .dmabuf(
            7,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 1.,
                writes: WriteFence::Explicit(None),
                crop: None,
                linear: false,
            },
        )
        .unwrap();
    drop(texture);
    assert_eq!(weak.strong_count(), 1, "the recording owns the last import");
    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 16,
    };
    let mut paint = uploads.paint().unwrap();
    paint.blit(7, area, area, 1.).unwrap();
    drop(paint.submit().unwrap());
    assert_eq!(
        weak.strong_count(),
        1,
        "submission must keep its imported image"
    );
    canvas.dmabufs.profile_dependencies.push(Dependency {
        surface: 7,
        observed_ns: 31,
        fence: None,
    });
    canvas.reap_completed().unwrap();
    assert_eq!(
        weak.strong_count(),
        0,
        "an idle completed frame releases the import"
    );
    let mut dependencies = 0;
    canvas.gpu_dependencies(|id, _, observed, _| {
        assert_eq!((id, observed), (7, 31));
        dependencies += 1;
    });
    assert_eq!(dependencies, 1);
}

#[test]
fn shared_dmabuf_across_multiple_surfaces_deduplicates_barriers() {
    let ImportedFrame {
        producer: _producer,
        mut canvas,
        texture,
    } = match imported() {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("skipped: Vulkan dma-buf retention unavailable: {error}");
            return;
        }
    };

    let weak = texture.downgrade();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .dmabuf(
            7,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 1.0,
                writes: WriteFence::Explicit(None),
                crop: Some([0, 0, 16, 16]),
                linear: false,
            },
        )
        .unwrap();
    uploads
        .dmabuf(
            8,
            &texture,
            DmabufDraw {
                alpha: true,
                signal_gain: 0.5,
                writes: WriteFence::Explicit(None),
                crop: Some([16, 0, 16, 16]),
                linear: false,
            },
        )
        .unwrap();
    // Rebinding surface 7 updates its entry without duplicating acquired textures or entries.
    uploads
        .dmabuf(
            7,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 0.75,
                writes: WriteFence::Explicit(None),
                crop: Some([0, 0, 32, 16]),
                linear: false,
            },
        )
        .unwrap();
    drop(texture);

    assert_eq!(uploads.canvas.dmabufs.acquired.len(), 1);
    assert_eq!(uploads.canvas.dmabufs.entries.len(), 2);
    let b7 = uploads.canvas.dmabufs.binding(7).unwrap();
    let b8 = uploads.canvas.dmabufs.binding(8).unwrap();
    assert_eq!(b7.signal_gain, 0.75);
    assert_eq!(b7.crop, [0, 0, 32, 16]);
    assert_eq!(b8.signal_gain, 0.5);
    assert_eq!(b8.crop, [16, 0, 16, 16]);

    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 16,
    };
    let mut paint = uploads.paint().unwrap();
    paint.blit(7, area, area, 1.).unwrap();
    paint.blit(8, area, area, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.reap_completed().unwrap();
    assert_eq!(weak.strong_count(), 0);
}

#[test]
fn explicit_none_then_implicit_on_shared_dmabuf_waits_implicit_once() {
    let ImportedFrame {
        producer: _producer,
        mut canvas,
        texture,
    } = match imported() {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("skipped: Vulkan dma-buf retention unavailable: {error}");
            return;
        }
    };

    let mut uploads = canvas.uploads().unwrap();
    uploads
        .dmabuf(
            7,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 1.0,
                writes: WriteFence::Explicit(None),
                crop: None,
                linear: false,
            },
        )
        .unwrap();
    assert_eq!(uploads.canvas.dmabufs.acquired.len(), 1);
    assert!(
        !uploads.canvas.dmabufs.acquired[0].waited_implicit,
        "Explicit(None) must not mark implicit fence as waited"
    );

    uploads
        .dmabuf(
            8,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 1.0,
                writes: WriteFence::Implicit,
                crop: None,
                linear: false,
            },
        )
        .unwrap();
    assert_eq!(uploads.canvas.dmabufs.acquired.len(), 1);
    assert!(
        uploads.canvas.dmabufs.acquired[0].waited_implicit,
        "subsequent Implicit bind on shared texture must wait on implicit writes"
    );

    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 16,
    };
    let mut paint = uploads.paint().unwrap();
    paint.blit(7, area, area, 1.).unwrap();
    paint.blit(8, area, area, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.reap_completed().unwrap();
}

#[path = "vk_dmabuf_frame/crop.rs"]
mod crop;
