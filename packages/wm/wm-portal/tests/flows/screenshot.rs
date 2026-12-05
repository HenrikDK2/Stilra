//! Screenshot v3 and the Print key: picker choice, one still from wm, PNG
//! file under `$HOME/Pictures/Screenshots`.
use crate::support::{
    Flow, OBJECT_PATH, PORTAL_NAME, PeerId, SCREENSHOT, options, path, response,
    screencast::PICK_OUTPUT,
    string,
    wm_capture::{Rect, SourceSpec},
    wm_frames::FrameSpec,
};

use super::streams::{FULL, wait_armed};
use std::path::PathBuf;
use stilra_dbus::{Message, Value};

pub(super) const APP: &str = "org.example.Shooter";
const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1_1/shot";
pub(super) const OUTPUT: &str = "HEADLESS-1";

/// `wm_share_session_v1.reason` client.
const REASON_CLIENT: u32 = 0;

pub(super) const ORANGE: u32 = 0x00ff_8000;

/// Starts the portal with a fake wm and the scripted pick.
pub(super) fn portal(pick: &str) -> (Flow, PeerId) {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", pick)]);

    (flow, frontend)
}

fn screenshot_call(interactive: bool) -> Message {
    Message::call(
        PORTAL_NAME,
        OBJECT_PATH,
        SCREENSHOT,
        "Screenshot",
        vec![
            path(REQUEST),
            string(APP),
            string(""),
            options(vec![("interactive", Value::Bool(interactive))]),
        ],
    )
}

/// Produces the one frame of the first still session.
pub(super) fn produce(flow: &mut Flow, crop: Rect) {
    wait_armed(flow);
    flow.wm().produce(
        0,
        FrameSpec {
            damage: vec![crop],
            crop,
            fill: ORANGE,
        },
    );
}

fn screenshots_folder(flow: &Flow) -> PathBuf {
    flow.sandbox.directory.join("Pictures/Screenshots")
}

/// The only file in the screenshots folder, decoded.
fn saved_image(flow: &Flow) -> stilra_image::Image {
    let files: Vec<_> = std::fs::read_dir(screenshots_folder(flow))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();

    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].extension().is_some_and(|ext| ext == "png"));

    stilra_image::decode(&std::fs::read(&files[0]).unwrap()).unwrap()
}

fn assert_opaque(image: &stilra_image::Image, fill: u32) {
    assert!(
        image
            .pixels
            .iter()
            .all(|&pixel| pixel == 0xff00_0000 | fill)
    );
}

fn assert_still_of(flow: &mut Flow, source: SourceSpec) {
    let still = SourceSpec::Still(Box::new(source));

    assert_eq!(flow.wm().session(0).source, still);
}

#[test]
fn interactive_screenshot_saves_the_picked_output_as_png() {
    let (mut flow, frontend) = portal(PICK_OUTPUT);
    let serial = flow.send(frontend, screenshot_call(true));

    produce(&mut flow, FULL);

    let reply = response(&flow.reply_to(frontend, serial));
    let Some(Value::String(uri)) = reply.results.get("uri") else {
        panic!("no uri in {:?}", reply.results);
    };

    assert_eq!(reply.code, 0);
    assert!(uri.starts_with("file://"), "{uri}");
    assert!(uri.contains("Screenshot%20from%20"), "{uri}");
    assert!(uri.ends_with(".png"), "{uri}");

    // The uri names the file the folder holds.
    let file = uri.trim_start_matches("file://").replace("%20", " ");

    assert!(std::path::Path::new(&file).starts_with(screenshots_folder(&flow)));

    let image = saved_image(&flow);

    assert_eq!((image.width, image.height), (1920, 1080));
    assert_opaque(&image, ORANGE);
    assert_still_of(
        &mut flow,
        SourceSpec::Output {
            name: OUTPUT.into(),
        },
    );

    // wm's session ends once the file is written.
    flow.until(|flow| flow.wm.as_ref().unwrap().session(0).stopped == Some(REASON_CLIENT));
}

#[test]
fn region_screenshot_saves_only_the_region() {
    let (mut flow, frontend) = portal("0 region:HEADLESS-1:100,50,640,360");
    let serial = flow.send(frontend, screenshot_call(true));

    produce(&mut flow, Rect::new(100, 50, 640, 360));

    assert_eq!(response(&flow.reply_to(frontend, serial)).code, 0);

    let image = saved_image(&flow);

    assert_eq!((image.width, image.height), (640, 360));
    assert_opaque(&image, ORANGE);
}

#[test]
fn non_interactive_screenshot_captures_the_first_output_without_the_picker() {
    // A picker that never answers: any use of it would hang the flow.
    let (mut flow, frontend) = portal("hold");
    let serial = flow.send(frontend, screenshot_call(false));

    produce(&mut flow, FULL);

    assert_eq!(response(&flow.reply_to(frontend, serial)).code, 0);
    assert_opaque(&saved_image(&flow), ORANGE);
    assert_still_of(
        &mut flow,
        SourceSpec::Output {
            name: OUTPUT.into(),
        },
    );
}

#[test]
fn cancelled_pick_answers_response_1_and_captures_nothing() {
    let (mut flow, frontend) = portal("cancel");
    let reply = flow.call(frontend, screenshot_call(true));

    assert_eq!(response(&reply).code, 1);
    assert!(flow.wm().sessions().is_empty());
    assert!(!screenshots_folder(&flow).exists());
}

#[test]
fn closing_the_request_cancels_a_pending_pick() {
    let (mut flow, frontend) = portal("hold");
    let serial = flow.send(frontend, screenshot_call(true));
    let close = Message::call(
        PORTAL_NAME,
        REQUEST,
        "org.freedesktop.impl.portal.Request",
        "Close",
        vec![],
    );

    flow.call(frontend, close);

    assert_eq!(response(&flow.reply_to(frontend, serial)).code, 1);
    assert!(flow.wm().sessions().is_empty());
}

#[test]
fn print_key_saves_the_picked_output_without_a_call() {
    let (mut flow, _frontend) = portal(PICK_OUTPUT);

    flow.wm().screenshot_request();
    produce(&mut flow, FULL);

    // Print has no reply: wm's session ends after the file is written.
    flow.until(|flow| flow.wm.as_ref().unwrap().session(0).stopped == Some(REASON_CLIENT));

    assert_opaque(&saved_image(&flow), ORANGE);
    assert_still_of(
        &mut flow,
        SourceSpec::Output {
            name: OUTPUT.into(),
        },
    );
}
