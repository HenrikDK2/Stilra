//! Kept and earlier-frame layers and blurs are only honoured for what they name.
use super::{BLUE, FULL, RED, canvas, spec};
use stilra_sys_vulkan::vk::{Area, CapturePlanes, LayerImage, Uploads};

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

const SMALL: Area = Area {
    x: 0,
    y: 0,
    width: 8,
    height: 8,
};

fn painted(uploads: &mut Uploads<'_>, area: Area) -> LayerImage {
    let mut layer = uploads.layer(area).unwrap();
    layer.overwrite(area, RED).unwrap();

    layer.finish()
}

/// Two tokens for one image, which a later layer of the same frame then takes over.
#[test]
fn a_token_does_not_follow_its_image_to_a_new_owner() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let spec = spec(4);
    let mut uploads = canvas.uploads().unwrap();
    let first = painted(&mut uploads, FULL);
    uploads.keep_layer(1, &first);
    let again = uploads.kept_layer(1, FULL).unwrap();
    uploads.release_kept(|_| false);
    uploads.recycle_layer(first);
    let owner = painted(&mut uploads, SMALL);

    assert!(uploads.blur(&again, FULL, spec).is_err());
    uploads.keep_layer(2, &again);
    assert!(uploads.kept_layer(2, FULL).is_none());
    uploads.recycle_layer(again);
    let other = painted(&mut uploads, SMALL);
    let mut paint = uploads.paint().unwrap();
    paint.layer_image(&owner, SMALL, 1.0).unwrap();
    paint.layer_image(&other, SMALL, 1.0).unwrap();
}

#[test]
fn a_larger_layer_does_not_survive_its_released_image() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let mut uploads = canvas.uploads().unwrap();
    let old = painted(&mut uploads, FULL);
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    uploads.release_effects();
    let _small = painted(&mut uploads, SMALL);
    let mut paint = uploads.paint().unwrap();
    assert!(paint.layer_image(&old, FULL, 1.0).is_err());
}

#[test]
fn a_layer_of_another_canvas_is_rejected() {
    let (Some(mut one), Some(mut two)) = (canvas(), canvas()) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let (foreign, frost) = {
        let mut uploads = one.uploads().unwrap();
        let foreign = painted(&mut uploads, FULL);
        let frost = uploads.blur(&foreign, FULL, spec(4)).unwrap();

        (foreign, frost)
    };

    let mut uploads = two.uploads().unwrap();
    let _own = painted(&mut uploads, FULL);
    assert!(uploads.blur(&foreign, FULL, spec(4)).is_err());
    let mut paint = uploads.paint().unwrap();
    assert!(paint.layer_image(&foreign, FULL, 1.0).is_err());
    assert!(paint.blurred(&frost, FULL).is_err());
}
