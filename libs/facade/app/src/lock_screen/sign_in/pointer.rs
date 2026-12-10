use super::{AccountAction, Control};
use stilra_wlclient::OutputId;

/// An enabled action on the sign-in surface.
/// ```
/// use stilra_app::lock_screen::sign_in::{Control, PointerTarget};
/// let submit = PointerTarget::Control(Control::Submit);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerTarget {
    Control(Control),
    Carousel(usize),
    Account(AccountAction),
    Session(usize),
}

/// Pointer feedback sampled for one sign-in output.
pub type PointerPaint<'a> =
    stilra_ui::interact::PointerPaint<'a, (OutputId, PointerTarget), OutputId>;
