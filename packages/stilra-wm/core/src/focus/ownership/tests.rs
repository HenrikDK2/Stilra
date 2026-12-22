mod plugging;

use super::*;
use crate::{config::Config, keymap::Mods};

/// Monitors side by side, connected by letter: a and c are 1920 wide, b and the rest 1280.
struct Desk {
    model: Desktop,
    rules: WorkspaceRules,
    lists: [WorkspaceSet; 12],
}

fn set(numbers: &[usize]) -> WorkspaceSet {
    let mut set = WorkspaceSet::default();
    for number in numbers {
        assert!(set.insert(number - 1));
    }
    set
}

/// Connects monitors with these areas, which are their logical ones too.
pub(in crate::focus) fn connect(model: &mut Desktop, areas: &[Rect]) {
    let connected: Vec<_> = (1..)
        .zip(areas)
        .map(|(id, &area)| ConnectedMonitor {
            id,
            area,
            logical: area,
            workspaces: WorkspaceSet::default(),
        })
        .collect();
    let off = model.connect_monitors(&connected, &WorkspaceRules::default());
    assert!(off.is_empty());
}

impl Desk {
    fn new(mode: WorkspaceMode, connected: &str) -> Self {
        let mut desk = Self::before_startup(mode);
        desk.connect(connected);
        desk
    }

    fn before_startup(mode: WorkspaceMode) -> Self {
        let layouts = Config::parse("", Mods::SUPER).unwrap().layouts;
        Self {
            model: Desktop::new(layouts, 1920, 1080),
            rules: WorkspaceRules {
                mode,
                primary: 1,
                ..WorkspaceRules::default()
            },
            lists: Default::default(),
        }
    }

    /// Returns the letters of the monitors that stay off.
    fn connect(&mut self, letters: &str) -> String {
        let mut x = 0;
        let connected: Vec<_> = letters
            .bytes()
            .map(|letter| {
                let index = usize::from(letter - b'a');
                let area = Rect::new(
                    x,
                    0,
                    if matches!(letter, b'a' | b'c') {
                        1920
                    } else {
                        1280
                    },
                    1080,
                );
                x += area.w;
                ConnectedMonitor {
                    id: index as u32 + 1,
                    area,
                    logical: area,
                    workspaces: self.lists[index],
                }
            })
            .collect();
        let off = self.model.connect_monitors(&connected, &self.rules);
        off.into_iter()
            .map(|id| char::from(b'a' + id as u8 - 1))
            .collect()
    }

    /// Gives a monitor a list, as a reload would before it connects the monitors again.
    fn list(&mut self, letter: char, numbers: &[usize]) {
        self.lists[letter as usize - 'a' as usize] = set(numbers);
        self.rules.listed = WorkspaceSet::default();
        for workspace in self.lists.iter().flat_map(|list| list.iter()) {
            self.rules.listed.insert(workspace);
        }
    }

    /// What each monitor shows, as workspace numbers, then the index of the focused one.
    fn shown(&self) -> (Vec<usize>, usize) {
        let monitors = 0..self.model.monitors.len();
        let shown = monitors.map(|m| self.model.workspace_on(m).unwrap() + 1);
        (shown.collect(), self.model.focused_monitor())
    }

    /// Mod+`number`.
    fn press(&mut self, number: usize) {
        self.model.switch(number - 1);
    }
}

use WorkspaceMode::{Free, Numbered};

#[test]
fn free_monitors_take_the_lowest_free_workspace_and_get_theirs_back() {
    let mut desk = Desk::new(Free, "a");
    desk.press(2);
    desk.connect("ab");
    assert_eq!(desk.shown(), (vec![2, 1], 0));
    desk.model.focus_monitor(1);
    desk.press(5);
    desk.connect("a");
    assert_eq!(desk.shown(), (vec![2], 0));
    desk.connect("ab");
    assert_eq!(desk.shown(), (vec![2, 5], 0), "the one it showed before");

    desk.connect("a");
    desk.press(5);
    desk.connect("ab");
    assert_eq!(desk.shown(), (vec![5, 1], 0), "the other monitor kept it");
}

