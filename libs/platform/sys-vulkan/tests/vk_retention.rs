//! Destruction and completion free image owners without needing a later frame.
use std::rc::Rc;
use stilra_sys_vulkan::vk::{Area, Canvas, CapturePlanes, Device, QuadPipelines};

const ID: u32 = 17;
const AREA: Area = Area {
    x: 0,
    y: 0,
    width: 64,
    height: 32,
};

fn canvas() -> Option<Canvas> {
    let canvas = Device::open(0)
        .and_then(|device| QuadPipelines::new(Rc::new(device)))
        .and_then(|graphics| Canvas::new(Rc::new(graphics), AREA.width, AREA.height));
    match canvas {
        Ok(canvas) => Some(canvas),
        Err(error) => {
            eprintln!("skipped: Vulkan retention unavailable: {error}");
            None
        }
    }
}

fn submit(canvas: &mut Canvas) -> Vec<u8> {
    let pixels = [13, 61, 93, 255].repeat((AREA.width * AREA.height) as usize);
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(ID, AREA.width, AREA.height, false).unwrap();
    uploads.write(ID, AREA, &pixels, &[]).unwrap();
    uploads
        .capture_output(CapturePlanes::Scene, Some(AREA), [AREA].into_iter())
        .unwrap();
    let mut paint = uploads.paint();
    paint.blit(ID, AREA, AREA, 1.).unwrap();
    drop(paint.submit().unwrap());
    pixels
}

#[test]
fn destroy_keeps_submitted_pixels_until_completion_without_another_frame() {
    let Some(mut canvas) = canvas() else { return };
    let pixels = submit(&mut canvas);
    let bytes = canvas.texture_memory().next().unwrap().bytes;
    canvas.discard_texture(ID);
    assert_eq!(canvas.texture_counts(), (0, 1));
    assert_eq!(canvas.memory().retired_textures, bytes);
    canvas.reap_completed().unwrap();
    assert_eq!(canvas.texture_counts(), (0, 0));
    assert_eq!(canvas.memory().retired_textures, 0);
    let captured: Vec<_> = canvas
        .captured_output()
        .unwrap()
        .flat_map(|(_, data)| data.iter().copied())
        .collect();
    assert_eq!(
        captured, pixels,
        "completion must preserve capture readback"
    );
    eprintln!("finding: idle destruction released {bytes} texture bytes after completion");
}

#[test]
fn destroy_after_confirmed_completion_releases_immediately() {
    let Some(mut canvas) = canvas() else { return };
    submit(&mut canvas);
    canvas.reap_completed().unwrap();
    canvas.discard_texture(ID);
    assert_eq!(canvas.texture_counts(), (0, 0));
    assert_eq!(canvas.memory().retired_textures, 0);
}

#[test]
fn a_new_unsubmitted_recording_still_retires_its_texture_users() {
    let Some(mut canvas) = canvas() else { return };
    submit(&mut canvas);
    canvas.reap_completed().unwrap();
    {
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .write(
                ID,
                AREA,
                &vec![31; (AREA.width * AREA.height * 4) as usize],
                &[],
            )
            .unwrap();
    }
    canvas.discard_texture(ID);
    assert_eq!(canvas.texture_counts(), (0, 1));
    // Starting another recording resets the abandoned command before freeing its users.
    let _ = canvas.uploads().unwrap();
    assert_eq!(canvas.texture_counts(), (0, 0));
}
