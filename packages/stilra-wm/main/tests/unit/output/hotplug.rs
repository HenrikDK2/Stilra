pub(crate) mod tests;
use wm::internals::output::hotplug::apply_output_states;

use wm_core::config::NamedOutput;
use wm_window::outputs::add_outputs;

#[stilra_unit::test]
fn output_swap_switches_to_a_previously_disabled_monitor_in_one_reload() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    add_outputs(&mut state, 1);
    let mut first = NamedOutput::new(&state.outputs[0].name);
    let mut second = NamedOutput::new(&state.outputs[1].name);
    second.enabled = Some(false);
    assert!(apply_output_states(
        &mut state,
        std::slice::from_ref(&second)
    ));
    assert_eq!(state.outputs[0].name, first.name);
    first.enabled = Some(false);
    assert!(apply_output_states(
        &mut state,
        std::slice::from_ref(&first)
    ));
    assert_eq!(state.outputs.len(), 1);
    assert_eq!(state.outputs[0].name, second.name);
    assert!(!apply_output_states(&mut state, &[first, second]));
    assert_eq!(state.outputs.len(), 1);
}
