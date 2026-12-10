//! Renderer selection: the GPU, else lavapipe, on every backend. A machine without a
//! usable GPU still composes every frame on Vulkan (lavapipe) and tells the user once,
//! in plain words, on the notice banner; a virtual output composes on lavapipe by
//! design and says nothing (docs/behavior/behavior-backends.md).

use std::time::Duration;
use wm::testing::{Control, Fixture, Options};

#[test]
fn no_gpu_boot_composes_on_lavapipe_with_notice() {
    let mut wm = Fixture::without_gpu(Options::default());

    assert!(
        wm.vulkan(),
        "a boot without a GPU composes on Vulkan, not the CPU"
    );
    assert!(wm.lavapipe(), "the fallback device is lavapipe");
    assert!(
        wm.composed_on_gpu(),
        "the first frame was composed by Vulkan"
    );

    let notice = wm
        .renderer_notice()
        .expect("a notice says no graphics card is in use");
    assert!(
        notice.contains("No graphics card") && !notice.contains("lavapipe"),
        "plain wording: {notice}"
    );
    assert!(wm.banner_shown(), "the notice is on the banner");

    let client = wm.add_client();
    wm.client(client).create_window("app", 0x30_80_40);
    wm.advance(Duration::from_millis(20));
    assert!(wm.composed_on_gpu(), "later frames stay on Vulkan");
    assert_eq!(
        wm.frame().rgb(960, 700),
        [0x30, 0x80, 0x40],
        "the window shows"
    );
}

#[test]
fn virtual_output_composes_on_lavapipe_quietly() {
    let wm = Fixture::new();

    assert!(
        wm.vulkan() && wm.composed_on_gpu(),
        "the virtual output composes on Vulkan"
    );
    assert_eq!(wm.renderer_notice(), None, "no notice for a virtual output");
}
