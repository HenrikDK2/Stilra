use super::{DEBOUNCE_FRAMES, Debounce};

#[test]
fn candidacy_must_hold_for_the_debounce_before_it_is_sent() {
    let mut counter = Debounce::default();

    for frame in 0..DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![1, 2]).is_none(), "frame {frame}");
    }

    assert_eq!(counter.observe(vec![1, 2]), Some(&[1, 2][..]));
    assert!(counter.observe(vec![1, 2]).is_none(), "already sent");

    // A flicker restarts the count and leaves what the client holds alone.
    assert!(counter.observe(vec![1]).is_none());

    for _ in 0..DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![1, 2]).is_none());
    }

    // Withdrawal is debounced alike and then sends the plain table.
    for _ in 0..=DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![]).is_none() || counter.sent.is_empty());
    }

    assert!(counter.sent.is_empty());
}
