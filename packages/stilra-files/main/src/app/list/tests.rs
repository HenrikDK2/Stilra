use super::{bytes, write_bytes};

#[test]
fn bytes_reads_in_decimal_units() {
    assert_eq!(bytes(0), "0 B");
    assert_eq!(bytes(999), "999 B");
    assert_eq!(bytes(1_000), "1.0 KB");
    assert_eq!(bytes(1_499_999), "1.5 MB");
    assert_eq!(bytes(987_300_000_000), "987.3 GB");
}

#[test]
fn write_bytes_appends_the_same_reading() {
    let mut text = String::from("x ");
    write_bytes(&mut text, 1_000_000_000_000);
    assert_eq!(text, format!("x {}", bytes(1_000_000_000_000)));
    text.clear();
    write_bytes(&mut text, 42);
    assert_eq!(text, "42 B");
}
