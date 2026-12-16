use super::hex_lines;

#[test]
fn addresses_are_lowercase_hex_lines() {
    assert_eq!(hex_lines(&[0xdead_beef_u64, 0, 255]), "deadbeef\n0\nff\n");
    assert_eq!(hex_lines::<i128>(&[]), "");
}
