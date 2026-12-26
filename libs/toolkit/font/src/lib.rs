//! Panel font discovery, OpenType outlines and horizontal text layout.
mod bitmap;
mod color;
mod discovery;
mod emoji;
mod face;
mod glyph_cache;
mod gvar;
mod layout;
mod outline;
mod plan;
mod read;
mod variation;

pub use bitmap::Bitmap;
pub use discovery::{EMOJI, FontIndex};
pub use emoji::{emoji_candidate, text_units};
pub use face::Face;
pub use glyph_cache::GlyphCache;
pub use layout::{Glyph, Layout, Line};
pub use stilra_image_thumbnail::thumbnail::Tile as ColorTile;

/// Body font family used when the config names none.
pub const DEFAULT_FONT: &str = "Inter";

/// Monospace font family used when the config names none.
pub const DEFAULT_MONO: &str = "Noto Sans Mono";

use read::{Read, table};
use std::sync::Arc;

/// Unicode platform in `cmap` encoding records.
const PLATFORM_UNICODE: u16 = 0;

/// Windows platform in `cmap` encoding records.
const PLATFORM_WINDOWS: u16 = 3;

/// Windows Unicode BMP encoding.
const WINDOWS_ENCODING_BMP: u16 = 1;

/// Windows Unicode full repertoire encoding.
const WINDOWS_ENCODING_FULL: u16 = 10;

/// Segment mapping to delta values, covering the BMP.
const CMAP_FORMAT_SEGMENTS: u16 = 4;

/// Segmented coverage with 32-bit code points.
const CMAP_FORMAT_GROUPS: u16 = 12;

/// Size of one sequential map group in a format 12 subtable.
const CMAP_GROUP_SIZE: usize = 12;

/// Byte offset of `unitsPerEm` in the `head` table.
const HEAD_UNITS_PER_EM: usize = 18;

// Byte offsets of `hhea` fields.
const HHEA_NUMBER_OF_H_METRICS: usize = 34;

/// Byte offset of `numGlyphs` in the `maxp` table.
const MAXP_NUM_GLYPHS: usize = 4;

/// A parsed TrueType outline or OpenType color bitmap font sharing its file bytes.
#[derive(Clone)]
pub struct Font {
    // PERF: share FontInner behind one Arc so FontIndex::loaded can hold Weak handles and drop unused fallbacks.
    pub(crate) inner: Arc<FontInner>,
}

pub(crate) struct FontInner {
    pub(crate) data: Arc<Bytes>,
    /// Byte offset of the chosen `cmap` subtable (format 4 or 12) in `data`.
    pub(crate) cmap: usize,
    /// Design units per em; never zero.
    pub(crate) units: u16,
    /// Number of glyphs in the font.
    pub(crate) count: u16,
    /// The same bytes in the shaping library, at the default weight.
    pub(crate) shaper: harfrust::Font,
    /// Shape plans for every size and weight of this font.
    pub(crate) plans: plan::PlanCache,
    pub(crate) color: Option<color::Source>,
}

/// Font file bytes shared with the shaping library.
enum Bytes {
    Shared(Arc<[u8]>),
    Owned(Box<[u8]>),
    Mapped(stilra_sys::file_map::FileMap),
}

