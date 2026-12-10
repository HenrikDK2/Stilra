//! Font families and glyph rasterization into label masks.

use super::prewarm::{Prewarm, Wake, Warm, default_ready};
use super::{Label, Style, Text};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use stilra_font::{DEFAULT_FONT, DEFAULT_MONO};
use stilra_font::{Face, Font, FontIndex, GlyphCache, Layout};
use stilra_raster::Mask;

/// Glyph bitmaps kept across labels.
const GLYPH_CACHE: usize = 256;

impl Text {
    /// Bytes reserved for cached glyph coverage.
    pub fn glyph_bytes(&self) -> usize {
        self.shaper.glyphs.retained_bytes()
    }

    /// Bytes held by loaded font files, counting shared data once.
    pub fn font_bytes(&self) -> usize {
        let families = &self.shaper.families;
        let fonts = families.body.fonts.iter().chain(&families.mono.fonts);

        match families.index.as_ref() {
            Some(index) => index.retained_bytes(&fonts.collect::<Vec<_>>()),
            None => Font::retained_bytes(fonts),
        }
    }
}

/// How far a family has come in loading system fallback faces.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fallbacks {
    Missing,
    /// A label needed them; the worker has not delivered yet.
    Waiting,
    Loaded,
}

/// One configured family: a font file or a family name, plus system fallbacks.
struct Family {
    name: String,
    mono: bool,
    fonts: Vec<Font>,
    fallbacks: Fallbacks,
    /// Scan system fonts when the configured file lacks a glyph; otherwise
    /// discovery only resolves a family name.
    discover_missing: bool,
}

impl Family {
    fn new(name: &str, mono: bool) -> Self {
        // An explicit file renders at once. System fallback faces are discovered
        // only when a label needs a glyph that file lacks.
        let fonts = std::path::Path::new(name)
            .is_file()
            .then(|| std::fs::read(name).ok().and_then(Font::parse))
            .flatten()
            .into_iter()
            .collect();

        Self {
            name: name.into(),
            mono,
            fonts,
            fallbacks: Fallbacks::Missing,
            discover_missing: true,
        }
    }

    /// Loads fallback faces for `text`. A family without any face has nothing to draw
    /// with yet and scans on the spot; one that only lacks a glyph keeps its faces and
    /// waits for the worker instead of stalling the caller.
    fn refresh(&mut self, text: &str, index: &mut Option<FontIndex>) {
        let covered = text
            .chars()
            .all(|ch| self.fonts.iter().any(|font| font.glyph(ch).is_some()));

        let needs_discovery = if self.discover_missing {
            !covered
        } else {
            self.fonts.is_empty()
        };

        if self.fallbacks == Fallbacks::Loaded || !needs_discovery {
            return;
        }

        if !self.fonts.is_empty() {
            self.fallbacks = Fallbacks::Waiting;
            return;
        }

        let index = index.get_or_insert_with(FontIndex::discover);

        if self.name
            != if self.mono {
                DEFAULT_MONO
            } else {
                DEFAULT_FONT
            }
            && index.resolve(&self.name, "Regular").is_none()
        {
            stilra_log::warn!("font", requested = self.name, "requested font unavailable");
        }

        self.fonts = index.panel_fonts(&self.name, self.mono);
        self.fallbacks = Fallbacks::Loaded;
    }

    fn adopt(&mut self, fonts: Vec<Font>) {
        if self.fallbacks == Fallbacks::Waiting {
            stilra_log::debug!("font", requested = self.name, "using fallback glyphs");
            self.fonts = fonts;
            self.fallbacks = Fallbacks::Loaded;
        }
    }
}

struct Families {
    body: Family,
    mono: Family,
    index: Option<FontIndex>,
    /// Font tree walk and fallback file reads for glyphs the first faces lack, done on a
    /// worker started by the first such glyph and never waited for.
    prewarm: Prewarm,
    cancel: Arc<AtomicBool>,
    /// Fallback faces arrived: cached labels drawn without them are stale.
    changed: bool,
    ready: Option<Wake>,
}

