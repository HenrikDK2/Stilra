use super::*;

#[test]
fn pointer_tracks_new_data_but_keyboard_holds_selection() {
    let mut app = fixture();
    history(&mut app);
    app.switch(Hit::Performance);
    app.pointer = Some(app.charts().hero.center());
    app.inspect_graph();
    let initial = app.performance.inspected.unwrap();
    for t in [902, 904] {
        let mut snapshot = app.snapshot.clone();
        snapshot.detail.current = Arc::new(DetailPoint {
            at: Duration::from_secs(t),
            ..Default::default()
        });
        snapshot
            .detail
            .history
            .push(snapshot.detail.current.clone());
        app.received(snapshot);
        if t == 902 {
            assert_eq!(
                app.performance.inspected,
                Some(initial + Duration::from_secs(2))
            );
            press(&mut app, key::LEFT, key::NONE);
        }
        assert_eq!(app.performance.inspected, Some(initial));
    }
}
