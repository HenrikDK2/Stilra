use super::*;

#[test]
fn live_peer_back_restores_deep_scroll() {
    let mut data = listed();
    let peers = &mut data.networks[0].peers.as_mut().unwrap().list;
    for i in 3..40 {
        peers.push(peer(
            &format!("{i:010}"),
            "Node",
            Source::Directory,
            "10.0.0.1",
        ));
    }

    let mut view = shown(&data);
    view.offset = 500;
    render(&mut view, &data);
    let target = row("0000000015");
    assert!(rect_of(&view, &target).intersects(view.viewport));
    view.focus = Some(target.clone());
    press(&mut view, 28, &data);
    render(&mut view, &data);
    press(&mut view, 1, &data);
    render(&mut view, &data);
    assert!(view.focus == Some(target));
    assert_eq!(view.offset, 500);
}
#[test]
fn changed_peer_invalidates_open_menu() {
    let mut data = listed();
    let mut view = shown(&data);
    let at = rect_of(&view, &row("2222222222")).center();
    tap(&mut view, at, BUTTON_RIGHT, &data);
    assert!(view.menu.is_some());
    let peer = &mut data.networks[0].peers.as_mut().unwrap().list[1];
    peer.name.source = Source::Directory;
    peer.addresses.clear();
    view.refresh(&data);
    assert!(view.menu.is_none());
}