impl Families {
    /// Takes the worker's result if it is done; never waits for it.
    fn poll(&mut self) -> bool {
        let Prewarm::Running(receiver) = &self.prewarm else {
            return std::mem::take(&mut self.changed);
        };

        match receiver.try_recv() {
            Ok(warm) => {
                self.index.get_or_insert(warm.index);
                self.body.adopt(warm.body);
                self.mono.adopt(warm.mono);
                self.prewarm = Prewarm::Idle;
                self.changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.prewarm = Prewarm::Off,
            Err(mpsc::TryRecvError::Empty) => {}
        }

        std::mem::take(&mut self.changed)
    }

    fn start_prewarm(&mut self) {
        if !matches!(self.prewarm, Prewarm::Idle)
            || !(self.body.fallbacks == Fallbacks::Waiting
                || self.mono.fallbacks == Fallbacks::Waiting)
        {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        let ready = self.ready.clone().or_else(default_ready);
        let (cancel, font, mono) = (
            self.cancel.clone(),
            self.body.name.clone(),
            self.mono.name.clone(),
        );
        let spawned = std::thread::Builder::new()
            .name("font-prewarm".into())
            .spawn(move || {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let index = FontIndex::discover();

                if cancel.load(Ordering::Relaxed) {
                    return;
                }

                let body = index.panel_fonts(&font, false);
                let mono = index.panel_fonts(&mono, true);
                let sent = sender.send(Warm { index, body, mono }).is_ok();

                if sent && let Some(ready) = ready {
                    ready();
                }
            });

        self.prewarm = if spawned.is_ok() {
            Prewarm::Running(receiver)
        } else {
            Prewarm::Off
        };
    }

    fn for_text(&mut self, text: &str, style: Style) -> &[Font] {
        if !style.mono {
            self.body.refresh(text, &mut self.index);
            self.start_prewarm();

            return &self.body.fonts;
        }

        let warn_if_empty =
            self.mono.fallbacks != Fallbacks::Loaded && self.mono.name == DEFAULT_MONO;

        self.mono.refresh(text, &mut self.index);
        self.start_prewarm();

        if !self.mono.fonts.is_empty() {
            return &self.mono.fonts;
        }

        self.body.refresh(text, &mut self.index);
        self.start_prewarm();

        if self.body.fonts.is_empty() && warn_if_empty {
            stilra_log::warn!(
                "font",
                requested = DEFAULT_MONO,
                "no usable mono or body font"
            );
        }

        &self.body.fonts
    }
}

/// Fonts and glyph cache; turns text into coverage masks and measurements.
pub(super) struct Shaper {
    families: Families,
    glyphs: GlyphCache,
}

impl Drop for Shaper {
    fn drop(&mut self) {
        self.families.cancel.store(true, Ordering::Relaxed);
    }
}

impl Shaper {
    pub(super) fn new(font: &str, mono: &str) -> Self {
        Self {
            families: Families {
                body: Family::new(font, false),
                mono: Family::new(mono, true),
                index: None,
                prewarm: Prewarm::Idle,
                cancel: Arc::new(AtomicBool::new(false)),
                changed: false,
                ready: None,
            },
            glyphs: GlyphCache::new(GLYPH_CACHE),
        }
    }

    /// Explicit font files stay alone: no system scan for glyphs they lack.
    pub(super) fn without_fallback_discovery(&mut self) {
        self.families.cancel.store(true, Ordering::Relaxed);
        self.families.prewarm = Prewarm::Off;
        self.families.body.discover_missing = false;
        self.families.mono.discover_missing = false;
    }

    /// Calls `wake` from the worker thread once fallback faces are ready, so the host can
    /// repaint; without it they show on the next unrelated paint.
    pub(super) fn set_fonts_ready(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.families.ready = Some(Arc::new(wake));
    }

    /// Whether fallback faces arrived since the last call, making cached labels stale.
    pub(super) fn fonts_changed(&mut self) -> bool {
        self.families.poll()
    }

    /// Whether the worker still reads fallback faces: a later paint may draw more glyphs.
    pub(super) fn fonts_pending(&self) -> bool {
        matches!(self.families.prewarm, Prewarm::Running(_))
    }

    /// Runs `measure` on a layout of `style` able to draw `text`.
    pub(super) fn with_layout<T>(
        &mut self,
        text: &str,
        style: Style,
        measure: impl FnOnce(&Layout<'_>) -> T,
    ) -> Option<T> {
        let fonts = self.families.for_text(text, style);

        layout(fonts, style).map(|layout| measure(&layout))
    }

    /// One line of `text` at `style`, baseline `style.px` rows below the top.
    pub(super) fn shape(&mut self, text: &str, style: Style) -> Option<Label> {
        if style.px <= 0 {
            return None;
        }

        let text = visible_window(text);
        let fonts = self.families.for_text(text, style);
        let layout = layout(fonts, style)?;
        let line = layout.line(text);
        let advance = (line.width.ceil() as usize).min(MAX_MASK_WIDTH);
        let width = advance + 2;
        let height = (style.px * 2) as usize;
        let mut mask = Mask::new(width, height);

        for glyph in line.glyphs {
            let face = layout.face(glyph.face)?;
            let quarter = (glyph.x * 4.).round() as i32;

            if quarter.div_euclid(4) > width as i32 {
                break;
            }

            let phase = quarter.rem_euclid(4) as u8;
            let bitmap = self.glyphs.get(face, glyph.id, phase, false)?;
            let left = 1 + quarter.div_euclid(4) + bitmap.left;
            let top = style.px + bitmap.top;

            blend_glyph(&mut mask, &bitmap.mask, left, top);
        }

        Some(Label {
            mask,
            px: style.px,
            advance: advance as i32,
        })
    }
}

/// Widest label mask in pixels: a pasted megabyte must not allocate a megabyte-wide row set.
const MAX_MASK_WIDTH: usize = 16_384;

/// Longest text one label shapes; the rest lies far beyond the widest mask.
const MAX_SHAPED_BYTES: usize = 4096;

/// The head of `text` that can show in a label.
fn visible_window(text: &str) -> &str {
    let mut end = text.len().min(MAX_SHAPED_BYTES);

    while !text.is_char_boundary(end) {
        end -= 1;
    }

    &text[..end]
}

/// Faces of `family` at `style` that can draw `text`; `None` without any font.
fn layout(fonts: &[Font], style: Style) -> Option<Layout<'_>> {
    let faces = fonts
        .iter()
        .filter_map(|font| Face::new(font, style.px as f32, style.weight, true))
        .collect();

    Layout::new(faces)
}

/// Adds glyph coverage into `mask` with its top-left corner at `(left, top)`.
fn blend_glyph(mask: &mut Mask, glyph: &Mask, left: i32, top: i32) {
    for row in 0..glyph.height {
        let y = top + row as i32;

        if !(0..mask.height as i32).contains(&y) {
            continue;
        }

        for column in 0..glyph.width {
            let x = left + column as i32;

            if (0..mask.width as i32).contains(&x) {
                let source = glyph.pixels[row * glyph.width + column];
                let target = &mut mask.pixels[y as usize * mask.width + x as usize];

                *target = target.saturating_add(source);
            }
        }
    }
}
