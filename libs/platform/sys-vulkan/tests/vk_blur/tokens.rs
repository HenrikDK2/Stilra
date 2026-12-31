//! Kept and earlier-frame layers and blurs are only honoured for what they name.
use super::{BLUE, FULL, RED, canvas, spec};
use stilra_sys_vulkan::vk::{Area, CapturePlanes};

#[test]
fn a_kept_image_is_handed_back_only_for_what_it_was_kept_for() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let small = Area {
        width: 8,
        height: 8,
        ..FULL
    };
    let huge = Area {
        width: 4096,
        height: 4096,
        ..FULL
    };
    let spec = spec(4);
    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(small).unwrap();
    layer.overwrite(small, RED).unwrap();
    let image = layer.finish();
    let frost = uploads.blur(&image, small, spec).unwrap();
    uploads.keep_layer(1, &image);
    uploads.keep_blur(2, &frost);

    assert!(uploads.kept_layer(1, huge).is_none());
    assert!(uploads.kept_blur(2, huge, spec).is_none());
    assert!(uploads.kept_layer(1, small).is_some());
    assert!(uploads.kept_blur(2, small, spec).is_some());

    // A layer of an earlier frame no longer names an image of this one.
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .capture_output(CapturePlanes::Scene, Some(FULL), [FULL].into_iter())
        .unwrap();
    assert!(uploads.patch_capture(image).is_err());
}

#[test]
fn layers_and_blurs_of_an_earlier_frame_are_rejected() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = spec(4);
    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(FULL).unwrap();
    layer.overwrite(FULL, RED).unwrap();
    let old = layer.finish();
    let mut layer = uploads.layer(FULL).unwrap();
    layer.overwrite(FULL, BLUE).unwrap();
    let consumed = layer.finish();
    let frost = uploads.blur(&old, FULL, spec).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.blur(&old, FULL, spec).is_err());
    uploads.blur_cache(1, FULL, spec).unwrap();
    let mut paint = uploads.paint().unwrap();
    assert!(paint.layer_image(&old, FULL, 1.0).is_err());
    assert!(paint.blurred(&frost, FULL).is_err());
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.blur_into(1, consumed, FULL, spec).is_err());
    uploads.recycle_layer(old);
}
