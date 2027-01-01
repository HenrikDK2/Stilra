use super::*;
use std::rc::Rc;
use stilra_sys_vulkan_pipelines::QuadPipelines;

#[test]
fn rounded_crop_matches_blit_and_foreign_devices_are_refused() {
    let ImportedFrame {
        producer: _producer,
        mut canvas,
        texture,
    } = match imported() {
        Ok(value) => value,
        Err(error) => return eprintln!("skipped: Vulkan dma-buf unavailable: {error}"),
    };

    let area = Area {
        x: 0,
        y: 0,
        width: 32,
        height: 16,
    };
    let draw = || DmabufDraw {
        alpha: false,
        signal_gain: 1.,
        writes: WriteFence::Explicit(None),
        crop: Some([18, 0, 10, 16]),
        linear: false,
    };
    // SAFETY: the canvas is private to this function or test.
    let mut other = unsafe {
        Canvas::new(
            Rc::new(QuadPipelines::new(Rc::new(Device::open(0).unwrap())).unwrap()),
            32,
            16,
        )
    }
    .unwrap();
    let mut uploads = other.uploads().unwrap();
    uploads.texture(7, 32, 16, true).unwrap();
    assert!(uploads.dmabuf(7, &texture, draw()).is_err());
    assert!(other.has_texture(7));
    let mut results = Vec::new();
    for rounded in [false, true] {
        let mut uploads = canvas.uploads().unwrap();
        uploads.dmabuf(7, &texture, draw()).unwrap();
        let mut paint = uploads.paint().unwrap();
        if rounded {
            paint
                .rounded(
                    7,
                    area,
                    area,
                    stilra_sys_vulkan::shaders::Rounded {
                        border: [0.; 4],
                        size: [32., 16.],
                        radius: 0.,
                        width: 0.,
                        opacity: 1.,
                    },
                )
                .unwrap();
        } else {
            paint.blit(7, area, area, 1.).unwrap();
        }

        drop(paint.submit().unwrap());
        canvas.reap_completed().unwrap();
        results.push(canvas.dump().unwrap());
    }

    assert_eq!(&results[0][..4], &[0, 0, 255, 255]);
    assert!(
        results[0] == results[1],
        "rounded draw sampled outside the crop"
    );
}

#[test]
fn cropped_nearest_dmabuf_padding_matches_every_interpolated_column() {
    let ImportedFrame {
        producer: _producer,
        mut canvas,
        texture,
    } = match imported() {
        Ok(value) => value,
        Err(error) => return eprintln!("skipped: Vulkan dma-buf unavailable: {error}"),
    };

    let mut uploads = canvas.uploads().unwrap();
    uploads
        .dmabuf(
            7,
            &texture,
            DmabufDraw {
                alpha: false,
                signal_gain: 1.,
                writes: WriteFence::Explicit(None),
                crop: Some([12, 0, 8, 16]),
                linear: false,
            },
        )
        .unwrap();

    let mut paint = uploads.paint().unwrap();
    let image = Area {
        x: 0,
        y: 4,
        width: 32,
        height: 12,
    };
    let strip = Area {
        y: 0,
        height: 4,
        ..image
    };
    paint.blit(7, image, image, 1.).unwrap();
    paint.extend_edge(7, image, strip, 1.).unwrap();
    drop(paint.submit().unwrap());
    canvas.reap_completed().unwrap();
    let data = canvas.dump().unwrap();
    let rows = data.as_chunks::<128>().0;
    assert_ne!(&rows[4][60..64], &rows[4][56..60]);
    for row in &rows[..4] {
        assert_eq!(row, &rows[4]);
    }
}
