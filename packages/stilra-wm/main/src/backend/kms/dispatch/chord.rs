/// The hardcoded exit chords (Ctrl+Alt+Backspace, Mod+Shift+E). A locked session never exits
/// without authentication; VT switching stays available.
pub(super) fn exit_chord(
    locked: bool,
    down: bool,
    code: u16,
    ctrl_alt: bool,
    mod_shift: bool,
) -> bool {
    !locked && down && ((ctrl_alt && code == 14) || (code == 18 && mod_shift))
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::exit_chord;

    #[stilra_unit::test]
    fn locked_session_ignores_exit_chords() {
        assert!(exit_chord(false, true, 14, true, false));
        assert!(exit_chord(false, true, 18, false, true));
        assert!(!exit_chord(true, true, 14, true, false));
        assert!(!exit_chord(true, true, 18, false, true));
        assert!(!exit_chord(false, false, 14, true, false));
    }
}
