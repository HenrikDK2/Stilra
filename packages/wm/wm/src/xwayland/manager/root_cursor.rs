//! Root window cursor. An X window that sets no cursor inherits the root's, which is
//! the server's "X" glyph until the window manager sets one: the themed arrow.

use super::*;
use stilra_x11::Extension;

/// Xcursor names of the default arrow, as for Wayland clients' `default` shape.
const ARROW: &[&str] = &["default", "left_ptr"];
/// `left_ptr` in the core `cursor` font.
const LEFT_PTR_GLYPH: u16 = 68;

#[derive(Default)]
enum Source {
    /// RENDER and its ARGB format are still being queried.
    #[default]
    Pending,
    Argb(Extension, u32),
    Glyph,
}

#[derive(Default)]
pub(super) struct RootCursor {
    source: Source,
    /// Server-side cursor currently on the root, zero before the first.
    cursor: u32,
    /// Theme, nominal size and X units the current ARGB cursor was built for.
    applied: Option<(String, u32, u32)>,
    /// Sequences (first, last) of the requests that built the ARGB cursor.
    upload: Option<(u16, u16)>,
}

impl RootCursor {
    fn owns(&self, sequence: u16) -> bool {
        self.upload
            .is_some_and(|(first, last)| sequence.wrapping_sub(first) <= last.wrapping_sub(first))
    }
}

/// X pixels per nominal cursor pixel, in 120ths: what `Xcursor.size` is scaled by.
pub(super) fn cursor_units(state: &State) -> u32 {
    if state.scaling.xnative {
        state.scale.units_120()
    } else {
        120
    }
}

impl Manager {
    pub(super) fn query_root_render(&mut self) -> io::Result<()> {
        self.replies
            .insert(self.conn.query_extension(b"RENDER")?, Reply::Render);

        Ok(())
    }

    pub(super) fn render_found(&mut self, extension: Option<Extension>) -> io::Result<()> {
        let Some(extension) = extension else {
            return self.glyph_fallback("RENDER missing");
        };

        self.conn.extension_version(extension, 0, 11)?;
        let sequence = self.conn.render_query_pict_formats(extension)?;
        self.replies.insert(sequence, Reply::Formats(extension));

        Ok(())
    }

    pub(super) fn formats_found(
        &mut self,
        extension: Extension,
        format: Option<u32>,
        units: u32,
    ) -> io::Result<()> {
        let Some(format) = format else {
            return self.glyph_fallback("no ARGB32 picture format");
        };

        self.root_cursor.source = Source::Argb(extension, format);

        self.apply_root_cursor(units)
    }

    /// Sets the themed arrow when RENDER is ready and theme, size or units changed.
    pub(super) fn apply_root_cursor(&mut self, units: u32) -> io::Result<()> {
        let Source::Argb(extension, format) = self.root_cursor.source else {
            return Ok(());
        };

        let (theme, size) = crate::cursor_theme::Theme::selection();

        if self.root_cursor.applied.as_ref() == Some(&(theme.clone(), size, units)) {
            return Ok(());
        }

        if let Err(error) = self.upload_arrow(extension, format, units) {
            return self.glyph_fallback(&error.to_string());
        }

        self.root_cursor.applied = Some((theme, size, units));

        Ok(())
    }

    fn upload_arrow(&mut self, extension: Extension, format: u32, units: u32) -> io::Result<()> {
        let image = crate::cursor_theme::Theme::from_env()
            .scaled(units)
            .load(ARROW)
            .ok_or_else(|| io::Error::other("theme has no arrow"))?;
        let [pixmap, gc, picture, cursor] = [(); 4].map(|()| self.conn.allocate_id());
        let [Some(pixmap), Some(gc), Some(picture), Some(cursor)] = [pixmap, gc, picture, cursor]
        else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let side = |value: u32| u16::try_from(value).map_err(|_| io::ErrorKind::InvalidData);
        let hotspot = (side(image.hotspot.0)?, side(image.hotspot.1)?);

        // The upload takes three requests, ending at the returned sequence.
        let uploaded = self.conn.create_argb_pixmap(
            (pixmap, gc),
            self.root,
            (side(image.width)?, side(image.height)?),
            &image.pixels,
        )?;
        self.conn
            .render_create_picture(extension, picture, pixmap, format)?;
        self.conn
            .render_create_cursor(extension, cursor, picture, hotspot)?;
        self.conn.render_free_picture(extension, picture)?;
        self.conn.free_argb_pixmap(pixmap, gc)?;
        let last = self.conn.set_window_cursor(self.root, cursor)?;

        self.root_cursor.upload = Some((uploaded.wrapping_sub(2), last));

        self.replace_root_cursor(cursor)
    }

    /// Core `left_ptr`: the arrow shape without the theme.
    fn glyph_fallback(&mut self, reason: &str) -> io::Result<()> {
        stilra_log::warn!("xwayland", "root cursor falls back to left_ptr: {reason}");
        self.root_cursor.source = Source::Glyph;
        self.root_cursor.upload = None;
        self.root_cursor.applied = None;
        let font = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
        let cursor = self.conn.allocate_id().ok_or(io::ErrorKind::InvalidData)?;
        self.conn
            .create_glyph_cursor(cursor, font, LEFT_PTR_GLYPH)?;
        self.conn.set_window_cursor(self.root, cursor)?;

        self.replace_root_cursor(cursor)
    }

    /// Frees the cursor the root no longer shows.
    fn replace_root_cursor(&mut self, cursor: u32) -> io::Result<()> {
        let previous = std::mem::replace(&mut self.root_cursor.cursor, cursor);

        if previous != 0 {
            self.conn.free_cursor(previous)?;
        }

        Ok(())
    }

    /// An asynchronous error answering a root-cursor request: log it, fall back to the
    /// glyph, never fatal. False when the error is not one of ours.
    pub(super) fn root_cursor_error(&mut self, sequence: u16, code: u8) -> io::Result<bool> {
        let query = matches!(
            self.replies.get(&sequence),
            Some(Reply::Render | Reply::Formats(_))
        );

        if query {
            self.replies.remove(&sequence);
        }

        if !query && !self.root_cursor.owns(sequence) {
            return Ok(false);
        }

        self.glyph_fallback(&format!("X error {code}"))?;

        Ok(true)
    }
}
