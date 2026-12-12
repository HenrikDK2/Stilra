//! Mixed notification and media labels use the configured text face and color emoji.
use stilra_raster::Canvas;
use stilra_ui::{Rect, Rgba, Scale, Text, text::Style};

const TITLE: Style = Style::new(16, 600);

fn pixels(text: &mut Text, title: &str, scale: Scale, alpha: u8) -> Vec<u32> {
    let area = Rect::new(0, 0, 300, 24);
    let bounds = area.scaled(scale);
    let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
    let mut canvas = Canvas::new(
        &mut pixels,
        bounds.width as u32,
        bounds.height as u32,
        bounds.width as usize,
    );
    let label = text.ellipsized(title, TITLE, area, scale).expect("title");
    assert!(label.width() <= bounds.width);
    assert!(!label.ink_bounds().is_empty());
    label.draw(&mut canvas, area, Rgba::new(255, 255, 255, alpha), scale);
    pixels
}

fn has_color(pixels: &[u32]) -> bool {
    pixels.iter().any(|pixel| {
        let [_, red, green, blue] = pixel.to_be_bytes();
        red != green || blue != green
    })
}

#[test]
fn media_and_notification_labels_keep_text_and_shape_color_sequences() {
    if std::env::var_os("JOURNEY_FONTS").is_none()
        && !std::path::Path::new("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf").is_file()
        && stilra_font::FontIndex::discover()
            .resolve("Noto Color Emoji", "Regular")
            .is_none()
    {
        eprintln!("no system Noto Color Emoji");
        return;
    }

    let mut text = Text::new("Noto Sans", "Noto Sans Mono");
    let plain = pixels(&mut text, "LIVE 123 # * ©", Scale::ONE, 255);
    let bytes = text.font_bytes();
    assert!(!has_color(&plain));

    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let title = pixels(&mut text, "LIVE 🚨 ALERT 🔴 NEWS", scale, 160);
        assert!(has_color(&title), "missing color in media title");
        assert!(title.iter().all(|pixel| pixel >> 24 <= 160));
        for emoji in ["🚨", "❤️", "👍🏽", "👩‍💻", "🇨🇦", "1️⃣"] {
            let drawn = pixels(&mut text, emoji, scale, 255);
            assert!(has_color(&drawn), "missing {emoji}");
            let width = text.measure(emoji, TITLE);
            assert!((14..=22).contains(&width), "advance {width} for {emoji}");
            let row = Rect::new(0, 0, width + 2, 24);
            let body = format!("{emoji}message");
            assert_eq!(text.line_end(&body, TITLE, row, 1), emoji.len());
            assert_eq!(text.wrap(&body, TITLE, width, 8)[0], emoji);
            let short = text.ellipsized(&body, TITLE, row, 1).unwrap();
            assert!(short.width() <= row.width, "clipped emoji in {body}");
        }
    }

    assert_eq!(pixels(&mut text, "LIVE 123 # * ©", Scale::ONE, 255), plain);
    assert_eq!(text.measure("©︎", TITLE), text.measure("©", TITLE));
    assert_ne!(
        pixels(&mut text, "👍", Scale::ONE, 255),
        pixels(&mut text, "👍🏽", Scale::ONE, 255)
    );
    let mut clipped = vec![0; 24 * 24];
    let mut canvas = Canvas::new(&mut clipped, 24, 24, 24);
    canvas.set_clip(stilra_raster::Rect::new(0, 0, 12, 24));
    text.draw(&mut canvas, "🚨", TITLE, (0, 0), Rgba::BLACK);
    assert!(has_color(&clipped));
    assert!(
        clipped
            .chunks(24)
            .all(|row| row[12..].iter().all(|&pixel| pixel == 0))
    );
    eprintln!(
        "emoji font bytes {}, glyph cache bytes {}",
        text.font_bytes() - bytes,
        text.glyph_bytes()
    );
    assert!(text.font_bytes() - bytes < 1024 * 1024);
    assert!(text.glyph_bytes() < 1024 * 1024);
}

#[test]
fn notification_card_paints_title_and_body_emoji_after_font_wakeup() {
    use stilra_ui::{
        Shapes, Theme, Widgets,
        widgets::{NoticeBody, NotificationCard},
    };

    let index = stilra_font::FontIndex::discover();
    let Some(path) = index
        .resolve("Noto Sans", "Regular")
        .or_else(|| index.resolve("Inter", "Regular"))
    else {
        return;
    };
    if index.resolve("Noto Color Emoji", "Regular").is_none() {
        return;
    }
    let path = path.to_string_lossy();
    let mut text = Text::new(&path, &path);
    let (wake, ready) = std::sync::mpsc::channel();
    text.set_fonts_ready(move || {
        let _ = wake.send(());
    });
    let _ = text.measure("🔴", TITLE);
    ready
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("emoji fallback");
    let theme = Theme {
        text1: Rgba::BLACK,
        text2: Rgba::BLACK,
        ..Theme::default()
    };
    let mut pixels = vec![0; 320 * 60];
    let mut shapes = Shapes::default();
    let area = Rect::new(0, 0, 320, 60);
    Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, Scale::ONE, |brush| {
        NotificationCard::new(area, area)
            .bare()
            .title(&["LIVE 🚨 ALERT".to_owned()])
            .body(NoticeBody {
                text: "Hello ❤️",
                spans: &[],
                lines: &["Hello ❤️".to_owned()],
            })
            .paint(brush);
    });
    let (title, body) = pixels.split_at(320 * 24);
    assert!(has_color(title));
    assert!(has_color(body));
    assert!(!text.fonts_pending());
}
