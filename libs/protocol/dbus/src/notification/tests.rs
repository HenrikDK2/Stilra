use super::*;

#[test]
fn error_notice_matches_the_desktop_notification_wire_contract() {
    let call = error_notice(
        "Files",
        "files",
        "Network connection failed",
        "Access denied. Check the account and share permissions.",
    );
    assert_eq!(
        call.body
            .iter()
            .map(|value| value.ty().signature())
            .collect::<String>(),
        "susssasa{sv}i"
    );
    assert_eq!(call.flags & 1, 1);
    assert_eq!(
        call.body[3],
        Value::String("Network connection failed".into())
    );
    assert_eq!(call.body[7], Value::I32(-1));
}

#[test]
fn notice_text_is_bounded_and_cannot_add_markup() {
    let text = format!("<b>Retry & check</b>\n{}", "é".repeat(600));
    let call = error_notice("Files", "files", "Network connection failed", &text);
    let Value::String(body) = &call.body[4] else {
        panic!("notification body");
    };
    assert!(body.starts_with("&lt;b&gt;Retry &amp; check&lt;/b&gt;"));
    assert!(!body.contains(['<', '>', '\n']));
    assert_eq!(body.chars().filter(|&value| value == 'é').count(), 492);
}
