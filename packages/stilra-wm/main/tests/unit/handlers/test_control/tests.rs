use wm::testing::internals::handlers::test_control::matches;

// Risk: a prefix or empty secret unlocking the control global.
#[stilra_unit::test]
fn secret_must_match_exactly() {
    let secret = b"0123456789abcdef0123456789abcdef";
    assert!(matches(secret, secret));
    assert!(!matches(secret, b"0123456789abcdef"));
    assert!(!matches(secret, b""));
    assert!(!matches(secret, b"0123456789abcdef0123456789abcdeX"));
}
