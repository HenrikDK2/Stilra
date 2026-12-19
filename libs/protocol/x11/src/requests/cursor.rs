//! Cursor requests: core glyph cursors and ARGB cursors through RENDER.

use super::*;

const OPCODE_OPEN_FONT: u8 = 45;
const OPCODE_CLOSE_FONT: u8 = 46;
const OPCODE_CREATE_PIXMAP: u8 = 53;
const OPCODE_FREE_PIXMAP: u8 = 54;
const OPCODE_CREATE_GC: u8 = 55;
const OPCODE_FREE_GC: u8 = 60;
const OPCODE_PUT_IMAGE: u8 = 72;
const OPCODE_CREATE_GLYPH_CURSOR: u8 = 94;
const OPCODE_FREE_CURSOR: u8 = 95;

const RENDER_QUERY_PICT_FORMATS: u8 = 1;
const RENDER_CREATE_PICTURE: u8 = 4;
const RENDER_FREE_PICTURE: u8 = 7;
const RENDER_CREATE_CURSOR: u8 = 27;

/// PutImage format ZPixmap.
const IMAGE_FORMAT_ZPIXMAP: u8 = 2;
const ARGB_DEPTH: u8 = 32;

const PICT_FORMAT_INFO_LEN: usize = 28;
const PICT_TYPE_DIRECT: u8 = 1;

impl Connection {
    /// RENDER QueryPictFormats; the reply's body feeds [`argb32_format`].
    pub fn render_query_pict_formats(&mut self, extension: Extension) -> Sequence {
        self.request(extension.opcode, RENDER_QUERY_PICT_FORMATS, &[], &[])
    }

    /// Creates a 32-bit pixmap and uploads `pixels` (premultiplied ARGB, row-major).
    pub fn create_argb_pixmap(
        &mut self,
        (pixmap, gc): (u32, u32),
        drawable: u32,
        (width, height): (u16, u16),
        pixels: &[u32],
    ) -> Sequence {
        if pixels.len() != usize::from(width) * usize::from(height) {
            return Err(bad());
        }

        let max_words = self.setup.as_ref().ok_or_else(bad)?.max_request_words as usize;
        // PutImage header (1 word) + 5 fixed words + 1 word per pixel.
        if 1usize.saturating_add(5).saturating_add(pixels.len()) > max_words {
            return Err(bad());
        }

        let size = u32::from(width) | u32::from(height) << 16;
        let depth = u32::from(ARGB_DEPTH);
        self.request(
            OPCODE_CREATE_PIXMAP,
            ARGB_DEPTH,
            &[pixmap, drawable, size],
            &[],
        )?;
        self.request(OPCODE_CREATE_GC, 0, &[gc, pixmap, 0], &[])?;
        let bytes: Vec<u8> = pixels
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect();

        self.request(
            OPCODE_PUT_IMAGE,
            IMAGE_FORMAT_ZPIXMAP,
            &[pixmap, gc, size, 0, depth << 8],
            &bytes,
        )
    }

    pub fn free_argb_pixmap(&mut self, pixmap: u32, gc: u32) -> Sequence {
        self.request(OPCODE_FREE_GC, 0, &[gc], &[])?;
        self.request(OPCODE_FREE_PIXMAP, 0, &[pixmap], &[])
    }

    pub fn render_create_picture(
        &mut self,
        extension: Extension,
        picture: u32,
        drawable: u32,
        format: u32,
    ) -> Sequence {
        self.request(
            extension.opcode,
            RENDER_CREATE_PICTURE,
            &[picture, drawable, format, 0],
            &[],
        )
    }

    pub fn render_free_picture(&mut self, extension: Extension, picture: u32) -> Sequence {
        self.request(extension.opcode, RENDER_FREE_PICTURE, &[picture], &[])
    }

    pub fn render_create_cursor(
        &mut self,
        extension: Extension,
        cursor: u32,
        picture: u32,
        (x, y): (u16, u16),
    ) -> Sequence {
        self.request(
            extension.opcode,
            RENDER_CREATE_CURSOR,
            &[cursor, picture, u32::from(x) | u32::from(y) << 16],
            &[],
        )
    }

