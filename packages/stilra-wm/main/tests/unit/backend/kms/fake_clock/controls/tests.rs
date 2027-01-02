use std::path::PathBuf;
use stilra_sys::inotify::DirectoryWatch;
use wm::testing::internals::backend::kms::fake_clock::controls::{Controls, Pointer};
use wm::testing::internals::input::input_devices::apply::DeviceApplyState as _;
use wm::testing::internals::input::input_devices::lifecycle::DeviceLifecycleState as _;
use wm_input::devices::Spec;

#[stilra_unit::test]
fn fake_pointer_removal_retires_its_routed_hold() {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let id = state.add_input_device("fake pointer", Spec::Mouse);
    let other = state.add_input_device("other pointer", Spec::Mouse);
    let down = stilra_input::Raw {
        kind: stilra_input::codes::EV_KEY,
        code: stilra_input::codes::BTN_LEFT,
        value: 1,
        ..Default::default()
    };
    state.device_records(id, &[down]);
    state.device_records(other, &[down]);
    assert_eq!(state.seat.pointer_focus.buttons_held, 1);
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let node = file.metadata().unwrap().into();
    let mut controls = Controls {
        directory: PathBuf::new(),
        watch: DirectoryWatch::new(&[]).unwrap(),
        pointer: Some(Pointer { file, node, id }),
    };
    controls.remove(&mut state);
    assert_eq!(state.seat.pointer_focus.buttons_held, 1);
    state.remove_input_device(other);
    assert_eq!(state.seat.pointer_focus.buttons_held, 0);
}
