use super::*;
use panel_media::{Audio, Endpoint};

fn source(index: u32, name: &str, muted: bool) -> Endpoint {
    Endpoint {
        index,
        name: name.into(),
        label: name.into(),
        muted,
        volume: vec![65_536],
        icon: None,
    }
}

fn audio(muted: bool) -> Audio {
    Audio {
        inputs: vec![source(3, "other", !muted), source(7, "mic", muted)],
        default_input_name: Some("mic".into()),
        available: true,
        ..Audio::default()
    }
}

#[test]
fn indicator_follows_default_source_mute() {
    assert_eq!(muted_source(&audio(true)), Some(7));
    assert_eq!(muted_source(&audio(false)), None);
}

#[test]
fn no_indicator_without_a_ready_default_source() {
    let mut unready = audio(true);
    unready.available = false;
    assert_eq!(muted_source(&unready), None);

    let mut missing = audio(true);
    missing.default_input_name = None;
    assert_eq!(muted_source(&missing), None);
}
