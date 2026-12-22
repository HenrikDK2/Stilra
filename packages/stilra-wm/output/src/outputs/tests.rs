use super::*;

fn monitor(id: u32, connector: &str, monitor: &str) -> Output {
    let mut output = Output::new(id, 800, 600);
    output.name = connector.into();
    output.monitor = monitor.into();
    output
}

fn primary_block(name: &str) -> NamedOutput {
    let mut settings = NamedOutput::new(name);
    settings.primary = true;
    settings
}

#[test]
fn the_primary_is_the_chosen_one_then_the_built_in_one_then_the_first() {
    let mut outputs = vec![monitor(4, "DP-2", "b"), monitor(2, "DP-1", "a")];
    assert_eq!(primary(&outputs, &[]), 1, "connected first");
    outputs.push(monitor(5, "eDP-1", "c"));
    assert_eq!(primary(&outputs, &[]), 2, "built in");
    outputs[0].description = "ACM Wide 42".into();
    let named = [primary_block("ACM Wide 42")];
    assert_eq!(primary(&outputs, &named), 0, "chosen");
    outputs.remove(0);
    assert_eq!(primary(&outputs, &named), 1, "a stand-in while it is away");
}

#[test]
fn a_returning_monitor_is_recognised_on_any_connector() {
    let mut away = [
        monitor(1, "DP-1", "ACM-0001-42"),
        monitor(2, "DP-2", "ACM-0001-42"),
        monitor(3, "DP-3", "ACM-0002-7"),
    ];
    assert_eq!(returning(&away, "ACM-0002-7", "DP-3"), None, "turned off");
    for output in &mut away {
        output.connected = false;
    }
    assert_eq!(returning(&away, "ACM-0002-7", "DP-9"), Some(2));
    assert_eq!(returning(&away, "ACM-0001-42", "DP-2"), Some(1), "twins");
    assert_eq!(returning(&away, "ACM-0003-1", "DP-1"), None, "another one");
}
