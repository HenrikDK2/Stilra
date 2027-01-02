use super::*;

fn configure(fixture: &mut Fixture, target: usize, combo: &str) {
    let config = Config::parse(
        &format!("app target {{\n global-keys = {combo}\n}}\n"),
        Mods::SUPER,
    )
    .unwrap();
    let id = fixture.peer(target).probe.window;
    let state = &mut fixture.harness.state;
    let surface = state
        .surfaces
        .iter_mut()
        .find(|surface| surface.id == id)
        .unwrap();
    surface.mapped = true;
    surface.window.app_id = Some("target".into());
    surface.window.pass_combos.push(config.keys.pass[0].combo);
    state.seat.keys = config.keys;
    for keyboard in &mut state.seat.keyboards {
        keyboard.enable_routing();
    }
}

#[stilra_unit::test]
fn pass_modifier_uses_pre_state_for_catchup_and_post_state_after_key() {
    let mut fixture = Fixture::new();
    let other = fixture.add_peer();
    fixture.peer(other).probe.background_keys = true;
    configure(&mut fixture, other, "Shift+Left-Shift");
    events(&mut fixture, 0);
    events(&mut fixture, other);
    fixture.key(SHIFT, true);
    fixture.key(SHIFT, false);
    assert_eq!(
        events(&mut fixture, 0),
        [
            Key(SHIFT, true),
            Modifiers(SHIFTED),
            Key(SHIFT, false),
            Modifiers(CLEAR)
        ]
    );
    assert_eq!(
        events(&mut fixture, other),
        [
            Modifiers(CLEAR),
            Key(SHIFT, true),
            Modifiers(SHIFTED),
            Modifiers(SHIFTED),
            Key(SHIFT, false),
            Modifiers(CLEAR)
        ]
    );
}

#[stilra_unit::test]
fn background_pass_letter_still_sees_the_shift_it_did_not_receive() {
    let mut fixture = Fixture::new();
    let other = fixture.add_peer();
    fixture.peer(other).probe.background_keys = true;
    configure(&mut fixture, other, "Shift+B");
    fixture.key(SHIFT, true);
    events(&mut fixture, 0);
    events(&mut fixture, other);
    fixture.key(KEY, true);
    assert_eq!(events(&mut fixture, 0), [Key(KEY, true)]);
    assert_eq!(
        events(&mut fixture, other),
        [Modifiers(SHIFTED), Key(KEY, true)]
    );
}
