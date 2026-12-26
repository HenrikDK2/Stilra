use super::*;

#[test]
fn idle_requires_complete_dispatch_and_timer_evidence() {
    let valid = r#"{"timers":[{"file":"main","line":2}],"sources":[{"dispatches":1,"no_work_dispatches":0,"cpu_p50_ns":0,"cpu_max_ns":1}]}"#;
    for key in [
        "timers",
        "dispatches",
        "no_work_dispatches",
        "cpu_p50_ns",
        "cpu_max_ns",
    ] {
        let text = valid.replace(&format!("\"{key}\""), "\"absent\"");
        assert!(
            dispatches(&stilra_json::parse(text.as_bytes()).unwrap()).is_err(),
            "{key}"
        );
    }

    assert!(dispatches(&stilra_json::parse(valid.as_bytes()).unwrap()).is_ok());
    assert!(
        dispatches(
            &stilra_json::parse(valid.replace("dispatches\":1", "dispatches\":0").as_bytes())
                .unwrap()
        )
        .is_err()
    );
}
