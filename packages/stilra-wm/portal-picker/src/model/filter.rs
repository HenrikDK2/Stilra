use crate::data::Toplevel;

/// Whether a window passes the lowercased filter `needle` (empty matches all).
pub(super) fn matches_filter(toplevel: &Toplevel, needle: &str) -> bool {
    needle.is_empty()
        || toplevel.title.to_lowercase().contains(needle)
        || toplevel.app_id.to_lowercase().contains(needle)
}
