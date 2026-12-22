//! The startup handshake and X error handling of the window manager connection.
use super::*;

impl Manager {
    pub(super) fn on_ready(&mut self) -> io::Result<()> {
        let screen = self.conn.setup().and_then(|setup| setup.screens.first());
        self.root = screen.ok_or(io::ErrorKind::InvalidData)?.root;
        self.conn.select_input(self.root, stilra_x11::ROOT_EVENTS)?;
        self.owner = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
        self.conn.create_window(self.owner, self.root)?;
        self.conn.select_input(self.owner, 1 << 22)?;
        self.open_settings()?;
        self.replies
            .insert(self.conn.query_extension(b"Composite")?, Reply::Composite);
        self.query_root_render()?;
        self.query_randr()?;

        for request in Atoms::intern(&mut self.conn) {
            let (sequence, index) = request?;
            self.replies.insert(sequence, Reply::Atom(index));
        }

        Ok(())
    }

    pub(super) fn on_error(&mut self, sequence: u16, code: u8) -> io::Result<()> {
        if self.root_cursor_error(sequence, code)? {
            return Ok(());
        }

        self.focus_error(sequence)?;
        let tracked = matches!(
            self.replies.remove(&sequence),
            Some(
                Reply::Atom(_)
                    | Reply::Composite
                    | Reply::Fixes
                    | Reply::Owner
                    | Reply::SettingsOwner(_)
            )
        );

        // Only a failed setup request we were waiting on, or a refused
        // redirect, is fatal. Other async errors answer requests that X
        // clients can provoke (stale windows, forged atoms); they must not
        // drop every X window.
        if fatal_error(tracked, code) {
            return Err(io::Error::other(format!("X11 error {code}")));
        }

        stilra_log::debug!("xwayland", "ignored X11 error {code} (seq {sequence})");

        Ok(())
    }

    /// Records one interned atom; the last one completes the WM handshake.
    pub(super) fn atom_interned(
        &mut self,
        i: usize,
        id: u32,
        host: &mut impl XwmHost,
        poll: &Poll,
    ) -> io::Result<()> {
        self.ids[i] = id;

        if i + 1 == self.ids.len() {
            let a = Atoms::from_ids(&self.ids).ok_or(io::ErrorKind::InvalidData)?;
            self.replies
                .insert(a.acquire(&mut self.conn, self.owner, 0)?, Reply::Owner);
            a.publish(
                &mut self.conn,
                self.root,
                self.owner,
                "wm",
                &[
                    a.active,
                    a.state,
                    a.fullscreen,
                    a.hidden,
                    a.moveresize,
                    a.max_horz,
                    a.max_vert,
                ],
            )?;
            self.replies
                .insert(self.conn.query_extension(b"XFIXES")?, Reply::Fixes);
            self.atoms = Some(a);
            self.publish_settings(host)?;

            for e in std::mem::take(&mut self.early_events) {
                self.event(e, host, poll)?;
            }
        }

        Ok(())
    }
}
