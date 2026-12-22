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

#[test]
fn touch_covers_the_named_output_else_the_built_in_one() {
    let mut outputs = vec![monitor(1, "DP-1"), monitor(2, "eDP-1"), monitor(3, "DP-2")];
    outputs[2].description = "ACM Pen 42".into();
    assert_eq!(touched(&outputs, None), 1);
    assert_eq!(touched(&outputs, Some("DP-1")), 0);
    assert_eq!(touched(&outputs, Some("ACM Pen 42")), 2);
    assert_eq!(touched(&outputs, Some("DP-9")), 1, "unplugged");
    outputs.remove(1);
    assert_eq!(touched(&outputs, None), 0);
}

fn placed(positions: &[Option<(i32, i32)>]) -> Vec<(i32, i32)> {
    let mut outputs: Vec<_> = (1..)
        .zip(positions)
        .map(|(id, &position)| {
            let mut output = Output::new(id, 800, 600);
            output.configured_position = position;
            output
        })
        .collect();
    place_in_row(&mut outputs);
    outputs.iter().map(|output| output.position).collect()
}

#[test]
fn outputs_line_up_unless_the_config_places_them() {
    assert_eq!(placed(&[None, None, None]), [(0, 0), (800, 0), (1600, 0)]);
    let above = [None, Some((0, -600)), None];
    assert_eq!(placed(&above), [(0, 0), (0, -600), (800, 0)]);
    let gap = [None, Some((2000, 50))];
    assert_eq!(
        placed(&gap),
        [(0, 0), (2000, 50)],
        "a gap is the user's choice"
    );
}

#[test]
fn no_output_covers_another() {
    let same = [Some((0, 0)), Some((0, 0)), Some((0, 0))];
    assert_eq!(placed(&same), [(0, 0), (800, 0), (1600, 0)]);
    let over_the_first = [None, Some((100, 0))];
    assert_eq!(
        placed(&over_the_first),
        [(900, 0), (100, 0)],
        "the chosen one stays"
    );
}
