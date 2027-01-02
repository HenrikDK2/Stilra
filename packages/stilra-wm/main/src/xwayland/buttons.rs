//! Lives in `wm_input_base`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_base::xwayland::buttons::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use wm_xwayland::Keys;

    #[stilra_unit::test]
    fn forwards_only_non_primary_buttons_unless_none_or_locked() {
        for keys in [Keys::Rules, Keys::All] {
            assert!(!forwards(keys, 272, false) && !forwards(keys, 273, false));
            assert!((274..=279).all(|button| forwards(keys, button, false)));
            assert!(!forwards(keys, 275, true) && !forwards(keys, 280, false));
        }

        assert!((272..=279).all(|button| !forwards(Keys::None, button, false)));
    }
}
