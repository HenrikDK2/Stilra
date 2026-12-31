use super::super::{memory, percent, rate, write_memory, write_percent, write_rate};

#[test]
fn readings_keep_their_text() {
    let cases = [
        (memory(0), "0 MB"),
        (memory(999), "999 B"),
        (memory(1_499), "1 KB"),
        (memory(25_600_000), "26 MB"),
        (memory(3_210_000_000), "3.21 GB"),
        (percent(None), super::super::UNAVAILABLE),
        (percent(Some(12.345)), "12.3%"),
        (rate(None), super::super::UNAVAILABLE),
        (rate(Some(0.)), "0 KB/s"),
        (rate(Some(512.)), "512 B/s"),
        (rate(Some(12_345.)), "12 KB/s"),
        (rate(Some(2_500_000.)), "2.5 MB/s"),
        (rate(Some(1e17)), "100 PB/s"),
    ];
    for (text, expected) in cases {
        assert_eq!(text, expected);
    }
}

#[test]
fn writers_append_to_a_reused_buffer() {
    let mut text = String::from("x");
    write_memory(&mut text, 999);
    write_percent(&mut text, Some(1.));
    write_rate(&mut text, Some(512.));
    assert_eq!(text, "x999 B1.0%512 B/s");
}