impl std::ops::Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Shared(data) => data,
            Self::Owned(data) => data,
            Self::Mapped(map) => map.as_bytes(),
        }
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl Font {
    /// Count shared font file storage once per allocation.
    pub fn retained_bytes<'a>(fonts: impl IntoIterator<Item = &'a Self>) -> usize {
        let mut seen = std::collections::HashSet::new();
        fonts
            .into_iter()
            .filter(|font| seen.insert(font.inner.data.as_ptr()))
            .map(|font| font.inner.data.len())
            .sum()
    }

    pub fn parse(data: impl Into<Arc<[u8]>>) -> Option<Self> {
        Self::from_bytes(Arc::new(Bytes::Shared(data.into())))
    }

    /// The font file at `path`, mapped and shared with every other user of it on this thread
    /// for as long as the file stays the same.
    pub fn open(path: &std::path::Path) -> Option<Self> {
        discovery::shared_font(path)
    }

    /// Keep a file read's allocation for shaping and rasterization. Discard
    /// any unused capacity before sharing the immutable bytes.
    pub fn parse_owned(data: Vec<u8>) -> Option<Self> {
        Self::from_bytes(Arc::new(Bytes::Owned(data.into_boxed_slice())))
    }

    /// Share a read-only mapping of the font file with shaping and rasterization.
    pub fn parse_mapped(map: stilra_sys::file_map::FileMap) -> Option<Self> {
        Self::from_bytes(Arc::new(Bytes::Mapped(map)))
    }

    fn from_bytes(data: Arc<Bytes>) -> Option<Self> {
        let cmap = best_cmap_subtable(&data)?;

        let units = table(&data, b"head")?.u16(HEAD_UNITS_PER_EM)?;
        let metrics = table(&data, b"hhea")?.u16(HHEA_NUMBER_OF_H_METRICS)?;
        let count = table(&data, b"maxp")?.u16(MAXP_NUM_GLYPHS)?;

        let color = if table(&data, b"CBLC").is_some() && table(&data, b"CBDT").is_some() {
            Some(color::Source::Embedded)
        } else {
            table(&data, b"glyf")?;
            table(&data, b"loca")?;
            None
        };
        table(&data, b"hmtx")?;

        let valid = units > 0 && metrics > 0 && metrics <= count;

        let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
        let shaper = harfrust::Font::new(bytes, 0)?;

        valid.then(|| Self {
            inner: Arc::new(FontInner {
                data,
                shaper,
                plans: plan::PlanCache::default(),
                color,
                cmap,
                units,
                count,
            }),
        })
    }

    pub(crate) fn table(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        table(&self.inner.data, tag)
    }

    pub fn glyph(&self, ch: char) -> Option<u16> {
        let subtable = &self.inner.data[self.inner.cmap..];

        let id = if subtable.u16(0)? == CMAP_FORMAT_GROUPS {
            glyph_from_groups(subtable, ch as u32)?
        } else {
            glyph_from_segments(subtable, u16::try_from(ch as u32).ok()?)?
        };

        (id > 0 && id < self.inner.count).then_some(id)
    }
}

/// Offset of the preferred Unicode `cmap` subtable, preferring format 12 over 4.
///
/// Returns `None` for a malformed table or when no usable subtable exists.
fn best_cmap_subtable(data: &[u8]) -> Option<usize> {
    let cmap = table(data, b"cmap")?;
    let mut best: Option<(u16, usize)> = None;

    for index in 0..cmap.u16(2)? as usize {
        let record = 4 + 8 * index;
        let platform = cmap.u16(record)?;
        let is_windows_unicode = platform == PLATFORM_WINDOWS
            && matches!(
                cmap.u16(record + 2)?,
                WINDOWS_ENCODING_BMP | WINDOWS_ENCODING_FULL
            );

        if platform != PLATFORM_UNICODE && !is_windows_unicode {
            continue;
        }

        let subtable = cmap.get(cmap.u32(record + 4)? as usize..)?;
        let format = subtable.u16(0)?;
        let supported = matches!(format, CMAP_FORMAT_SEGMENTS | CMAP_FORMAT_GROUPS);

        if supported && best.is_none_or(|(previous_format, _)| format > previous_format) {
            let offset = subtable.as_ptr() as usize - data.as_ptr() as usize;
            best = Some((format, offset));
        }
    }

    best.map(|(_, offset)| offset)
}

