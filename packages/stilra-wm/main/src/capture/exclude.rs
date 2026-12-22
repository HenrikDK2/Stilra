//! Exclusions: content no capture may show (`screenshare { exclude }`, wm overlays).
//!
//! Before each draw, while a capture reads `State.frame`, the visible excluded
//! content is sorted into two kinds. Hidden content has no other surface over
//! it: compose saves the pixels underneath (`underlay.rs`) and every copy
//! restores them, so it is gone for real. Covered content has other surfaces
//! partly over it: its visible pieces are masked or frosted instead of copied.
//! Any change damages old and new rectangles, so every buffer catches up.

use crate::{render::Damage, state::Surface};
#[cfg(feature = "unit-tests")]
mod anim_tests;
#[cfg(feature = "unit-tests")]
mod tests;
use wm_core::{
    config::{ExcludeMode, ExcludeRule},
    layout::Rect,
};

/// Id of the wm overlay banner (config errors, notices) among hidden content.
pub(crate) const BANNER: u32 = u32::MAX;

pub(crate) use wm_capture::overlay::{Covered, Piece};

/// Surfaces walked up from a subsurface or popup to its toplevel or layer surface.
const MAX_PARENT_DEPTH: usize = 16;

/// Where excluded content is on the output, bottom to top.
#[derive(Default, PartialEq)]
pub(crate) struct Layout {
    /// Ids of hidden content: topmost excluded surfaces and [`BANNER`].
    hidden: Vec<u32>,
    /// Rectangles restored from the underlay. Each pixel belongs to the lowest
    /// hidden content over it, whose pixels it saves before that content draws.
    pub(crate) restored: Vec<Piece>,
    pub(crate) covered: Vec<Covered>,
    /// Overview covers an output while excluded content exists (any workspace) or
    /// the banner overlaps Overview; the GPU capture patch redacts Overview itself.
    overview_redacted: bool,
}

impl Layout {
    fn clear(&mut self) {
        self.hidden.clear();
        self.restored.clear();
        self.covered.clear();
        self.overview_redacted = false;
    }

    /// Cover all of `rect` with `mode`, or nothing for `None`; `true` when that changed.
    ///
    /// A window capture shows only its own tree: when a rule matches the
    /// toplevel, nothing is left to restore, so the whole image is covered.
    pub(crate) fn cover_all(&mut self, rect: Rect, mode: Option<ExcludeMode>) -> bool {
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

    fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        let restored = self.restored.iter().map(|piece| piece.rect);
        let covered = self.covered.iter().map(|covered| covered.rect);

        restored.chain(covered)
    }
}

/// Exclude rules and the current layout of excluded content.
#[derive(Default)]
pub(crate) struct Exclusions {
    rules: Vec<ExcludeRule>,
    pub(crate) layout: Layout,
    /// Next layout, built beside the current one to keep both allocations.
    next: Layout,
    /// Visible surfaces bottom to top, as `State.surfaces` indices with their
    /// rule mode; kept for its allocation.
    order: Vec<(usize, Option<ExcludeMode>)>,
    /// Surface id -> index map for `sort`, kept for its allocation.
    indices: std::collections::HashMap<u32, usize>,
    /// Rectangle lists for subtraction, kept for their allocations.
    cuts: Vec<Rect>,
    pieces: Vec<Rect>,
    remainder: Vec<Rect>,
}

/// Visible content the layout is built from.
pub(crate) struct Scene<'a> {
    pub(crate) surfaces: &'a [Surface],
    pub(crate) model: &'a wm_core::focus::Desktop,
    pub(crate) banner: Option<Rect>,
    pub(crate) overview: Option<Rect>,
    pub(crate) has_ghosts: bool,
    pub(crate) bounds: Rect,
    pub(crate) background: [u8; 4],
}

impl Exclusions {
    pub(crate) fn set_rules(&mut self, rules: Vec<ExcludeRule>) {
        self.rules = rules;
    }

    /// Ids of hidden content; damage under it must not be culled.
    pub(crate) fn hidden(&self) -> &[u32] {
        &self.layout.hidden
    }

    /// Whether `id` is hidden content, so compose must draw everything under it.
    pub(crate) fn hides(&self, id: u32) -> bool {
        self.layout.hidden.contains(&id)
    }

