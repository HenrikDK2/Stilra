use wm_core_api::layout::Rect;
use wm_state::anim::overview::Overview;
use wm_state::picture::Picture;
use wm_state::{State, Surface};
use wm_view_model::animation_path::Visual;

/// A miniature of the desktop scene, assembled in compositor paint order.
pub struct Scene<'a> {
    pub desktop: wm_effects::Scene<'a, Surface, wm_desktop_model::focus::Desktop>,
    pub overview: &'a Overview,
    pub outputs: &'a [wm_output::outputs::Output],
    pub effects: bool,
    /// When set (capture redaction), surfaces matching any exclude rule are omitted.
    pub exclude: Option<&'a wm_capture_model::exclusions::Exclusions>,
}

impl<'a> Scene<'a> {
    pub fn from_state(
        state: &'a State,
        desktop: wm_effects::Scene<'a, Surface, wm_desktop_model::focus::Desktop>,
    ) -> Self {
        Self {
            desktop,
            overview: &state.render.anim.overview,
            outputs: &state.outputs,
            effects: state.render.effects_enabled,
            exclude: None,
        }
    }

    pub fn with_exclusions(self, exclude: &'a wm_capture_model::exclusions::Exclusions) -> Self {
        Self {
            exclude: Some(exclude),
            ..self
        }
    }

    #[inline]
    pub fn bounds(&self) -> Option<Rect> {
        Some(self.outputs.get(self.overview.output?)?.canvas)
    }

    #[inline]
    pub fn previews(&self) -> impl Iterator<Item = (usize, Rect)> {
        self.overview.cards.into_iter().flat_map(|cards| {
            (0..cards.count).filter_map(move |slot| {
                let area = cards.grid.preview(slot);
                (area.width > 0 && area.height > 0).then_some((
                    cards.workspaces[slot],
                    Rect::new(area.x, area.y, area.width, area.height),
                ))
            })
        })
    }

    pub fn draw<E>(
        &self,
        workspace: usize,
        target: Rect,
        mut draw: impl FnMut(&Surface, Picture<'_>, Visual) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(source) = self.source(workspace) else {
            return Ok(());
        };

        let target = fit(source, target);

        let shown = self.desktop.model.monitor_of_workspace(workspace).is_some();

        for layer in -2..=3 {
            for surface in self.desktop.layer(layer) {
                if (shown || self.layer_tree(surface))
                    && let Some(base) = surface.rect
                {
                    self.place(
                        surface,
                        base,
                        Mapping { source, target },
                        surface.decoration.border,
                        &mut draw,
                    )?;
                }
            }

            if !shown && layer == 0 {
                self.draw_hidden(workspace, source, target, &mut draw)?;
            }
        }

        Ok(())
    }

    fn draw_hidden<E>(
        &self,
        workspace: usize,
        source: Rect,
        target: Rect,
        draw: &mut impl FnMut(&Surface, Picture<'_>, Visual) -> Result<(), E>,
    ) -> Result<(), E> {
        let surfaces = self.desktop.surfaces;
        let fullscreen = self.desktop.model.workspace_fullscreen(workspace);

        for (id, model_rect, floating) in self.desktop.model.workspace_scene(workspace) {
            // perf-ok: the loop below already scans every surface per window.
            let Some(root) = surfaces.iter().find(|surface| surface.id == id) else {
                continue;
            };

            if self
                .exclude
                .is_some_and(|exclude| root.exclude_mode(&exclude.rules, surfaces).is_some())
            {
                continue;
            }

            let fullscreen = fullscreen == Some(id);

            let base = if fullscreen {
                source
            } else {
                root.tile(model_rect, floating, root.decoration.border)
            };

            for surface in surfaces {
                if let Some(tile) = self.placed(surface, root, base, source, surfaces.len()) {
                    self.place(
                        surface,
                        tile,
                        Mapping { source, target },
                        !fullscreen && surface.decoration.border,
                        draw,
                    )?;
                }
            }
        }

        Ok(())
    }

    fn source(&self, workspace: usize) -> Option<Rect> {
        self.desktop
            .model
            .monitor_of_workspace(workspace)
            .and_then(|index| self.outputs.get(index))
            .map(|output| output.canvas)
            .or_else(|| {
                let area = self.desktop.model.workspace_area(workspace);
                self.outputs
                    .iter()
                    .find(|output| !area.clip(output.canvas).is_empty())
                    .map(|output| output.canvas)
            })
            .or_else(|| self.bounds())
    }

    #[inline]
    pub fn outgoing(&self) -> Option<(usize, f32)> {
        self.overview.outgoing()
    }

    fn parent(&self, surface: &Surface) -> Option<&'a Surface> {
        let object = surface
            .sub
            .as_ref()
            .map(|sub| &sub.parent)
            .or_else(|| surface.popups.xdg.as_ref().map(|popup| &popup.parent))?;
        self.desktop
            .surfaces
            .iter()
            .find(|candidate| candidate.obj == *object)
    }

