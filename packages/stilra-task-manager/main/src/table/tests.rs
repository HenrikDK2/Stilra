use super::pid_contains;

#[test]
fn pid_contains_matches_decimal_text() {
    for pid in [0, 7, 10, 1234, 40_960, u32::MAX] {
        let text = pid.to_string();
        for needle in [
            "",
            "0",
            "1",
            "7",
            "12",
            "234",
            "96",
            "4294967295",
            "99999999999",
        ] {
            assert_eq!(
                pid_contains(pid, needle),
                text.contains(needle),
                "{pid} {needle}"
            );
        }
    }
}