#[test]
fn a_numbered_monitor_shows_its_workspace_wherever_the_focus_was() {
    let mut desk = Desk::new(Numbered, "abc");
    assert_eq!(desk.shown(), (vec![1, 2, 3], 0));
    desk.press(2);
    assert_eq!(desk.shown(), (vec![1, 2, 3], 1));
    desk.press(7);
    assert_eq!(desk.shown(), (vec![1, 7, 3], 1), "nobody owns 7");
    desk.model.focus_monitor(2);
    desk.press(2);
    assert_eq!(desk.shown(), (vec![1, 2, 3], 1), "from another monitor");
    desk.model.focus_monitor(2);
    desk.press(7);
    assert_eq!(
        desk.shown(),
        (vec![1, 2, 7], 2),
        "7 opens where the focus is"
    );
}

#[test]
fn an_absent_owner_lends_its_workspace_and_gets_it_back() {
    let mut desk = Desk::new(Numbered, "ab");
    desk.model.insert_with_geometry(9, None, None);
    desk.press(2);
    desk.model.insert_with_geometry(8, None, None);
    desk.connect("a");
    assert_eq!(desk.shown(), (vec![1], 0));
    assert_eq!(desk.model.workspace_of(8), Some(1), "windows stay");
    desk.press(2);
    assert_eq!(desk.shown(), (vec![2], 0), "reachable from the other one");
    assert_eq!(desk.model.rect(8).unwrap().w, 1920 - 24);
    desk.connect("ab");
    assert_eq!(desk.shown(), (vec![1, 2], 0));
    assert_eq!(desk.model.workspace_of(8), Some(1));
    assert!(desk.model.rect(8).unwrap().x >= 1920, "back on its monitor");
    assert!(desk.model.rect(9).unwrap().x < 1920);
}

#[test]
fn a_monitor_keeps_its_number_for_the_session() {
    let mut desk = Desk::new(Numbered, "ab");
    desk.connect("b");
    assert_eq!(desk.model.monitor_number(0), Some(2));
    desk.connect("bc");
    assert_eq!(desk.shown().0, [2, 3], "a new monitor is number 3");
    desk.connect("abc");
    assert_eq!(desk.shown().0, [1, 2, 3]);
    assert_eq!(desk.model.monitor_number(3), None);
}

