//! What discovery is asked for, and what it answers.
use crate::{heads::routes::Route, plan::Plan};
use stilra_sys_display::drm::Mode;

/// Which monitors to plan.
pub struct Wanted<'a> {
    /// Hardware of the monitors that already run. Their connectors are left out.
    pub held: &'a [Route],
    /// Most monitors to plan; discovery reads no connector after them.
    pub limit: usize,
    /// The connector to read first, when its monitor is still there.
    pub first: Option<u32>,
    /// Plan only this connector, with this mode.
    pub only: Option<(u32, Mode)>,
}

impl Wanted<'_> {
    /// The first connected monitor and nothing else.
    pub const ONE: Self = Self {
        held: &[],
        limit: 1,
        first: None,
        only: None,
    };

    /// `connectors` in the order to read them.
    pub(super) fn order(&self, connectors: &[u32]) -> Vec<u32> {
        let mut order = connectors.to_vec();

        if let Some((only, _)) = self.only {
            order.retain(|id| *id == only);
        } else if let Some(first) = self.first {
            order.sort_by_key(|id| *id != first);
        }

        order
    }
}

/// The monitors discovery found on a card.
#[derive(Default)]
pub struct Found {
    pub lit: Vec<Plan>,
    pub dark: Vec<Dark>,
}

/// A connected monitor that shows nothing, and why.
pub struct Dark {
    pub name: String,
    pub reason: Box<dyn std::error::Error>,
}
