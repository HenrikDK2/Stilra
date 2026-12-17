//! A client's tokens cannot push out the ones the compositor issued, and are capped.
use super::*;

fn client(n: u64) -> Option<u64> {
    Some(n)
}

#[stilra_unit::test]
fn client_tokens_never_evict_compositor_tokens() {
    let mut activation = Activation::default();
    let launch = activation.issue(true);

    for _ in 0..1000 {
        activation.issue_owned(true, client(1));
    }

    assert!(activation.redeem(&launch), "the launch token survived");
}

#[stilra_unit::test]
fn one_client_holds_a_bounded_number_of_tokens() {
    let mut activation = Activation::default();
    let first = activation.issue_owned(true, client(1));

    for _ in 0..CLIENT_TOKENS * 4 {
        activation.issue_owned(true, client(1));
    }

    let held = activation
        .issued
        .iter()
        .filter(|issued| issued.owner == client(1))
        .count();
    assert!(held <= CLIENT_TOKENS + 1, "{held} tokens held");
    assert!(!activation.redeem(&first), "its oldest token was forgotten");
}
