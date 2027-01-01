//! The declaration of [`PlanesSceneState`].

use super::*;

/// Planes scene behaviour of the compositor.
pub(crate) trait PlanesSceneState {
    fn plane_cursor(&self) -> Cursor;
    fn plane_layer(
        &self,
        surface: &Surface,
        bounds: Rect,
        reaches: impl Fn(&Self, &Surface) -> bool,
    ) -> Layer;
    /// Replans the output's planes from the current scene; traces each new plan.
    fn plan_planes(&mut self, reaches: impl Fn(&Self, &Surface) -> bool);
    /// A new cursor image can move the cursor between its plane and composition:
    /// damage one pixel so the next frame replans (a no-op without the planner).
    fn cursor_image_changed(&mut self);
    /// False when the plane planner runs and keeps surface `id` off the primary plane.
    fn primary_allows(&self, id: u32) -> bool;
}
