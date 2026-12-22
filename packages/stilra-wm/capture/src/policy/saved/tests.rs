use super::*;

#[test]
fn only_complete_representable_grants_round_trip() {
    let exe = "/opt/é ditor";
    assert!(recordable(exe));

    for invalid in ["", "relative", "/a\rb", "/a\nb", "/a\0b"] {
        assert!(!recordable(invalid));
    }

    let record = format!("v2\t1\t2\t3\t4\t{exe}");
    let text = format!("{exe}\n{record}\n/old\r\n\n{record}");
    assert_eq!(
        records(&text)
            .map(|image| image.record())
            .collect::<Vec<_>>(),
        [record]
    );
}