    /// Core cursor from glyph `glyph` of the `cursor` font (mask is the next glyph),
    /// black on white. The font is closed again; the cursor keeps its own copy.
    pub fn create_glyph_cursor(&mut self, cursor: u32, font: u32, glyph: u16) -> Sequence {
        let name = b"cursor";
        self.request(OPCODE_OPEN_FONT, 0, &[font, name.len() as u32], name)?;
        let glyphs = u32::from(glyph) | u32::from(glyph + 1) << 16;
        let white = 0xffff;
        // Foreground black, background white: r, g, b | r, g, b as 16-bit values.
        self.request(
            OPCODE_CREATE_GLYPH_CURSOR,
            0,
            &[
                cursor,
                font,
                font,
                glyphs,
                0,
                white << 16,
                white | white << 16,
            ],
            &[],
        )?;

        self.request(OPCODE_CLOSE_FONT, 0, &[font], &[])
    }

    pub fn free_cursor(&mut self, cursor: u32) -> Sequence {
        self.request(OPCODE_FREE_CURSOR, 0, &[cursor], &[])
    }

    pub fn set_window_cursor(&mut self, window: u32, cursor: u32) -> Sequence {
        self.request(
            OPCODE_CHANGE_WINDOW_ATTRIBUTES,
            0,
            &[window, CW_CURSOR, cursor],
            &[],
        )
    }
}

/// The PictFormat id of the 32-bit direct ARGB format in a QueryPictFormats reply.
pub fn argb32_format(reply: &[u8]) -> Option<u32> {
    let count = u32::from_le_bytes(reply.get(8..12)?.try_into().ok()?) as usize;
    let formats = reply.get(32..)?;
    let available = count.min(formats.len() / PICT_FORMAT_INFO_LEN);

    formats
        .as_chunks::<PICT_FORMAT_INFO_LEN>()
        .0
        .iter()
        .take(available)
        .find_map(|info| {
            let field = |at: usize| u16::from_le_bytes([info[at], info[at + 1]]);
            // Red, green, blue, alpha: (shift, mask) pairs from byte 8.
            let argb = info[4] == PICT_TYPE_DIRECT
                && info[5] == ARGB_DEPTH
                && [(8, 16), (12, 8), (16, 0), (20, 24)]
                    .into_iter()
                    .all(|(at, shift)| field(at) == shift && field(at + 2) == 0xff);

            argb.then(|| u32::from_le_bytes([info[0], info[1], info[2], info[3]]))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: u32, depth: u8, shifts: [u16; 4]) -> Vec<u8> {
        let mut bytes = id.to_le_bytes().to_vec();
        bytes.extend([PICT_TYPE_DIRECT, depth, 0, 0]);

        for shift in shifts {
            bytes.extend(shift.to_le_bytes());
            bytes.extend(0xffu16.to_le_bytes());
        }

        bytes.extend([0; 4]);

        bytes
    }

    #[test]
    fn finds_the_argb_format_among_others() {
        let mut reply = vec![0; 32];
        reply[8..12].copy_from_slice(&3u32.to_le_bytes());
        reply.extend(info(1, 24, [16, 8, 0, 0]));
        reply.extend(info(2, 32, [0, 8, 16, 24]));
        reply.extend(info(3, 32, [16, 8, 0, 24]));

        assert_eq!(argb32_format(&reply), Some(3));
        assert_eq!(argb32_format(&reply[..40]), None);
    }

    #[test]
    fn malformed_huge_count_returns_immediately_without_spinning() {
        let mut reply = vec![0; 32];
        reply[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        let start = std::time::Instant::now();
        assert_eq!(argb32_format(&reply), None);
        assert!(
            start.elapsed() < std::time::Duration::from_millis(50),
            "argb32_format spun on huge count: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn short_empty_zero_count_and_truncated_replies_return_none() {
        assert_eq!(argb32_format(&[]), None);
        assert_eq!(argb32_format(&[0; 31]), None);

        let mut zero_count = vec![0; 32];
        zero_count.extend(info(7, 32, [16, 8, 0, 24]));
        assert_eq!(argb32_format(&zero_count), None);

        let mut truncated = vec![0; 32];
        truncated[8..12].copy_from_slice(&1u32.to_le_bytes());
        truncated.extend(&info(7, 32, [16, 8, 0, 24])[..PICT_FORMAT_INFO_LEN - 1]);
        assert_eq!(argb32_format(&truncated), None);
    }

    #[test]
    fn oversized_create_argb_pixmap_queues_no_requests() {
        let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
        let mut conn = Connection::new(client, None).unwrap();
        conn.tx.clear();
        conn.setup = Some(Setup {
            resource_base: 0x0020_0000,
            resource_mask: 0x001f_ffff,
            max_request_words: 16,
            screens: Vec::new(),
        });

        let pixels = vec![0xff00_0000; 16];
        assert!(conn.create_argb_pixmap((1, 2), 3, (4, 4), &pixels).is_err());
        assert!(conn.tx.is_empty());
    }
}
