//! Setup reply parsing: resource id range and screens.
use super::*;

/// One visual of a screen. `depth` is the depth entry that listed it.
#[derive(Debug)]
pub struct Visual {
    pub depth: u8,
    pub id: u32,
    pub class: u8,
    pub rgb_masks: [u32; 3],
}

#[derive(Debug)]
pub struct Screen {
    pub root: u32,
    pub root_visual: u32,
    /// Root window size in pixels.
    pub width: u16,
    pub height: u16,
    pub depth: u8,
    pub visuals: Vec<Visual>,
}

/// Parsed server setup reply: resource id allocation range and screens.
#[derive(Debug)]
pub struct Setup {
    pub resource_base: u32,
    pub resource_mask: u32,
    pub max_request_words: u16,
    pub screens: Vec<Screen>,
}

/// Fixed-size setup reply layout, in bytes.
const SETUP_HEADER_LEN: usize = 40;
const SETUP_PROTOCOL_MAJOR: u16 = 11;
const PIXMAP_FORMAT_LEN: usize = 8;
const SCREEN_LEN: usize = 40;
const DEPTH_LEN: usize = 8;
const VISUAL_LEN: usize = 24;

/// Setup reply field offsets.
const SETUP_OFFSET_PROTOCOL_MAJOR: usize = 2;
const SETUP_OFFSET_RESOURCE_BASE: usize = 12;
const SETUP_OFFSET_RESOURCE_MASK: usize = 16;
const SETUP_OFFSET_VENDOR_LEN: usize = 24;
const SETUP_OFFSET_MAX_REQUEST_WORDS: usize = 26;
const SETUP_OFFSET_SCREEN_COUNT: usize = 28;
const SETUP_OFFSET_FORMAT_COUNT: usize = 29;

impl Setup {
    /// Parses a successful setup reply. Rejects truncated or trailing data.
    pub(super) fn parse(reply: &[u8]) -> io::Result<Self> {
        let too_short = reply.len() < SETUP_HEADER_LEN;

        if too_short || short(reply, SETUP_OFFSET_PROTOCOL_MAJOR) != SETUP_PROTOCOL_MAJOR {
            return Err(bad());
        }

        let vendor_len = short(reply, SETUP_OFFSET_VENDOR_LEN) as usize;
        let format_count = reply[SETUP_OFFSET_FORMAT_COUNT] as usize;
        let screen_count = reply[SETUP_OFFSET_SCREEN_COUNT];

        let mut cursor = SETUP_HEADER_LEN + pad(vendor_len) + PIXMAP_FORMAT_LEN * format_count;
        let mut screens = Vec::new();

        for _ in 0..screen_count {
            screens.push(Self::parse_screen(reply, &mut cursor)?);
        }

        if cursor != reply.len() || screens.is_empty() {
            return Err(bad());
        }

        Ok(Self {
            resource_base: word(reply, SETUP_OFFSET_RESOURCE_BASE),
            resource_mask: word(reply, SETUP_OFFSET_RESOURCE_MASK),
            max_request_words: short(reply, SETUP_OFFSET_MAX_REQUEST_WORDS),
            screens,
        })
    }

    /// Parses one screen and its depths at `cursor`, advancing past them.
    fn parse_screen(reply: &[u8], cursor: &mut usize) -> io::Result<Screen> {
        let screen = Self::take(reply, cursor, SCREEN_LEN)?;
        let depth_count = screen[39];
        let mut visuals = Vec::new();

        for _ in 0..depth_count {
            Self::parse_depth(reply, cursor, &mut visuals)?;
        }

        Ok(Screen {
            root: word(screen, 0),
            root_visual: word(screen, 32),
            width: u16::from_le_bytes([screen[20], screen[21]]),
            height: u16::from_le_bytes([screen[22], screen[23]]),
            depth: screen[38],
            visuals,
        })
    }

    /// Parses one depth entry and appends its visuals.
    fn parse_depth(reply: &[u8], cursor: &mut usize, visuals: &mut Vec<Visual>) -> io::Result<()> {
        let depth = Self::take(reply, cursor, DEPTH_LEN)?;
        let visual_count = short(depth, 2);

        for _ in 0..visual_count {
            let visual = Self::take(reply, cursor, VISUAL_LEN)?;

            visuals.push(Visual {
                depth: depth[0],
                id: word(visual, 0),
                class: visual[4],
                rgb_masks: [word(visual, 8), word(visual, 12), word(visual, 16)],
            });
        }

        Ok(())
    }

    /// Returns the next `len` bytes at `cursor` and advances it.
    fn take<'a>(reply: &'a [u8], cursor: &mut usize, len: usize) -> io::Result<&'a [u8]> {
        let bytes = reply.get(*cursor..*cursor + len).ok_or_else(bad)?;
        *cursor += len;

        Ok(bytes)
    }
}