/// Look up a code point in a format 12 subtable of sequential map groups.
#[inline]
fn glyph_from_groups(subtable: &[u8], codepoint: u32) -> Option<u16> {
    let count = subtable.u32(12)? as usize;
    let groups = subtable.get(16..)?.get(..CMAP_GROUP_SIZE * count)?;

    let group = (0..count).binary_first(|index| {
        let end_codepoint = groups.u32(index * CMAP_GROUP_SIZE + 4).unwrap_or(0);
        end_codepoint >= codepoint
    });
    let start_codepoint = groups.u32(group * CMAP_GROUP_SIZE)?;
    let start_glyph = groups.u32(group * CMAP_GROUP_SIZE + 8)?;

    let glyph = start_glyph.checked_add(codepoint.checked_sub(start_codepoint)?)?;

    u16::try_from(glyph).ok()
}

/// Look up a BMP code point in a format 4 subtable of segments.
///
/// The subtable stores parallel arrays of end codes, start codes, deltas and
/// range offsets after a 14-byte header and a reserved pad word.
#[inline]
fn glyph_from_segments(subtable: &[u8], codepoint: u16) -> Option<u16> {
    let count = subtable.u16(6)? as usize / 2;
    let segment = (0..count).binary_first(|index| {
        let end_code = subtable.u16(14 + index * 2).unwrap_or(0);
        end_code >= codepoint
    });

    if segment == count {
        return None;
    }

    let start_code = subtable.u16(16 + 2 * count + 2 * segment)?;
    let offset = codepoint.checked_sub(start_code)?;
    let delta = subtable.u16(16 + 4 * count + 2 * segment)?;
    let range_offset_at = 16 + 6 * count + 2 * segment;
    let range_offset = subtable.u16(range_offset_at)?;

    // A zero range offset maps by delta alone; otherwise the range offset
    // points, relative to itself, into the glyph index array.
    let base = if range_offset == 0 {
        codepoint
    } else {
        let glyph = subtable.u16(range_offset_at + range_offset as usize + offset as usize * 2)?;

        if glyph == 0 {
            return None;
        }

        glyph
    };

    Some(base.wrapping_add(delta))
}

/// Binary search for the first index whose predicate holds.
trait BinaryFirst {
    /// The first index in the range for which `predicate` is true, assuming
    /// the predicate is monotonic. Returns the range end when none matches.
    fn binary_first(self, predicate: impl Fn(usize) -> bool) -> usize;
}

impl BinaryFirst for std::ops::Range<usize> {
    fn binary_first(self, predicate: impl Fn(usize) -> bool) -> usize {
        let mut low = self.start;
        let mut high = self.end;

        while low < high {
            let middle = (low + high) / 2;

            if predicate(middle) {
                high = middle
            } else {
                low = middle + 1
            }
        }

        low
    }
}

#[test]
fn owned_file_storage_and_shared_input_keep_their_allocation_identity() {
    let source = include_bytes!("../tests/fixtures/NotoSans.ttf");
    let bytes = source.to_vec();
    let address = bytes.as_ptr();
    let owned = Font::parse_owned(bytes).unwrap();
    assert_eq!(owned.inner.data.as_ptr(), address);
    assert_eq!(Font::retained_bytes([&owned, &owned.clone()]), source.len());

    // Distinct parse calls over one Arc still refer to the same glyph cache key.
    let bytes = Arc::<[u8]>::from(source.as_slice());
    let first = Font::parse(bytes.clone()).unwrap();
    let second = Font::parse(bytes).unwrap();
    assert_eq!(Font::retained_bytes([&first, &second]), source.len());
    assert_eq!(Font::retained_bytes([&owned, &first]), 2 * source.len());
    let mut cache = GlyphCache::new(8);
    let id = owned.glyph('A').unwrap();
    let mut bytes = Vec::new();
    for font in [&first, &second, &owned] {
        assert_eq!(font.glyph('A'), Some(id));
        let face = Face::new(font, 14., 400, false).unwrap();
        assert!(cache.get(&face, id, 0, false).is_some());
        bytes.push(cache.retained_bytes());
    }

    assert!(bytes[0] > 0);
    assert_eq!(bytes[1], bytes[0]);
    assert_eq!(bytes[2], bytes[0] * 2);
}
