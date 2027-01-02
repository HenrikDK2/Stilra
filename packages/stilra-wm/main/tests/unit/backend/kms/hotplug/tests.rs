//! How the wakeups of an input device are named.

#[stilra_unit::test]
fn a_mouse_with_keys_is_not_reported_as_only_a_keyboard() {
    use stilra_sys_display::evdev;
    use wm::testing::internals::backend::kms::hotplug::evdev_wakeup_name;

    let name = evdev_wakeup_name;
    assert_eq!(name(evdev::Kind::Keyboard, true), "evdev: keyboard+mouse");
    assert_eq!(name(evdev::Kind::Keyboard, false), "evdev: keyboard");
    assert_eq!(name(evdev::Kind::Mouse, true), "evdev: mouse");
}
