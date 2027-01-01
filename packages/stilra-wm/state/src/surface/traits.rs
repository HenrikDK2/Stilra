//! The lower crates' views of a surface. The impls stay beside [`Surface`]: elsewhere they
//! would implement a foreign trait for a foreign type.

use super::Surface;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_effects::Stacked;
use wm_input::InputSurface;
use wm_settings::config::Combo;

impl InputSurface for Surface {
    fn id(&self) -> u32 {
        self.id
    }

    fn obj(&self) -> &WlSurface {
        &self.obj
    }

    fn mapped(&self) -> bool {
        self.mapped
    }

    fn xwindow(&self) -> Option<u32> {
        self.x.window
    }

    fn pass_combos(&self) -> &[Combo] {
        &self.window.pass_combos
    }
}

impl Stacked for Surface {
    #[inline]
    fn stack(&self) -> i8 {
        self.order.layer
    }

    #[inline]
    fn stack_root(&self) -> Option<u32> {
        self.order.root
    }

    #[inline]
    fn lift(&self) -> u8 {
        self.order.lift
    }
}
