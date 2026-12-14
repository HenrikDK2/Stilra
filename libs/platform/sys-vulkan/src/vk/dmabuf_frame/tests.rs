use super::*;
use crate::vk::{
    Area, Canvas, Device, Format,
    external::{ImageSize, Plane},
};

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

fn imported() -> Result<(Canvas, Canvas, DmabufTexture)> {
    let graphics = Rc::new(QuadPipelines::new(Rc::new(Device::open(0)?))?);
    let mut producer = Canvas::new(graphics.clone(), 32, 16)?;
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
    drop(paint.submit()?);
    producer.reap_completed()?;
    let source = producer.export(0)?;
    let canvas = Canvas::new(graphics, 32, 16)?;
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
    Ok((producer, canvas, texture))
}

#[test]
fn the_last_frame_import_reference_drops_at_confirmed_completion() {
    let (_producer, mut canvas, texture) = match imported() {
        Ok(imported) => imported,
        Err(error) => {
            eprintln!("skipped: Vulkan dma-buf retention unavailable: {error}");
            return;
        }
    };
    let weak = Rc::downgrade(&texture.0);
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
    let mut paint = uploads.paint();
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