    /// True only when no capture redaction (desktop or overview) is active.
    pub(crate) fn is_empty(&self) -> bool {
        self.layout.hidden.is_empty()
            && self.layout.covered.is_empty()
            && !self.layout.overview_redacted
    }

    /// Whether CPU capture copies need an underlay/covered overlay pass.
    pub(crate) fn has_overlay(&self) -> bool {
        !self.layout.restored.is_empty() || !self.layout.covered.is_empty()
    }

    /// Whether Overview's GPU capture patch must redact excluded content.
    pub(crate) fn overview_redacted(&self) -> bool {
        self.layout.overview_redacted
    }

    /// Whether any mapped surface on any workspace matches an exclude rule.
    pub(crate) fn any_excluded(&self, surfaces: &[Surface]) -> bool {
        !self.rules.is_empty()
            && surfaces
                .iter()
                .any(|surface| surface.mapped && self.mode(surface, surfaces).is_some())
    }

    /// Forget the layout once no capture reads the output.
    pub(crate) fn clear(&mut self) {
        self.layout.clear();
    }

    /// Rebuild the layout; a change damages old and new rectangles in `dirty`
    /// and returns `true`.
    pub(crate) fn update(&mut self, scene: &Scene<'_>, dirty: &mut Damage) -> bool {
        self.next.clear();
        self.order.clear();

        if let Some(overview) = scene.overview {
            let banner_on_overview = scene
                .banner
                .is_some_and(|banner| !banner.clip(overview).is_empty());
            let ghosts_with_rules = !self.rules.is_empty() && scene.has_ghosts;
            self.next.overview_redacted =
                self.any_excluded(scene.surfaces) || banner_on_overview || ghosts_with_rules;
        }

        // Without rules only the banner can be hidden: skip walking the surfaces.
        if !self.rules.is_empty() {
            self.sort(scene);
        }

        for position in 0..self.order.len() {
            let (index, Some(mode)) = self.order[position] else {
                continue;
            };

            let surface = &scene.surfaces[index];
            let rect = drawn_rect(surface).unwrap_or_default().clip(scene.bounds);

            for part in outside_overview(rect, scene.overview) {
                // Excluded content above does not count: it is hidden or covered itself.
                let shown = self.order[position + 1..]
                    .iter()
                    .filter(|(_, mode)| mode.is_none())
                    .map(|&(index, _)| &scene.surfaces[index]);

                let overlapped = shown
                    .clone()
                    .any(|other| !drawn_rect(other).unwrap_or_default().clip(part).is_empty());

                if !overlapped {
                    self.hide(surface.id, part);
                    continue;
                }

                self.cuts.clear();
                self.cuts.extend(shown.filter_map(opaque_area));
                self.pieces.clear();
                self.pieces.push(part);

                for cut in 0..self.cuts.len() {
                    self.subtract(self.cuts[cut]);
                }

                let covered = self.pieces.iter().map(|&rect| Covered { rect, mode });
                self.next.covered.extend(covered);
            }
        }

        if let Some(banner) = scene.banner {
            let banner = banner.clip(scene.bounds);
            for part in outside_overview(banner, scene.overview) {
                self.hide(BANNER, part);
            }
        }

        // Hidden pixels restored over a frosted piece would show through: mask it.
        for covered in &mut self.next.covered {
            let restored = self.next.restored.iter();

            if restored
                .clone()
                .any(|piece| !piece.rect.clip(covered.rect).is_empty())
            {
                covered.mode = ExcludeMode::Mask;
            }
        }

        if self.next == self.layout {
            return false;
        }

        for rect in self.layout.rects().chain(self.next.rects()) {
            dirty.add(rect);
        }

        if self.layout.overview_redacted != self.next.overview_redacted
            && let Some(overview) = scene.overview
        {
            dirty.add(overview);
        }

        std::mem::swap(&mut self.layout, &mut self.next);
        true
    }

