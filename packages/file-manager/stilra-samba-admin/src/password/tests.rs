use super::*;

#[test]
fn helper_accepts_only_one_complete_utf8_line_and_confirms_it_twice() {
    for value in [" x λ ".to_string(), "a".repeat(MAX_BYTES)] {
        let line = format!("{value}\n");
        let mut reader = replacement(line.as_bytes()).unwrap();
        let mut actual = String::new();
        reader.read_to_string(&mut actual).unwrap();
        assert_eq!(actual, line.repeat(2));
    }
    for line in [
        &b""[..],
        b"\n",
        b"no terminator",
        b"a\nmore",
        b"a\nmore\n",
        b"a\r\n",
        b"a\0\n",
        b"\xff\n",
        format!("{}\n", "a".repeat(MAX_BYTES + 1)).as_bytes(),
    ] {
        assert!(matches!(replacement(line), Err(Error::Invalid)));
    }
}
