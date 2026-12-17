use stilra_ui_core::widgets::{Banner as Card, BannerColors, BannerLine, Tone};
use stilra_ui_core::{Painter, Scale, Shapes, Text, Theme};
use wm_core::layout::Rect;

pub struct Banner {
    pub rect: Rect,
    pixels: Vec<[u8; 4]>,
    opaque: bool,
    generation: u64,
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Banner {
    /// Unique per built banner; a GPU copy of the pixels is current while it matches.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Premultiplied ARGB texels, rows tightly packed (`rect.w` x `rect.h`).
    pub fn bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }

    pub fn new(w: i32, h: i32, errors: &[String], theme: &Theme) -> Self {
        Self::build(w, h, errors, None, theme)
    }

    pub fn message(w: i32, h: i32, text: &str, theme: &Theme) -> Self {
        Self::build(w, h, &[], Some(text), theme)
    }

    fn build(w: i32, h: i32, errors: &[String], message: Option<&str>, theme: &Theme) -> Self {
        // Fonts load on the first shaped label: nothing here runs without a banner to show.
        Self::build_with(
            Text::new("Inter", "Noto Sans Mono"),
            w,
            h,
            errors,
            message,
            theme,
        )
    }

    fn build_with(
        mut text: Text,
        w: i32,
        h: i32,
        errors: &[String],
        message: Option<&str>,
        theme: &Theme,
    ) -> Self {
        let scale = if w > 2560 { 2 } else { 1 };
        let margin = (8 * scale).min(h / 4);
        let max = ((w * 7 / 10).max(1), (h - 2 * margin).max(1));
        let colors = BannerColors {
            background: theme.banner_background,
            text: theme.banner_text,
            muted: theme.banner_muted,
            accent: theme.banner_accent,
        };

        // A missing font leaves a plain card with placeholder bars; the error stays visible.
        let layout = Card::new(lines(errors, message)).layout(&mut text, Scale::from(scale), max);
        let (bw, bh) = (layout.size().0.max(1), layout.size().1.max(1));

        if layout.glyphless() {
            stilra_log::warn!(
                "config",
                "banner: no font could shape its text; showing a plain card"
            );
        }

        let mut argb = vec![0u32; (bw * bh) as usize];
        let mut shapes = Shapes::default();
        let region = stilra_ui_core::Rect::new(0, 0, bw, bh);
        let mut painter = Painter::in_region(&mut argb, region, 1, &mut shapes);
        layout.paint(&mut painter, &mut text, colors);

        Self {
            rect: Rect::new((w - bw) / 2, margin, bw, bh),
            pixels: argb.into_iter().map(u32::to_le_bytes).collect(),
            opaque: colors.background.alpha == 255,
            generation: GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

/// The banner's lines: a summary (or `message`), then each error trimmed to its file
/// name, source line (problem span marked) and notes. At most eight errors.
fn lines(errors: &[String], message: Option<&str>) -> Vec<BannerLine> {
    const SHOWN: usize = 8;
    let n = errors.len();
    let plural = if n == 1 { "" } else { "s" };
    let summary = message.map_or_else(
        || {
            format!(
                "Config has {n} problem{plural}. Stilra keeps using the last config that \
                 worked until you fix and save it."
            )
        },
        str::to_owned,
    );
    let mut lines = vec![BannerLine::new(summary, Tone::Text)];
    let mut managed = false;

    for error in errors.iter().take(SHOWN) {
        let mut parts = error.lines();
        let header = parts.next().unwrap_or_default();
        let (header, file) = readable_header(header);
        managed |= file == Some(MANAGED);
        lines.push(BannerLine::new(header, Tone::Text));

        if let Some(source) = parts.next() {
            let underline = parts.next().unwrap_or_default();
            let mark = underline.find('^').unwrap_or(0)..underline.len();
            lines.push(BannerLine::source(source, mark));
        }

        lines.extend(parts.map(|line| BannerLine::new(line, Tone::Text)));
    }

    if n > SHOWN {
        lines.push(BannerLine::new(format!("+{} more", n - SHOWN), Tone::Text));
    }

    if managed {
        lines.push(BannerLine::new(
            "config.managed is generated from your Nix settings (programs.stilra.settings): \
             change them there and rebuild.",
            Tone::Text,
        ));
    }

    lines
}

/// File written by the Home Manager module; edits to it are lost on the next rebuild.
const MANAGED: &str = "config.managed";

/// "/path/config:47:1: message" as "config, line 47: message", with the file name.
fn readable_header(header: &str) -> (String, Option<&str>) {
    let Some((location, message)) = header.split_once(": ") else {
        return (header.to_owned(), None);
    };

    let mut fields = location.rsplitn(3, ':');
    let (_column, line, path) = (fields.next(), fields.next(), fields.next());

    match (line.filter(|line| line.parse::<usize>().is_ok()), path) {
        (Some(line), Some(path)) => {
            let file = path.rsplit('/').next().unwrap_or(path);
            (format!("{file}, line {line}: {message}"), Some(file))
        }
        _ => {
            let file = location.rsplit('/').next().unwrap_or(location);
            (format!("{file}: {message}"), Some(file))
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    const ERROR: &str = "/home/u/.config/stilra/config:3:1: This line needs a key\n\
        \x20 this is not a config line @@@\n  ^^^";

    fn stats(banner: &Banner, theme: &Theme) -> (usize, usize) {
        let bg = theme.banner_background.premultiplied_argb().to_le_bytes();
        let texels = banner.bytes().as_chunks::<4>().0;
        let background = texels.iter().filter(|p| **p == bg).count();

        (
            background,
            texels.iter().filter(|p| p[3] != 0 && **p != bg).count(),
        )
    }

    #[stilra_unit::test]
    fn config_error_banner_draws_text_in_the_banner_colors() {
        let theme = Theme::default();
        let banner = Banner::new(1920, 1080, &[ERROR.to_owned()], &theme);
        let (background, ink) = stats(&banner, &theme);

        assert!(banner.is_opaque());
        assert!(
            (300..1400).contains(&banner.rect.w) && banner.rect.h > 40,
            "{:?}",
            banner.rect
        );
        assert!(
            background > 2000 && ink > 400,
            "background {background} ink {ink}"
        );
        println!(
            "BANNER rect={:?} bg={background} ink={ink}",
            (banner.rect.x, banner.rect.y, banner.rect.w, banner.rect.h)
        );
    }

    #[stilra_unit::test]
    fn config_error_banner_stays_visible_without_fonts() {
        let theme = Theme::default();
        let text =
            Text::new("/nonexistent/a.ttf", "/nonexistent/b.ttf").without_fallback_discovery();
        let banner = Banner::build_with(text, 1920, 1080, &[ERROR.to_owned()], None, &theme);
        let (background, _) = stats(&banner, &theme);

        assert!(
            banner.rect.w > 100 && banner.rect.h > 40,
            "{:?}",
            banner.rect
        );
        assert!(background > 2000, "background {background}");
    }

    #[stilra_unit::test]
    fn config_error_banner_survives_tiny_and_many_errors() {
        let theme = Theme::default();
        let many = vec![ERROR.to_owned(); 20];

        for (w, h) in [(1, 1), (40, 30), (800, 100), (3840, 2160)] {
            let banner = Banner::new(w, h, &many, &theme);
            assert!(banner.rect.w >= 1 && banner.rect.h >= 1 && banner.rect.h <= h.max(1));
            assert_eq!(
                banner.bytes().len(),
                (banner.rect.w * banner.rect.h * 4) as usize
            );
        }
    }
}
