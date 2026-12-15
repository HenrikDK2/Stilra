use super::{Event, Outputs};

fn output(name: &str, hdr: u32) -> Event {
    Event::Output {
        name: name.into(),
        x: -300,
        y: 240,
        width: 1920,
        height: 1080,
        scale: 150,
        refresh_mhz: 59_940,
        hdr,
    }
}

#[test]
fn output_updates_preserve_order_and_decode_mode() {
    let mut outputs = Outputs::default();
    assert!(outputs.apply_output_event(output("A", 2)).is_none());
    assert!(outputs.apply_output_event(output("B", 0)).is_none());
    let mode = outputs[0].mode;
    assert_eq!((mode.x, mode.y), (-300, 240));
    assert_eq!((mode.width, mode.height), (1920, 1080));
    assert_eq!((mode.scale, mode.refresh_mhz), (150, 59_940));
    assert!(mode.hdr);

    assert!(outputs.apply_output_event(output("A", 0)).is_none());
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].name, "A");
    assert!(!outputs[0].mode.hdr);
    assert_eq!(outputs[1].name, "B");
}

#[test]
fn transform_only_applies_to_the_current_output() {
    let mut outputs = Outputs::default();
    let transform = || Event::OutputTransform {
        name: "A".into(),
        transform: 2,
    };
    assert!(outputs.apply_output_event(transform()).is_none());
    assert!(outputs.is_empty());

    assert!(outputs.apply_output_event(output("A", 1)).is_none());
    assert!(outputs.apply_output_event(transform()).is_none());
    assert_eq!(outputs[0].transform, 2);
    assert!(outputs.apply_output_event(output("A", 1)).is_none());
    assert_eq!(outputs[0].transform, 0);
    assert!(
        outputs
            .apply_output_event(Event::OutputRemoved { name: "A".into() })
            .is_none()
    );
    assert!(outputs.is_empty());
}

#[test]
fn picker_and_topology_handlers_keep_their_own_events() {
    let mut outputs = Outputs::default();
    assert!(matches!(
        outputs.apply_output_event(Event::Done),
        Some(Event::Done)
    ));
    assert!(matches!(
        outputs.apply_output_event(Event::ToplevelRemoved { handle: 2 }),
        Some(Event::ToplevelRemoved { handle: 2 })
    ));
    assert!(matches!(
        outputs.apply_output_event(Event::LastRegion {
            output: "A".into(),
            x: 0,
            y: 0,
            width: 42,
            height: 42,
        }),
        Some(Event::LastRegion { width: 42, output, .. }) if output == "A"
    ));
}
