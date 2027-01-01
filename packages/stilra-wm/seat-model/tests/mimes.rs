use wm_seat_model::mimes::{MAX_MIME_BYTES, MAX_MIMES, add};

#[test]
fn list_is_bounded_and_deduplicated() {
    let mut list = Vec::new();
    for n in 0..1000 {
        add(&mut list, format!("type/{n}"));
        add(&mut list, "type/0".to_owned());
    }
    add(&mut list, "x".repeat(MAX_MIME_BYTES + 1));
    assert_eq!(list.len(), MAX_MIMES);
    assert_eq!(list.iter().filter(|m| *m == "type/0").count(), 1);
}
