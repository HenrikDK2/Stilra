use super::*;

#[test]
fn visible_owner_wins_over_shared_entry() {
    let mut list = List::open(vec![]);
    list.run(vec![app("Foo"), app("Bar")]);
    list.set_silent("Foo", THIRTY, Kept::No);
    let mut other = stream(9, "Bar", FULL);
    other.app.entry = sound("Foo").entry;
    assert!(list.play(vec![other]).is_empty());
    assert_eq!(list.play(vec![stream(10, "Foo", FULL)]).len(), 1);
}
#[test]
fn older_store_cannot_confirm_unsent_change() {
    let mut list = List::open(vec![]);
    let old = list.set_silent("Firefox", THIRTY, Kept::No);
    let id = list.id("Firefox");
    list.apps.set(id, Some(500), None);
    list.apps.stored(&old.app);
    assert_eq!(
        list.play(vec![stream(9, "Firefox", THIRTY)])[0].volume,
        [500, 500]
    );
}

#[test]
fn fallback_only_changes_mute_when_needed() {
    for muted in [false, true] {
        let mut list = List::open(vec![]);
        list.set_silent("Firefox", THIRTY, Kept::No);
        let mut starting = stream(9, "Firefox", FULL);
        starting.muted = muted;
        assert_eq!(list.play(vec![starting])[0].mute, muted.then_some(false));
    }
}

#[test]
fn shared_visible_instances_do_not_write_a_common_level() {
    let mut list = List::open(vec![]);
    let mut first = app("Browser");
    first.pids.push(71);
    let mut second = app("Browser");
    second.pids.push(72);
    second.key = "browser-second".into();
    list.run(vec![first, second]);
    let id = list.apps.rows[0].id;
    list.apps.set(id, Some(THIRTY), None);
    assert!(list.apps.unsent().is_empty());

    let mut other = stream(9, "Browser", FULL);
    other.app.pid = Some(72);
    assert!(list.play(vec![other]).is_empty());
    let mut mine = stream(10, "Browser", FULL);
    mine.app.pid = Some(71);
    assert_eq!(list.play(vec![mine])[0].index, 10);
}
