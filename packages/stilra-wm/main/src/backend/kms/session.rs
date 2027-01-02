//! The session of `wm_backend_loop` with the root's output and input hooks, and what needs
//! the display keeper of `wm-kms`.
use crate::output::effects::Effects;
use crate::state::State;
use stilra_login::greeter::Ending;
use wm_backend_display::handoff::Keeper;
use wm_kms::plan::Plan;
use wm_scanout_model::color_restore::ColorRestore;

pub type Session<'a> = wm_backend_loop::Session<'a, Effects>;

/// The process that holds the card open between two sessions.
struct DisplayKeeper;

impl Keeper for DisplayKeeper {
    type Held = wm_kms::keeper::Held;

    fn prepare(plan: &Plan) -> std::io::Result<Self::Held> {
        wm_kms::keeper::prepare(plan)
    }

    fn confirm(held: Self::Held, id: u32, content: bool) -> std::io::Result<()> {
        held.confirm(id, content)
    }
}

pub trait SessionLink {
    fn inherit_link(&mut self) -> bool;

    /// The desktop takes over every monitor; `Display::hand_off` with the display keeper.
    fn handoff(&mut self, ending: Ending, state: &mut State);
}

impl SessionLink for Session<'_> {
    fn inherit_link(&mut self) -> bool {
        let content = wm_kms::keeper::inherit(&mut self.head.plan);
        if content.is_some() {
            self.head.restore_color = ColorRestore::inherited();
        }

        content == Some(true)
    }

    fn handoff(&mut self, ending: Ending, state: &mut State) {
        self.display.hand_off::<DisplayKeeper>(ending, state);
    }
}

/// The parts of `State` an HDR switch borrows, with this session as its KMS side.
pub(crate) type Parts<'a, 'k> = wm_backend_display::hdr_switch::Parts<'a, 'k, Session<'k>>;
