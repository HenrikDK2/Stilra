use super::*;

impl Surface {
    fn placement<'a>(&self, apps: &'a [wm_core::config::App]) -> Option<&'a wm_core::config::App> {
        self.app_id
            .as_deref()
            .and_then(|id| wm_core::config::App::placement(apps, id))
    }

    pub(super) fn starts_floating(&self, apps: &[wm_core::config::App], model: &Desktop) -> bool {
        let target = self
            .placement(apps)
            .and_then(|rule| rule.workspace)
            .unwrap_or(model.active_workspace());
        if model.floating_mode(target) {
            return true;
        }

        self.initial_float.unwrap_or(
            self.limits.starts_floating(
                self.parent_id.is_some(),
                self.app_id
                    .as_deref()
                    .is_some_and(|id| wm_core::config::App::floats(apps, id)),
            ),
        )
    }

    pub fn map_window(
        &mut self,
        model: &mut Desktop,
        apps: &[wm_core::config::App],
        bounds: Rect,
        trace: &mut Trace,
    ) {
        let center = self
            .parent_id
            .and_then(|id| model.rect(id))
            .unwrap_or(bounds);
        let rule = self.placement(apps);
        let geometry = self.starts_floating(apps, model).then(|| {
            self.limits.centered(
                (center.x + center.w / 2, center.y + center.h / 2),
                (self.image_w, self.image_h),
            )
        });
        model.insert_with_geometry(self.id, rule, geometry);
        self.apply_initial_fullscreen(model);

        if geometry.is_some() {
            self.prefer_size = false;
            self.ever_floated = true;
            trace.push(Event::Float(self.id, true));
        }
    }
}
