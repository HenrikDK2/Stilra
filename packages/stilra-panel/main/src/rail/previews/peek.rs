//! Dock-preview peek: which window the compositor shows through the windows covering it.

use super::{Detail, Screen, Target};
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::WmPanelV1;
use wayland_client::Proxy;

#[derive(Default)]
pub(super) struct Peek {
    pub(super) window: Option<u32>,
    pub(super) keyboard: bool,
}

impl Peek {
    pub(super) fn pointer(&mut self, inside: bool, target: Option<Target>) {
        self.keyboard = false;
        if inside {
            self.scrolled(target);
        } else {
            self.window = None;
        }
    }

    /// Keep the previous peek across gaps and the scrollbar. Keyboard reveal
    /// can move cards under a stationary pointer without changing the selection.
    pub(super) fn scrolled(&mut self, target: Option<Target>) {
        if !self.keyboard
            && let Some(Target::Activate(id) | Target::Close(id)) = target
        {
            self.window = Some(id);
        }
    }
}

impl Screen {
    /// Tells the compositor which window to peek; closing the previews ends it.
    pub(super) fn sync_peek(&mut self, panel: Option<&WmPanelV1>) {
        let wanted = self
            .previews
            .as_ref()
            .filter(|_| matches!(self.detail, Some(Detail::Previews(_))))
            .and_then(|previews| previews.peek.window)
            .unwrap_or(0);

        if let Some(panel) = panel.filter(|panel| panel.version() >= 13 && wanted != self.peek_sent)
        {
            panel.peek(wanted);
            self.peek_sent = wanted;
        }
    }
}

#[test]
fn stationary_pointer_follows_scrolling_cards_but_not_keyboard_reveal() {
    use super::{Previews, WindowHandle, WindowInfo};
    use std::os::unix::net::UnixStream;
    use wayland_client::Connection;

    // An inert handle supplies a protocol ID without a running compositor.
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let handle = WindowHandle::inert(connection.backend().downgrade());
    let id = handle.id().protocol_id();
    let window = WindowInfo {
        handle: Some(handle),
        title: String::new(),
        active: false,
        minimized: false,
    };
    let mut previews = Previews::new(String::new(), vec![window; 6]);
    previews.animate = true;
    previews.pointer = Some((16, 50));
    previews.peek.pointer(true, Some(Target::Activate(11)));
    previews.peek.scrolled(None);
    assert_eq!(previews.peek.window, Some(11));

    previews.scroll_to(previews.layout.max_offset(), 0);
    assert!(previews.scroll_tick(1_000_000_000).0);
    assert_eq!(previews.peek.window, Some(id));

    previews.peek.keyboard = true;
    previews.peek.window = Some(22);
    previews.scroll_to(0, 1_000_000_000);
    assert!(previews.scroll_tick(2_000_000_000).0);
    assert_eq!(previews.peek.window, Some(22));
    previews.peek.pointer(false, None);
    assert_eq!(previews.peek.window, None);
}

#[test]
fn scroll_drops_offscreen_keyboard_target() {
    use super::{Previews, WindowInfo};
    let window = WindowInfo {
        handle: None,
        title: String::new(),
        active: false,
        minimized: false,
    };
    let mut previews = Previews::new(String::new(), vec![window; 24]);
    previews.animate = true;
    previews.selected = Some(0);
    previews.scroll_to(previews.layout.max_offset(), 0);
    previews.scroll_tick(1_000_000_000);
    assert!(!previews.layout.visible().contains(&0));
    assert!(previews.selected.is_none());
}
#[test]
fn refresh_discards_vanished_peek() {
    use super::{Previews, WindowInfo};
    let window = WindowInfo {
        handle: None,
        title: String::new(),
        active: false,
        minimized: false,
    };
    let mut previews = Previews::new(String::new(), vec![window.clone(); 2]);
    previews.peek.window = Some(42);
    previews.set_windows(vec![window]);
    assert_eq!(previews.peek.window, None);
}

impl super::Previews {
    pub(super) fn retarget(&mut self, now: u64) -> bool {
        if !self.peek.keyboard
            && self
                .selected
                .is_some_and(|i| !self.layout.visible().contains(&i))
        {
            self.selected = None;
        }

        let target = self.target();
        self.peek.scrolled(target);
        self.feedback.track(target, now)
    }
}
