use super::{AccountAction, Control};
use stilra_ui::interact::PointerFeedback;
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
/// ```
/// use stilra_app::lock_screen::sign_in::PointerPaint;
/// let pointer: Option<PointerPaint<'_>> = None;
/// ```
#[derive(Clone, Copy)]
pub struct PointerPaint<'a> {
    pub tint: &'a PointerFeedback<(OutputId, PointerTarget)>,
    pub output: OutputId,
    pub now: u64,
}

impl PointerPaint<'_> {
    pub(super) fn amount(pointer: Option<Self>, target: PointerTarget) -> f32 {
        pointer.map_or(0.0, |pointer| {
            pointer.tint.amount((pointer.output, target), pointer.now)
        })
    }
}
