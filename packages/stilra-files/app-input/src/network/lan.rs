//! The local network the computer is on, followed from NetworkManager's
//! signals only while sharing has been opened. No polling.

use files_app_state::{App, Host};

pub trait LanImpl {
    fn lan_changed(&mut self);
}

impl<D: Host> LanImpl for App<D> {
    fn lan_changed(&mut self) {
        if self.network.active.sharing().is_none() {
            return;
        }
        let here = self.network.here();
        if let Some(sharing) = self.network.active.sharing_mut()
            && sharing.set_here(here)
        {
            self.invalidate();
        }
    }
}