#[test]
fn the_primary_monitor_is_number_one_when_the_config_says_so() {
    let mut desk = Desk::new(Numbered, "a");
    desk.rules.primary = 2;
    desk.connect("ab");
    assert_eq!(desk.shown().0, [1, 2], "a stand-in changes no number");
    desk.rules.primary_chosen = true;
    desk.connect("ab");
    assert_eq!(desk.shown().0, [2, 1], "each one shows its own workspace");
    desk.connect("a");
    assert_eq!(
        desk.model.monitor_number(0),
        Some(2),
        "also while it is away"
    );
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

#[test]
fn a_list_wins_over_the_number_also_while_its_monitor_is_away() {
    let mut desk = Desk::before_startup(Numbered);
    desk.list('a', &[3, 4]);
    desk.connect("abc");
    assert_eq!(desk.shown().0, [3, 2, 1], "c has no number left to own");
    desk.press(4);
    assert_eq!(desk.shown(), (vec![4, 2, 1], 0));
    desk.connect("bc");
    desk.model.focus_monitor(0);
    desk.press(3);
    assert_eq!(desk.shown().0, [3, 1], "an ordinary workspace meanwhile");
    desk.connect("abc");
    assert_eq!(desk.shown().0, [4, 2, 1]);
}

#[test]
fn changing_the_rules_moves_no_window() {
    let mut desk = Desk::new(Free, "ab");
    for number in [2, 6, 1] {
        desk.model.focus_monitor(0);
        desk.press(number);
        desk.model.insert_with_geometry(number as u32, None, None);
    }
    let places = |desk: &Desk| [1, 2, 6].map(|id| desk.model.workspace_of(id));
    let before = places(&desk);
    desk.press(6);
    desk.model.focus_monitor(1);
    desk.press(1);
    desk.model.focus_monitor(0);
    desk.press(2);
    assert_eq!(desk.shown().0, [2, 1]);
    desk.rules.mode = Numbered;
    desk.connect("ab");
    assert_eq!(
        desk.shown().0,
        [6, 2],
        "the last one a showed that it may show"
    );
    desk.list('b', &[6]);
    desk.connect("ab");
    assert_eq!(desk.shown().0, [1, 2], "2 belongs to nobody now");
    desk.rules.mode = Free;
    desk.list('b', &[]);
    desk.connect("ab");
    assert_eq!(desk.shown().0, [1, 2]);
    assert_eq!(places(&desk), before);
}

#[test]
fn no_list_leaves_a_monitor_dark() {
    let mut desk = Desk::new(Free, "a");
    desk.list('a', &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    desk.connect("ab");
    assert_eq!(desk.shown().0, [1, 10], "it borrows one");
    desk.connect("ab");
    assert_eq!(desk.shown().0, [1, 10], "and keeps it");
    desk.press(10);
    assert_eq!(desk.shown(), (vec![10, 9], 0), "until the owner wants it");
}

#[test]
fn all_monitors_dropping_off_in_standby_change_nothing() {
    for mode in [Free, Numbered] {
        let mut desk = Desk::new(mode, "abc");
        desk.press(3);
        desk.press(8);
        let before = desk.shown().0;
        for set in ["bc", "c", "ac", "abc"] {
            desk.connect(set);
        }
        assert_eq!(desk.shown().0, before, "{mode:?}");
    }
}

#[test]
fn focus_goes_to_the_nearest_monitor_when_its_own_leaves() {
    let mut desk = Desk::new(Free, "abc");
    desk.model.focus_monitor(2);
    desk.connect("ab");
    assert_eq!(desk.shown(), (vec![1, 2], 1));
    desk.connect("abc");
    desk.model.focus_monitor(0);
    desk.connect("bc");
    assert_eq!(desk.shown(), (vec![2, 3], 0));
}

#[test]
fn a_held_window_does_not_pull_an_owned_workspace_away() {
    let mut desk = Desk::new(Numbered, "ab");
    let held = Rect::new(100, 100, 400, 300);
    desk.model.insert_with_geometry(1, None, Some(held));
    assert!(!desk.model.switch_with_move(1, 0, 1));
    assert!(desk.model.switch_with_move(4, 0, 1), "5 is free");
    assert_eq!(desk.shown(), (vec![5, 2], 0));

    // b shows 5 now; dragging there takes it, and 1 cannot go to b in exchange.
    desk.model.insert_with_geometry(2, None, None);
    desk.model.focus_monitor(1);
    desk.press(6);
    desk.press(1);
    desk.model.insert_with_geometry(3, None, Some(held));
    assert!(desk.model.switch_with_move(5, 0, 3));
    assert_eq!(desk.shown(), (vec![6, 2], 0));
}

#[test]
fn windows_go_to_a_workspace_of_another_monitor() {
    let mut desk = Desk::new(Numbered, "ab");
    desk.model.insert_with_geometry(1, None, None);
    desk.model.insert_with_geometry(2, None, None);
    desk.model.send(1);
    assert_eq!(desk.shown(), (vec![1, 2], 0), "sending does not follow");
    assert_eq!(desk.model.window_monitor(2), Some(1));
    assert!(desk.model.rect(2).unwrap().x >= 1920);
    desk.model.move_to_monitor(1);
    assert_eq!(desk.model.workspace_of(1), Some(1));
    assert_eq!(desk.shown().1, 1, "moving follows");

    let source = "app b {\n workspace = 2\n}\napp quiet {\n workspace = 2\n silent = yes\n}\n";
    let apps = Config::parse(source, Mods::SUPER).unwrap().apps;
    desk.model.focus_monitor(0);
    desk.model.insert_with_geometry(3, Some(&apps[1]), None);
    assert_eq!(desk.shown(), (vec![1, 2], 0), "a silent rule opens there");
    desk.model.insert_with_geometry(4, Some(&apps[0]), None);
    assert_eq!(desk.shown(), (vec![1, 2], 1), "a rule goes there");
    desk.connect("a");
    desk.model.insert_with_geometry(5, Some(&apps[0]), None);
    assert_eq!(desk.shown(), (vec![2], 0), "its owner is away");
    assert_eq!(desk.model.window_monitor(5), Some(0));
}
