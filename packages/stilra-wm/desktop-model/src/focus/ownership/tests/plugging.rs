//! Any number of monitors, coming and going in any order.

use super::*;

#[test]
fn no_monitor_at_all_changes_nothing_and_an_eleventh_stays_off() {
    let mut desk = Desk::new(Numbered, "ab");
    desk.press(2);
    let before = desk.shown();
    assert_eq!(desk.connect(""), "");
    assert_eq!(desk.shown(), before);

    let mut desk = Desk::new(Numbered, "bcdefghijk");
    assert_eq!(
        desk.connect("abcdefghijkl"),
        "al",
        "the last two to connect"
    );
    assert_eq!(desk.shown().0, (1..=10).collect::<Vec<_>>());
    assert_eq!(desk.connect("acdefghijkl"), "l", "a takes the place of b");
    assert_eq!(desk.connect("abcl"), "", "room for all again");
}

/// Named risk: some order of plugging, rule changes and switching loses a window, shows a
/// workspace twice, or shows an owned one on another monitor.
#[test]
fn windows_and_workspaces_survive_any_order_of_events() {
    for seed in 1..=8u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut random = move |bound: usize| {
            // xorshift64
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let mut desk = Desk::new(Free, "a");
        let mut homes = std::collections::BTreeMap::new();

        for id in 1..=20 {
            desk.press(random(10) + 1);
            let floating = (id % 4 == 0).then_some(Rect::new(50, 50, 300, 200));
            desk.model.insert_with_geometry(id, None, floating);
            homes.insert(id, desk.model.workspace_of(id));
        }

        for step in 0..1000 {
            let event = random(6);
            match event {
                0 | 1 => {
                    let mask = random(1 << 12);
                    let letters: String = ('a'..='l')
                        .enumerate()
                        .filter(|(index, _)| mask & (1 << index) != 0)
                        .map(|(_, letter)| letter)
                        .collect();
                    desk.connect(&letters);
                }
                2 => {
                    desk.rules.mode = [Free, Numbered][random(2)];
                    desk.rules.primary = random(12) as u32 + 1;
                    desk.rules.primary_chosen = random(2) == 0;
                }
                3 => {
                    let letter = char::from(b'a' + random(12) as u8);
                    let first = random(9) + 1;
                    let list = [vec![], vec![first, first + 1]];
                    desk.list(letter, &list[random(2)]);
                }
                4 => desk.press(random(10) + 1),
                _ => desk.model.focus_monitor(random(12)),
            }

            let context = format!("seed {seed} step {step}");
            for (&id, &home) in &homes {
                assert_eq!(desk.model.workspace_of(id), home, "{context} window {id}");
            }
            let (mut shown, focused) = desk.shown();
            assert!(focused < shown.len(), "{context}");
            for (monitor, number) in shown.iter().enumerate() {
                let owner = desk.model.owner(number - 1);
                let borrowed = owner.is_some_and(|owner| owner != monitor);
                let better = (1..=WORKSPACES).find(|other| {
                    let owner = desk.model.owner(other - 1);
                    !shown.contains(other) && owner.is_none_or(|owner| owner == monitor)
                });
                // Monitors look for a better one when the set or the rules change.
                assert!(
                    event > 1 || !borrowed || better.is_none(),
                    "{context} monitor {monitor} borrows {number}, not {better:?}"
                );
            }
            shown.sort_unstable();
            shown.dedup();
            assert_eq!(shown.len(), desk.model.monitors.len(), "{context}");
        }
    }
}

/// The chosen primary monitor takes number one when it first arrives. A monitor that wakes
/// from standby or comes back is no new one, and no window ever moves.
#[test]
fn only_the_first_arrival_of_the_chosen_monitor_moves_numbers_up() {
    let mut desk = Desk::before_startup(Numbered);
    desk.rules.primary = 2;
    desk.rules.primary_chosen = true;
    desk.connect("ac");
    for number in 1..=4 {
        desk.press(number);
        desk.model.insert_with_geometry(number as u32, None, None);
    }
    let places = |desk: &Desk| [1, 2, 3, 4].map(|id| desk.model.workspace_of(id));
    let numbers = |desk: &Desk| [1, 2, 3].map(|id| desk.model.monitor_number(id - 1));
    let before = places(&desk);
    assert_eq!(numbers(&desk), [Some(1), Some(2), None]);

    desk.connect("abc");
    let (settled, shown) = (numbers(&desk), desk.shown().0);
    assert_eq!(settled, [Some(2), Some(1), Some(3)]);
    for set in ["ac", "c", "bc", "b", "ab", "abc"] {
        desk.connect(set);
        assert_eq!(places(&desk), before, "{set}");
    }
    assert_eq!((numbers(&desk), desk.shown().0), (settled, shown));
}
