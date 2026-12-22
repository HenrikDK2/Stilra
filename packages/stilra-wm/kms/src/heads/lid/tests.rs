use super::hidden;

#[test]
fn a_closed_lid_hides_the_laptop_screen_beside_a_monitor() {
    let lit = ["eDP-1", "DP-3"];
    assert!(hidden("eDP-1", lit.into_iter()));
    assert!(!hidden("DP-3", lit.into_iter()));
    assert!(!hidden("eDP-1", ["eDP-1"].into_iter()));
    assert!(!hidden("eDP-1", ["eDP-1", "DSI-1"].into_iter()));
    assert!(!hidden("eDP-1", std::iter::empty()));
}
