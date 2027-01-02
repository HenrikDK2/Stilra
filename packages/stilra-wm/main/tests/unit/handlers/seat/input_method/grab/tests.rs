use wm::testing::internals::handlers::seat::input_method::grab::live;

#[stilra_unit::test]
fn grab_is_dead_while_locked_or_without_text_input() {
    assert!(live(false, true));
    assert!(
        !live(true, true),
        "locked session must not feed the IME grab"
    );
    assert!(!live(false, false), "no enabled text input");
    assert!(!live(true, false));
}
