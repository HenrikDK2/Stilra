pub use stilra_upower::Battery;

use crate::System;

impl System {
    pub fn battery(&self) -> Option<Battery> {
        self.battery.as_ref()?.current()
    }
}