    fn layer_tree(&self, mut surface: &'a Surface) -> bool {
        for _ in self.desktop.surfaces {
            let Some(parent) = self.parent(surface) else {
                return surface.layer_shell.role.is_some();
            };

            surface = parent;
        }

        false
    }

    fn placed(
        &self,
        surface: &Surface,
        root: &Surface,
        base: Rect,
        bounds: Rect,
        depth: usize,
    ) -> Option<Rect> {
        if !surface.mapped || depth == 0 {
            return None;
        }

        if surface.id == root.id {
            return Some(base);
        }

        let parent = self.parent(surface)?;
        let content = parent.content_in(self.placed(parent, root, base, bounds, depth - 1)?);

        if let Some(sub) = &surface.sub {
            let buffer = parent.buffer_rect_in(content);
            return Some(sub.placed(buffer, parent.scale, (surface.image.w, surface.image.h)));
        }

        surface
            .popups
            .xdg
            .as_ref()?
            .placed(content, parent.scale, bounds)
    }

    fn place<E>(
        &self,
        surface: &Surface,
        base: Rect,
        mapping: Mapping,
        border: bool,
        draw: &mut impl FnMut(&Surface, Picture<'_>, Visual) -> Result<(), E>,
    ) -> Result<(), E> {
        let Mapping { source, target } = mapping;

        if self.exclude.is_some_and(|exclude| {
            surface
                .exclude_mode(&exclude.rules, self.desktop.surfaces)
                .is_some()
        }) {
            return Ok(());
        }

        let tile = wm_view_model::animation_path::map(base, source, target);

        if !surface.mapped || tile.clip(target).is_empty() {
            return Ok(());
        }

        let opacity = if self.effects {
            surface.material.effects.opacity
        } else {
            100
        };
        let mut picture = Picture::of(surface, base);

        if !border {
            picture.border = None;
            picture.content = base;
            picture.buffer = surface.buffer_rect_in(base);
        }

        if self.effects && surface.material.force_opaque {
            picture.alpha = false;
        }

        picture.outline = picture.outline.preview(source.w, target.w);
        draw(
            surface,
            picture,
            Visual {
                base,
                tile,
                clip: Some(target),
                opacity,
                stretch: false,
            },
        )
    }
}

/// The area a picture is placed from and the area it is shown in.
#[derive(Clone, Copy)]
struct Mapping {
    source: Rect,
    target: Rect,
}

fn fit(source: Rect, target: Rect) -> Rect {
    let (width, height) = (i64::from(source.w), i64::from(source.h));
    let (w, h) = (i64::from(target.w), i64::from(target.h));

    if w * height <= h * width {
        let height = ((w * height + width / 2) / width) as i32;
        return Rect::new(
            target.x,
            target.y + (target.h - height) / 2,
            target.w,
            height,
        );
    }

    let width = ((h * width + height / 2) / height) as i32;

    Rect::new(target.x + (target.w - width) / 2, target.y, width, target.h)
}
