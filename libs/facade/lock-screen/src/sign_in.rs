//! Sign-in surface glue: the painter and layout live in `stilra_ui::widgets::sign_in`; this
//! module binds them to the compositor types and owns the screens, motion and pointer targets.

use super::Painting;
use stilra_app::{Size, text_field::Credential, wl::Scale};
use stilra_ui::Rect;
use stilra_wlclient::OutputId;

mod handoff;
mod motion;
mod pointer;
mod screen;
pub use handoff::Handoff;
pub use motion::{AccountFrame, AccountMotion};
pub use pointer::PointerPaint;
pub use screen::{Screen, Surface};
pub use stilra_ui::widgets::sign_in::{
    Account, AccountAction, AccountRow, AccountsMenu, Control, Layout, OTHER_USER, PointerTarget,
};

/// Answer state of the sign-in panel; the credential stays in the app's storage.
pub type Answer<'a> = stilra_ui::widgets::sign_in::Answer<'a, Credential>;

/// Content for the sign-in panel. The caller owns focus and authentication.
///
/// ```ignore
/// painting.sign_in(pixels, size, scale, &view);
/// ```
pub type View<'a> = stilra_ui::widgets::sign_in::View<'a, Credential, OutputId>;

/// The formatted `[time, date]` lines the painter draws; it takes strings, not clocks.
pub fn reading(time: &stilra_time::LocalTime) -> [String; 2] {
    [
        format!("{:02}:{:02}", time.hour, time.minute),
        time.date.long_date(),
    ]
}

/// Layout of a sign-in surface of the given logical size.
pub fn layout(size: Size, sleep: bool) -> Layout {
    Layout::new(size.width as i32, size.height as i32, sleep)
}

/// Rows above the card that hold the clock and date.
pub fn clock_region(size: Size) -> Rect {
    Layout::clock_region(size.width as i32, size.height as i32)
}

impl Painting {
    /// Use system colors and built-in fonts for the login screen.
    pub fn for_greeter() -> Self {
        Self::from_look(stilra_config::Look {
            theme: stilra_config::theme::for_greeter(),
            ..stilra_config::Look::default()
        })
    }

    pub(super) fn sign_in_region(
        &mut self,
        pixels: &mut [u32],
        area: Rect,
        scale: Scale,
        view: &View,
        layout: &Layout,
    ) {
        view.paint(
            (&mut self.text, &self.look.theme, &mut self.shapes),
            pixels,
            area,
            scale,
            layout,
        );
    }
}
