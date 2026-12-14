use super::*;

fn rule(message: Message) -> String {
    let [Value::String(rule)] = message.body.as_slice() else {
        panic!("expected one match rule");
    };
    rule.clone()
}

#[test]
fn subscriptions_preserve_field_order_and_wildcard_paths() {
    assert_eq!(
        rule(
            Proxy::new("", "org.example.Item")
                .signal_match(None, None)
                .unwrap()
        ),
        "type='signal',interface='org.example.Item'"
    );
    assert_eq!(
        rule(
            Proxy::new("/item", "org.example.Item")
                .match_request(Some("Changed"), Some(":1.2"), Some("café"))
                .unwrap()
        ),
        "type='signal',interface='org.example.Item',member='Changed',path='/item',sender=':1.2',arg0='café'"
    );
    assert_eq!(
        rule(
            Proxy::new("", PROPS)
                .match_request(
                    Some("PropertiesChanged"),
                    None,
                    Some("org.kde.StatusNotifierItem")
                )
                .unwrap()
        ),
        "type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.kde.StatusNotifierItem'"
    );
}

#[test]
fn absent_fields_and_present_empty_fields_remain_distinct() {
    assert_eq!(
        rule(
            Proxy::new("", "")
                .match_request(Some(""), Some(""), Some(""))
                .unwrap()
        ),
        "type='signal',interface='',member='',sender='',arg0=''"
    );
}

#[test]
fn every_quoted_match_field_preserves_the_error() {
    for index in 0..5 {
        let mut fields = ["org.example.Item", "Changed", "/item", ":1.2", "target"];
        fields[index] = "bad'field";
        let result = Proxy::new(fields[2], fields[0]).match_request(
            Some(fields[1]),
            Some(fields[3]),
            Some(fields[4]),
        );
        let error = result.expect_err("quote rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(error.to_string(), "invalid match field");
    }
}
