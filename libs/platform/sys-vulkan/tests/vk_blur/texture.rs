use super::*;
use stilra_sys_vulkan::vk::Format;

const IMAGE: Area = Area {
    x: -7,
    y: -3,
    width: 120,
    height: 67,
};
const SOURCE: Area = Area {
    x: 3,
    y: 1,
    width: 91,
    height: 45,
};

fn smooth() -> BlurSpec {
    BlurSpec {
        smooth: true,
        ..spec(4)
    }
}

#[test]
fn opaque_texture_matches_clipped_layer_and_skips_its_allocation() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = smooth();
    let mut run = |direct: bool| {
        let mut uploads = canvas.uploads().unwrap();
        let size = Area {
            x: 0,
            y: 0,
            ..IMAGE
        };
        if uploads.texture(1, size.width, size.height, false).unwrap() {
            let pixels: Vec<_> = (0..size.width * size.height)
                .flat_map(|i| [i as u8, (i / 9) as u8, (i * 193) as u8, 0])
                .collect();
            uploads.write(1, size, &pixels, &[]).unwrap();
        }
        uploads.blur_cache(2, SOURCE, spec).unwrap();
        if direct {
            assert!(
                uploads
                    .blur_opaque_into(2, (1, IMAGE), SOURCE, SOURCE, spec)
                    .unwrap()
            );
        } else {
            let mut layer = uploads.layer(SOURCE).unwrap();
            layer.fill(SOURCE, RED).unwrap();
            layer.blit(1, IMAGE, SOURCE, 1.).unwrap();
            let input = layer.finish();
            uploads.blur_into(2, input, SOURCE, spec).unwrap();
        }
        let result = uploads.cached(2, spec).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.fill(FULL, GREEN).unwrap();
        paint.blurred(&result, SOURCE).unwrap();
        drop(paint.submit().unwrap());
        canvas.completed().unwrap();
        (canvas.dump().unwrap(), canvas.effect_bytes())
    };
    let (direct, bytes) = run(true);
    let (reference, layered) = run(false);
    assert!(direct == reference);
    assert!(bytes < layered);
}

#[test]
fn direct_filter_requires_exact_and_fully_covered_xrgb_texels() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .texture(1, IMAGE.width, IMAGE.height, false)
        .unwrap();
    uploads.texture(2, IMAGE.width, IMAGE.height, true).unwrap();
    uploads
        .linear_texture(3, IMAGE.width, IMAGE.height, false)
        .unwrap();
    uploads
        .texture_as(5, IMAGE.width, IMAGE.height, false, Format::XR30)
        .unwrap();
    for (id, image, spec) in [
        (1, Area { x: 4, ..IMAGE }, smooth()),
        (1, Area { x: -29, ..IMAGE }, smooth()),
        (
            1,
            Area {
                height: 66,
                ..IMAGE
            },
            smooth(),
        ),
        (1, IMAGE, spec(4)),
        (
            1,
            IMAGE,
            BlurSpec {
                scale: 2,
                ..smooth()
            },
        ),
        (2, IMAGE, smooth()),
        (3, IMAGE, smooth()),
        (4, IMAGE, smooth()),
        (5, IMAGE, smooth()),
    ] {
        assert!(
            !uploads
                .blur_opaque_into(2, (id, image), SOURCE, SOURCE, spec)
                .unwrap()
        );
    }

    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
}
