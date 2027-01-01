//! What holds a drag or popup grab: a button, a key or a touch contact.

#[derive(Clone, Copy)]
pub enum Grab {
    Pointer(u32),
    Keyboard(u32),
    Touch {
        device: usize,
        slot: u32,
        point: (f64, f64),
    },
}

impl Grab {
    pub fn point(self, pointer: (f64, f64)) -> (f64, f64) {
        match self {
            Self::Touch { point, .. } => point,
            _ => pointer,
        }
    }

    pub fn code(self) -> u32 {
        match self {
            Self::Pointer(button) => button,
            Self::Keyboard(key) => key,
            Self::Touch { slot, .. } => slot,
        }
    }

    pub fn is_contact(self, device: usize, slot: Option<u32>) -> bool {
        matches!(self, Self::Touch { device: owner, slot: contact, .. }
            if owner == device && slot.is_none_or(|slot| slot == contact))
    }
}
