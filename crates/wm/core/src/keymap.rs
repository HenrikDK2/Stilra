use crate::action::{Action, Direction};
pub const SHIFT: u32 = 1;
pub const ALT: u32 = 8;
pub const SUPER: u32 = 64;
pub fn lookup(binding_mod: u32, modifiers: u32, key: u32) -> Option<Action> {
    use Action::*;
    if modifiers == ALT && key == 62 {
        return Some(Close);
    }
    let shifted = modifiers == binding_mod | SHIFT;
    if !shifted && modifiers != binding_mod {
        return None;
    }
    let direction = match key {
        105 => Some(Direction::Left),
        106 => Some(Direction::Right),
        103 => Some(Direction::Up),
        108 => Some(Direction::Down),
        _ => None,
    };
    if let Some(d) = direction {
        return Some(if shifted { Swap(d) } else { Focus(d) });
    }
    if (2..=11).contains(&key) {
        let i = (key - 2) as usize;
        return Some(if shifted { Send(i) } else { Workspace(i) });
    }
    match (shifted, key) {
        (_, 15) => Some(CycleLayout { forward: !shifted }),
        (false, 28) => Some(Terminal),
        (false, 49) => Some(PanelClock),
        (false, 31) => Some(PanelStatus),
        (false, 57) => Some(Launcher),
        (false, 20) => Some(Float),
        (false, 33) => Some(Fullscreen),
        (false, 32) => Some(Close),
        (true, 18) => Some(Exit),
        _ => None,
    }
}
