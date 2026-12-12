use super::*;

#[test]
fn pending_seek_survives_a_refresh_of_the_same_track() {
    use crate::{Players, Request, Transport};
    let mut players = Players::default();
    let mut player = recording();
    player.ready = true;
    let pending = Transport::SetPosition(player.seek_target().unwrap(), 10);
    players.players.insert(player.name.clone(), player);

    for (title, valid) in [
        ("concert", true),
        ("another concert", false),
        ("concert", false),
    ] {
        let request = Request {
            name: "browser".into(),
            owner: ":1.1".into(),
            application: false,
        };
        let props = Value::dict_sv([
            metadata(title, 120_000_000),
            ("PlaybackStatus".into(), Value::String("Playing".into())),
            ("Position".into(), Value::I64(21_000_000)),
            ("CanControl".into(), Value::Bool(true)),
            ("CanSeek".into(), Value::Bool(true)),
        ]);
        assert!(players.apply_snapshot(request, &props));
        let refreshed = players.all().next().unwrap();
        assert_eq!(refreshed.command(pending).is_some(), valid);
    }
}
