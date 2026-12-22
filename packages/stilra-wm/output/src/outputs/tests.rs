use super::*;

fn monitor(id: u32, connector: &str) -> Output {
    let mut output = Output::new(id, 800, 600);
    output.name = connector.into();
    output
}

fn primary_block(name: &str) -> NamedOutput {
    let mut settings = NamedOutput::new(name);
    settings.primary = true;
    settings
}

#[test]
fn the_primary_is_the_chosen_one_then_the_built_in_one_then_the_first() {
    let mut outputs = vec![monitor(4, "DP-2"), monitor(2, "DP-1")];
    assert_eq!(primary(&outputs, &[]), 1, "connected first");
    outputs.push(monitor(5, "eDP-1"));
    assert_eq!(primary(&outputs, &[]), 2, "built in");
    outputs[0].description = "ACM Wide 42".into();
    let named = [primary_block("ACM Wide 42")];
    assert_eq!(primary(&outputs, &named), 0, "chosen");
    outputs.remove(0);
    assert_eq!(primary(&outputs, &named), 1, "a stand-in while it is away");
}
