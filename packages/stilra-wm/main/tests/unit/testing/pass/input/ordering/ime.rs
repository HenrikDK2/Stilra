use super::*;

#[stilra_unit::test]
fn asynchronous_ime_forwarding_orders_each_stream_without_echoing_itself() {
    let mut fixture = Fixture::new();
    let (ime, keyboard, _input) = fixture.ime();
    fixture.peer(ime).probe.forward = Some(keyboard);
    events(&mut fixture, 0);
    grabbed(&mut fixture, ime);
    fixture.key(SHIFT, true);
    assert_eq!(
        grabbed(&mut fixture, ime),
        [Modifiers(CLEAR), Key(SHIFT, true), Modifiers(SHIFTED)]
    );
    // The existing upstream contract also publishes state to the app before
    // asynchronous forwarding. It is not a fabricated downstream key edge.
    assert_eq!(events(&mut fixture, 0), [Modifiers(SHIFTED)]);
    fixture.pump();
    assert_eq!(
        events(&mut fixture, 0),
        [Key(SHIFT, true), Modifiers(SHIFTED)]
    );
    assert!(grabbed(&mut fixture, ime).is_empty());
    fixture.key(SHIFT, false);
    assert_eq!(grabbed(&mut fixture, ime), [Key(SHIFT, false)]);
    fixture.pump();
    assert_eq!(
        events(&mut fixture, 0),
        [Key(SHIFT, false), Modifiers(CLEAR)]
    );
    assert!(grabbed(&mut fixture, ime).is_empty());
}

#[stilra_unit::test]
fn forwarded_modifier_release_keeps_the_other_sources_mask() {
    let mut fixture = Fixture::new();
    let (ime, keyboard, _input) = fixture.ime();
    fixture.key(SHIFT, true);
    keyboard.key(1, SHIFT, 1);
    fixture.pump();
    events(&mut fixture, 0);
    grabbed(&mut fixture, ime);
    keyboard.key(2, SHIFT, 0);
    fixture.pump();
    assert_eq!(
        events(&mut fixture, 0),
        [Key(SHIFT, false), Modifiers(SHIFTED)]
    );
    assert!(grabbed(&mut fixture, ime).is_empty());
    fixture.key(SHIFT, false);
    assert_eq!(
        grabbed(&mut fixture, ime),
        [Key(SHIFT, false), Modifiers(CLEAR)]
    );
    assert_eq!(events(&mut fixture, 0), [Modifiers(CLEAR)]);
}

#[stilra_unit::test]
fn reactivated_ime_catches_up_to_the_pre_key_mask() {
    let mut fixture = Fixture::new();
    let (ime, _keyboard, input) = fixture.ime();
    input.disable();
    input.commit();
    fixture.pump();
    grabbed(&mut fixture, ime);
    fixture.key(SHIFT, true);
    assert!(grabbed(&mut fixture, ime).is_empty());
    input.enable();
    input.commit();
    fixture.pump();
    fixture.key(KEY, true);
    assert_eq!(
        grabbed(&mut fixture, ime),
        [Modifiers(SHIFTED), Key(KEY, true)]
    );
}

#[stilra_unit::test]
fn inactive_grab_closes_its_modifier_key_before_the_resulting_mask() {
    let mut fixture = Fixture::new();
    let (ime, _keyboard, input) = fixture.ime();
    fixture.key(SHIFT, true);
    input.disable();
    input.commit();
    fixture.pump();
    grabbed(&mut fixture, ime);
    events(&mut fixture, 0);
    fixture.key(SHIFT, false);
    assert_eq!(
        grabbed(&mut fixture, ime),
        [Key(SHIFT, false), Modifiers(CLEAR)]
    );
    assert_eq!(events(&mut fixture, 0), [Modifiers(CLEAR)]);
}
