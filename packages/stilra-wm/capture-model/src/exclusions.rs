//! Exclusion rules and where excluded content sits on the output. Building the layout from
//! the surfaces is `stilra-wm`'s `capture/exclude.rs`.

use wm_core_api::layout::Rect;
use wm_capture::overlay::{Covered, Piece};
use wm_settings::config::{ExcludeMode, ExcludeRule};

/// Id of the wm overlay banner (config errors, notices) among hidden content.
pub const BANNER: u32 = u32::MAX;
/// Where excluded content is on the output, bottom to top.
#[derive(Default, PartialEq)]
pub struct Layout {
    /// Ids of hidden content: topmost excluded surfaces and [`BANNER`].
    pub hidden: Vec<u32>,
    /// Rectangles restored from the underlay. Each pixel belongs to the lowest
    /// hidden content over it, whose pixels it saves before that content draws.
    pub restored: Vec<Piece>,
    pub covered: Vec<Covered>,
    /// Overview covers an output while excluded content exists (any workspace) or
    /// the banner overlaps Overview; the GPU capture patch redacts Overview itself.
    pub overview_redacted: bool,
}

impl Layout {
    pub fn clear(&mut self) {
        self.hidden.clear();
        self.restored.clear();
        self.covered.clear();
        self.overview_redacted = false;
    }

    /// Cover all of `rect` with `mode`, or nothing for `None`; `true` when that changed.
    ///
    /// A window capture shows only its own tree: when a rule matches the
    /// toplevel, nothing is left to restore, so the whole image is covered.
    pub fn cover_all(&mut self, rect: Rect, mode: Option<ExcludeMode>) -> bool {
        let unchanged = match (mode, self.covered.as_slice()) {
            (None, []) => true,
            (Some(mode), [only]) => only.rect == rect && only.mode == mode,
            _ => false,
        };

        if unchanged {
            return false;
        }

        self.covered.clear();
        self.covered.extend(mode.map(|mode| Covered { rect, mode }));

        true
    }

    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        let restored = self.restored.iter().map(|piece| piece.rect);
        let covered = self.covered.iter().map(|covered| covered.rect);

        restored.chain(covered)
    }
}

/// Exclude rules and the current layout of excluded content.
#[derive(Default)]
pub struct Exclusions {
    pub rules: Vec<ExcludeRule>,
    pub layout: Layout,
    /// Next layout, built beside the current one to keep both allocations.
    pub next: Layout,
    /// Visible surfaces bottom to top, as `State.surfaces` indices with their
    /// rule mode; kept for its allocation.
    pub order: Vec<(usize, Option<ExcludeMode>)>,
    /// Surface id -> index map for `sort`, kept for its allocation.
    pub indices: std::collections::HashMap<u32, usize>,
    /// Rectangle lists for subtraction, kept for their allocations.
    pub cuts: Vec<Rect>,
    pub pieces: Vec<Rect>,
    pub remainder: Vec<Rect>,
}

impl Exclusions {
    pub fn set_rules(&mut self, rules: Vec<ExcludeRule>) {
        self.rules = rules;
    }

    /// Ids of hidden content; damage under it must not be culled.
    #[inline]
    pub fn hidden(&self) -> &[u32] {
        &self.layout.hidden
    }

    /// Whether `id` is hidden content, so compose must draw everything under it.
    #[inline]
    pub fn hides(&self, id: u32) -> bool {
        self.layout.hidden.contains(&id)
    }

    /// True only when no capture redaction (desktop or overview) is active.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.layout.hidden.is_empty()
            && self.layout.covered.is_empty()
            && !self.layout.overview_redacted
    }

    /// Whether CPU capture copies need an underlay/covered overlay pass.
    #[inline]
    pub fn has_overlay(&self) -> bool {
        !self.layout.restored.is_empty() || !self.layout.covered.is_empty()
    }

    /// Whether Overview's GPU capture patch must redact excluded content.
    #[inline]
    pub fn overview_redacted(&self) -> bool {
        self.layout.overview_redacted
    }


    /// Forget the layout once no capture reads the output.
    pub fn clear(&mut self) {
        self.layout.clear();
    }

    /// Add hidden content at `rect`, owning the part no lower hidden content owns.
    pub fn hide(&mut self, id: u32, rect: Rect) {
        if rect.is_empty() {
            return;
        }

        if !self.next.hidden.contains(&id) {
            self.next.hidden.push(id);
        }
        self.pieces.clear();
        self.pieces.push(rect);

        for index in 0..self.next.restored.len() {
            let cut = self.next.restored[index].rect;
            self.subtract(cut);
        }

        let owned = self.pieces.iter().map(|&rect| Piece { id, rect });
        self.next.restored.extend(owned);
    }

    pub fn subtract(&mut self, cut: Rect) {
        self.remainder.clear();

        for piece in &self.pieces {
            self.remainder
                .extend_from_slice(piece.subtract(cut).as_slice());
        }

        std::mem::swap(&mut self.pieces, &mut self.remainder);
    }
}
