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

#[test]
fn card_readings_keep_their_units_at_intermediate_widths() {
    let mut text = Text::new("Inter", "Noto Sans Mono");
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        for (width, size, value, unit) in [
            (72, 14, "999.4", "MB/s"),
            (72, 14, "128.0", "GB"),
            (126, 22, "100%", "15.99 GB VRAM"),
            (144, 26, "62%", "5.46 GB VRAM"),
            (169, 26, "100%", "15.99 GB VRAM"),
        ] {
            let line = Rect::new(13, 0, width, 28);
            let (style, suffix, area) =
                readings::reading_styles(&mut text, scale, line, value, unit, size);
            assert!(!area.is_empty(), "{width} {unit} at {scale:?}");
            assert_eq!(text.line_end(unit, suffix, area, scale), unit.len());
            assert_eq!(
                text.line_end(value, style, inset(line, 0, line.right() - area.x), scale),
                value.len()
            );
        }
    }
}
