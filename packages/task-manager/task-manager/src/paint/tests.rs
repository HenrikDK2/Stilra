use super::*;
use crate::{DEFAULT_SIZE, Size};

#[test]
fn action_labels_fit_including_physical_glyph_margins() {
    let full = Layout::new(DEFAULT_SIZE);
    let compact = Layout::new(Size::new(480, 380));
    let labels = [
        ("Pause", full.pause, compact.pause),
        ("Resume", full.pause, compact.pause),
        ("Details", full.details, compact.details),
        ("End process", full.end, compact.end),
    ];
    let mut text = Text::new("Inter", "Noto Sans Mono");
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        for (label, area, small) in labels {
            let (icon, caption, style) = action_content(&mut text, scale, area, label);
            assert_eq!(caption.x - icon.right(), 8);
            assert!(caption.right() <= area.right());
            assert_eq!(
                text.line_end(label, style, caption, scale),
                label.len(),
                "{label} at {scale:?}"
            );
            let (icon, caption, _) = action_content(&mut text, scale, small, label);
            assert_eq!(icon, small);
            assert!(caption.is_empty());
        }
    }
}
