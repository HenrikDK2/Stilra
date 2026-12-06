use super::*;

/// WM_CLASS holds the instance and class names, separated by a NUL byte.
const CLASS_SEPARATOR: u8 = 0;

/// Minimum word counts of the ICCCM and Motif hint properties.
const HINTS_MIN_WORDS: usize = 8;
const HINTS_WITH_GROUP_WORDS: usize = 9;
const NORMAL_HINTS_MIN_WORDS: usize = 15;
const NORMAL_HINTS_WITH_BASE_WORDS: usize = 17;
const NORMAL_HINTS_WITH_GRAVITY_WORDS: usize = 18;
const MOTIF_HINTS_MIN_WORDS: usize = 5;

impl<'a> Property<'a> {
    pub fn words(&self) -> Option<impl Iterator<Item = u32> + 'a> {
        (self.format == FORMAT_WORDS).then(|| {
            self.data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|bytes| word(bytes, 0))
        })
    }

    /// Splits a WM_CLASS value into instance and class names.
    pub fn class(&self) -> Option<(&'a [u8], &'a [u8])> {
        if self.kind != ATOM_STRING || self.format != FORMAT_BYTES {
            return None;
        }

        let mut names = self.data.split(|byte| *byte == CLASS_SEPARATOR);

        Some((names.next()?, names.next()?))
    }
}

/// Format-32 list in wire byte order. Iterate without copying or alignment requirements.
#[derive(Clone, Copy, Debug)]
pub struct Words<'a>(&'a [u8]);

impl Words<'_> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.0.as_chunks::<4>().0.iter().map(|bytes| word(bytes, 0))
    }
}

/// A decoded window metadata property. Pairs are (x, y) or (width, height).
#[derive(Debug)]
pub enum Metadata<'a> {
    Class {
        instance: &'a [u8],
        class: &'a [u8],
    },
    Title {
        encoding: u32,
        bytes: &'a [u8],
    },
    Protocols(Words<'a>),
    WindowTypes(Words<'a>),
    States(Words<'a>),
    Pid(u32),
    StartupId(&'a str),
    TransientFor(u32),
    Hints {
        flags: u32,
        input: bool,
        initial_state: u32,
        icon_pixmap: u32,
        icon_window: u32,
        icon_position: (i32, i32),
        icon_mask: u32,
        window_group: Option<u32>,
    },
    NormalHints {
        flags: u32,
        minimum: (i32, i32),
        maximum: (i32, i32),
        increment: (i32, i32),
        min_aspect: (i32, i32),
        max_aspect: (i32, i32),
        base: Option<(i32, i32)>,
        gravity: Option<u32>,
    },
    /// `_GTK_FRAME_EXTENTS`: client-drawn shadow width left, right, top, bottom.
    FrameExtents([i32; 4]),
    MotifHints {
        flags: u32,
        functions: u32,
        decorations: u32,
        input_mode: i32,
        status: u32,
    },
}

impl Atoms {
    /// Decode a complete metadata property. ICCCM flags determine which hint fields apply.
    pub fn metadata<'a>(&self, atom: u32, property: &Property<'a>) -> Option<Metadata<'a>> {
        if property.remaining != 0 || property.kind == 0 {
            return None;
        }

        if atom == self.class {
            let (instance, class) = property.class()?;

            return Some(Metadata::Class { instance, class });
        }

        let is_utf8 = property.kind == self.utf8 && property.format == FORMAT_BYTES;

        if atom == self.startup_id && is_utf8 {
            return std::str::from_utf8(property.data.strip_suffix(&[0]).unwrap_or(property.data))
                .ok()
                .filter(|id| id.len() <= 255)
                .map(Metadata::StartupId);
        }

        let is_title = atom == self.name || (atom == self.net_name && property.kind == self.utf8);

        if is_title && property.format == FORMAT_BYTES {
            return Some(Metadata::Title {
                encoding: property.kind,
                bytes: property.data,
            });
        }

        if property.format != FORMAT_WORDS {
            return None;
        }

        self.decode_word_metadata(atom, property)
    }

    /// Window properties `metadata` decodes and a window manager tracks.
    pub fn window_properties(&self) -> [u32; 14] {
        [
            self.startup_id,
            self.class,
            self.net_name,
            self.name,
            self.protocols,
            self.hints,
            self.normal_hints,
            self.transient,
            self.window_type,
            self.motif,
            self.gtk_frame_extents,
            self.net_frame_extents,
            self.state,
            self.pid,
        ]
    }

    /// Decodes the format-32 properties: atom lists, ids and hint structs.
    fn decode_word_metadata<'a>(&self, atom: u32, property: &Property<'a>) -> Option<Metadata<'a>> {
        let word_count = property.data.len() / 4;
        let kind = property.kind;
        let value_at = |index: usize| word(property.data, index * 4);
        let pair_at = |index| (value_at(index) as i32, value_at(index + 1) as i32);
        let list = Words(property.data);

        Some(match atom {
            atom if atom == self.protocols && kind == ATOM_ATOM => Metadata::Protocols(list),
            atom if atom == self.window_type && kind == ATOM_ATOM => Metadata::WindowTypes(list),
            atom if atom == self.state && kind == ATOM_ATOM => Metadata::States(list),
            atom if atom == self.pid && kind == ATOM_CARDINAL && word_count == 1 => {
                Metadata::Pid(value_at(0))
            }
            atom if (atom == self.gtk_frame_extents || atom == self.net_frame_extents)
                && kind == ATOM_CARDINAL
                && word_count == 4
                && (0..4).all(|index| value_at(index) <= u16::MAX.into()) =>
            {
                Metadata::FrameExtents([0, 1, 2, 3].map(|index| value_at(index) as i32))
            }

            atom if atom == self.transient && kind == ATOM_WINDOW && word_count == 1 => {
                Metadata::TransientFor(value_at(0))
            }
            atom if atom == self.hints && kind == self.hints && word_count >= HINTS_MIN_WORDS => {
                Metadata::Hints {
                    flags: value_at(0),
                    input: value_at(1) != 0,
                    initial_state: value_at(2),
                    icon_pixmap: value_at(3),
                    icon_window: value_at(4),
                    icon_position: pair_at(5),
                    icon_mask: value_at(7),
                    window_group: (word_count >= HINTS_WITH_GROUP_WORDS).then(|| value_at(8)),
                }
            }
            atom if atom == self.normal_hints
                && kind == self.size_hints
                && word_count >= NORMAL_HINTS_MIN_WORDS =>
            {
                Metadata::NormalHints {
                    flags: value_at(0),
                    minimum: pair_at(5),
                    maximum: pair_at(7),
                    increment: pair_at(9),
                    min_aspect: pair_at(11),
                    max_aspect: pair_at(13),
                    base: (word_count >= NORMAL_HINTS_WITH_BASE_WORDS).then(|| pair_at(15)),
                    gravity: (word_count >= NORMAL_HINTS_WITH_GRAVITY_WORDS).then(|| value_at(17)),
                }
            }

            atom if atom == self.motif
                && kind == self.motif
                && word_count >= MOTIF_HINTS_MIN_WORDS =>
            {
                Metadata::MotifHints {
                    flags: value_at(0),
                    functions: value_at(1),
                    decorations: value_at(2),
                    input_mode: value_at(3) as i32,
                    status: value_at(4),
                }
            }

            _ => return None,
        })
    }
}
