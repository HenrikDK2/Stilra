use super::*;

#[test]
fn toast_and_history_invoke_only_exact_supported_keys() {
    let key = "é".repeat(64);
    let first = format!("{key}1");
    let second = format!("{key}2");
    let mut call = Message::call(
        NAME,
        PATH,
        NAME,
        "Notify",
        vec![
            Value::String("fixture".into()),
            Value::U32(0),
            Value::String(String::new()),
            Value::String("Title".into()),
            Value::String(String::new()),
            strings(&[&first, "First", &second, "Second", &key, "Exact"]),
            Value::dict_sv([("resident".into(), Value::Bool(true))]),
            Value::I32(0),
        ],
    );
    call.sender = Some(":1.100".into());
    let mut server = Notifications::default();
    server.handle(&call, &mut vec![]);
    let history = Notifications::from_snapshot(&mut server.snapshot()).unwrap();
    let toast = server.toasts().next().unwrap();
    let id = toast.id;
    let keys = [toast, &history.history()[0]].map(|item| {
        assert_eq!(item.actions.len(), 1);
        let button = &item.actions[0];
        assert!(button.is_button());
        assert_eq!(button.label, "Exact");
        button.key.clone()
    });
    for rejected in [first, second] {
        assert!(server.action(id, &rejected, None).is_empty());
    }
    for accepted in keys {
        let messages = server.action(id, &accepted, None);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].destination, call.sender);
        assert_eq!(messages[0].member.as_deref(), Some("ActionInvoked"));
        assert!(
            matches!(messages[0].body.as_slice(), [Value::U32(sent), Value::String(name)] if *sent == id && name == &key)
        );
    }
}

#[test]
fn transient_delivery_changes_history_only_on_eviction_or_retention_change() {
    let mut state = Notifications::default();
    let mut notify = |replaces: u32, transient: bool, persistent: bool| {
        let mut call = Message::call(
            NAME,
            PATH,
            NAME,
            "Notify",
            vec![
                Value::String("app".into()),
                Value::U32(replaces),
                Value::String(String::new()),
                Value::String("title".into()),
                Value::String(String::new()),
                strings(&[]),
                Value::dict_sv([("transient".into(), Value::Bool(transient))]),
                Value::I32(0),
            ],
        );
        call.sender = Some(":1.5".into());
        let mut changes = vec![];
        state.handle(&call, &mut changes);
        let id = state.history[0].id;
        assert!(changes.contains(&Change::Deliver(id)));
        assert_eq!(changes.contains(&Change::Notifications), persistent);
        id
    };
    let id = notify(0, true, false);
    assert_eq!(notify(id, true, false), id);
    notify(id, false, true);
    notify(id, true, true);
    for _ in 1..HISTORY_LIMIT {
        notify(0, false, true);
    }
    notify(0, true, false);
    notify(0, true, true);
}