    /// Fill `order` with the visible surfaces and their modes.
    fn sort(&mut self, scene: &Scene<'_>) {
        let ordered = crate::effects::Scene {
            surfaces: scene.surfaces,
            model: scene.model,
            bounds: scene.bounds,
            background: scene.background,
        };

        // Index of each surface id, the first one winning as a front-to-back scan would.
        self.indices.clear();

        for (index, surface) in scene.surfaces.iter().enumerate() {
            self.indices.entry(surface.id).or_insert(index);
        }

        for surface in ordered
            .ordered()
            .filter(|surface| drawn_rect(surface).is_some())
        {
            let index = self.indices.get(&surface.id).copied().unwrap_or_default();
            let mode = self.mode(surface, scene.surfaces);
            self.order.push((index, mode));
        }
    }

    /// The rule mode for `surface`: the strongest rule matching it or any
    /// surface it belongs to (subsurface and popup parents, transient parents,
    /// up to its toplevel or layer surface). Mask wins over blur.
    pub(crate) fn mode(&self, surface: &Surface, all: &[Surface]) -> Option<ExcludeMode> {
        if self.rules.is_empty() {
            return None;
        }

        let mut strongest = None;
        let mut current = Some(surface);

        for _ in 0..MAX_PARENT_DEPTH {
            let Some(node) = current else {
                break;
            };

            let layer = node
                .layer_shell
                .role
                .as_ref()
                .map(|_| node.layer_shell.namespace.as_str());
            let app_id = node.window.app_id.as_deref();

            for rule in &self.rules {
                if rule.matches(app_id, &node.window.title, layer) {
                    strongest = Some(stronger(strongest, rule.mode));
                }
            }

            if strongest == Some(ExcludeMode::Mask) {
                break;
            }

            current = parent(node, all);
        }

        strongest
    }

    /// Add hidden content at `rect`, owning the part no lower hidden content owns.
    fn hide(&mut self, id: u32, rect: Rect) {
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

    fn subtract(&mut self, cut: Rect) {
        self.remainder.clear();

        for piece in &self.pieces {
            self.remainder
                .extend_from_slice(piece.subtract(cut).as_slice());
        }

        std::mem::swap(&mut self.pieces, &mut self.remainder);
    }
}

/// Pieces of `rect` not covered by `overview`.
fn outside_overview(rect: Rect, overview: Option<Rect>) -> impl Iterator<Item = Rect> {
    let mut out = [Rect::default(); 4];
    let mut len = 0;

    if !rect.is_empty() {
        match overview {
            Some(cover) => {
                for piece in rect.subtract(cover).as_slice() {
                    out[len] = *piece;
                    len += 1;
                }
            }
            None => {
                out[0] = rect;
                len = 1;
            }
        }
    }

    out.into_iter().take(len)
}

fn stronger(held: Option<ExcludeMode>, mode: ExcludeMode) -> ExcludeMode {
    if held == Some(ExcludeMode::Mask) {
        ExcludeMode::Mask
    } else {
        mode
    }
}

/// The surface `surface` is drawn for: subsurface or popup parent, else transient parent.
fn parent<'a>(surface: &Surface, all: &'a [Surface]) -> Option<&'a Surface> {
    let object = surface.sub.as_ref().map(|sub| &sub.parent).or(surface
        .popups
        .xdg
        .as_ref()
        .map(|popup| &popup.parent));

    if let Some(object) = object {
        return all.iter().find(|other| other.obj == *object);
    }

    let id = surface.window.parent_id?;

    all.iter().find(|other| other.id == id)
}

/// Rectangle a surface currently draws into: its animated visual, else its tile.
fn drawn_rect(surface: &Surface) -> Option<Rect> {
    surface
        .visual
        .map(|visual| visual.visible())
        .or(surface.rect)
}

/// The part of `surface` compose paints opaquely: its tile when the buffer
/// fills the content, else only the buffer, like damage culling.
/// Surfaces that are translucent, animating, or have rounded corners are not opaque.
fn opaque_area(surface: &Surface) -> Option<Rect> {
    if surface.image.alpha
        || !surface.full_opacity()
        || surface.visual.is_some()
        || surface.decoration.corners.rounded()
    {
        return None;
    }

    let content = surface.content();
    let image = surface.buffer_rect().clip(content);

    if image == content {
        surface.rect
    } else {
        Some(image)
    }
}
