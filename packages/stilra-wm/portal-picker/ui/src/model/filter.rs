use crate::data::Toplevel;

/// Whether a window passes the lowercased filter `needle` (empty matches all).
pub(super) fn matches_filter(toplevel: &Toplevel, needle: &str) -> bool {
    needle.is_empty()
        || toplevel.title.to_lowercase().contains(needle)
        || toplevel.app_id.to_lowercase().contains(needle)
}

use super::{Catalog, Model, Rc, Visibility, WindowOrder};
impl Model {
    /// Protocol updates invalidate the catalog's index. Each read also checks the
    /// filter and requesting app, including edits made outside key handling.
    pub(super) fn order(&self, catalog: &Catalog) -> Rc<[usize]> {
        let mut order = catalog.order.borrow_mut();
        let filter = self.filter.value();
        let app_id = &self.context.app_id;
        if let Some(previous) = order.as_ref()
            && previous.filter == filter
            && previous.app_id == *app_id
        {
            return previous.indices.clone();
        }
        let needle = filter.to_lowercase();
        let mut indices: Vec<_> = catalog
            .toplevels()
            .iter()
            .enumerate()
            .filter_map(|(i, t)| matches_filter(t, &needle).then_some(i))
            .collect();
        indices.sort_unstable_by_key(|&i| {
            let top = &catalog.toplevels()[i];
            (
                top.state == Visibility::OtherWorkspace,
                !app_id.is_empty() && top.app_id == *app_id,
                std::cmp::Reverse(top.focus_serial),
                i,
            )
        });
        let indices: Rc<[usize]> = indices.into();
        *order = Some(WindowOrder {
            filter: filter.into(),
            app_id: app_id.clone(),
            indices: indices.clone(),
        });
        indices
    }
}
