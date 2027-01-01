//! Exclusions: content no capture may show (`screenshare { exclude }`, wm overlays).
//!
//! Before each draw, while a capture reads `State.frame`, the visible excluded
//! content is sorted into two kinds. Hidden content has no other surface over
//! it: compose saves the pixels underneath (`underlay.rs`) and every copy
//! restores them, so it is gone for real. Covered content has other surfaces
//! partly over it: its visible pieces are masked or frosted instead of copied.
//! Any change damages old and new rectangles, so every buffer catches up.

use crate::commit::hints::HintsSurfaceOps as _;
use crate::{render::Damage, state::Surface};
#[cfg(feature = "unit-tests")]
mod anim_tests;
#[cfg(feature = "unit-tests")]
mod tests;
use wm_core::{config::ExcludeMode, layout::Rect};

pub(crate) use wm_capture::overlay::Covered;
pub(crate) use wm_capture_model::exclusions::{BANNER, Exclusions};

/// Surfaces walked up from a subsurface or popup to its toplevel or layer surface.
const MAX_PARENT_DEPTH: usize = 16;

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

/// The layout of excluded content, read from the surfaces.
pub(crate) trait ApplyExclusions {
    /// Whether any mapped surface on any workspace matches an exclude rule.
    fn any_excluded(&self, surfaces: &[Surface]) -> bool;
    /// Rebuild the layout; a change damages old and new rectangles in `dirty`
    /// and returns `true`.
    fn update(&mut self, scene: &Scene<'_>, dirty: &mut Damage) -> bool;
    /// Fill `order` with the visible surfaces and their modes.
    fn sort(&mut self, scene: &Scene<'_>);
    /// The rule mode for `surface`: the strongest rule matching it or any
    /// surface it belongs to (subsurface and popup parents, transient parents,
    /// up to its toplevel or layer surface). Mask wins over blur.
    fn mode(&self, surface: &Surface, all: &[Surface]) -> Option<ExcludeMode>;
}

impl ApplyExclusions for Exclusions {
    fn any_excluded(&self, surfaces: &[Surface]) -> bool {
        !self.rules.is_empty()
            && surfaces
                .iter()
                .any(|surface| surface.mapped && self.mode(surface, surfaces).is_some())
    }

    fn update(&mut self, scene: &Scene<'_>, dirty: &mut Damage) -> bool {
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

    fn mode(&self, surface: &Surface, all: &[Surface]) -> Option<ExcludeMode> {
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
