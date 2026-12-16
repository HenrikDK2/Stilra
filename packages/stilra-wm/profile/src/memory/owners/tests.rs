use super::Slots;

#[test]
fn slots_keep_first_seen_order_without_duplicates() {
    let mut slots = Slots::default();

    for slot in ["b", "a", "b", "c", "a"] {
        slots.insert(slot);
    }

    assert_eq!(slots.iter().collect::<Vec<_>>(), ["b", "a", "c"]);
    assert!(slots.contains("a"));
    assert!(!slots.contains("d"));
}
