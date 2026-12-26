//! A glyph the configured font lacks resolves on its own: the host is woken, no input needed.

use std::sync::mpsc;
use std::time::Duration;
use stilra_ui::Text;
use stilra_ui::text::Style;

struct FontHome(std::path::PathBuf);

impl Drop for FontHome {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            if std::thread::panicking() {
                eprintln!("failed to remove font test directory: {error}");
            } else {
                panic!("failed to remove font test directory: {error}");
            }
        }
    }
}

#[test]
fn fallback_faces_wake_the_host_without_further_input() {
    use std::{env, fs, process::Command};
    const CHILD: &str = "STILRA_TEST_FALLBACK";
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../font/tests/fixtures");
    if env::var_os(CHILD).is_none() {
        let home = env::temp_dir().join(format!("stilra-font-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let guard = FontHome(home);
        let home = &guard.0;
        let fonts = home.join("fonts");
        fs::create_dir(&fonts).unwrap();
        fs::copy(fixtures.join("NotoSans.ttf"), fonts.join("NotoSans.ttf")).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .env(CHILD, "1")
            .env("HOME", home)
            .env("XDG_DATA_HOME", home)
            .env("XDG_DATA_DIRS", home)
            .env_remove("NIX_PROFILES")
            .env("XDG_CACHE_HOME", home)
            .arg("--nocapture")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let path = fixtures.join("InterSubset.ttf");
    let path = path.to_str().unwrap();
    let mut text = Text::new(path, path);
    let (ready, woken) = mpsc::channel();
    let style = Style::new(14, 400);

    text.set_fonts_ready(move || {
        ready.send(()).expect("host still waiting for font wake");
    });

    let draw = |text: &mut Text| {
        let mut pixels = [0; 32 * 32];
        let mut canvas = stilra_raster::Canvas::new(&mut pixels, 32, 32, 32);
        text.label("\u{1df1e}", style, 20, 1).unwrap().draw_at_mask(
            &mut canvas,
            (0, 0),
            stilra_ui::Rgba::opaque(255, 255, 255),
        );
        pixels
    };
    let before = draw(&mut text);
    assert!(text.fonts_pending());
    assert!(woken.recv_timeout(Duration::from_secs(20)).is_ok());

    // The next paint adopts the faces and the cached label is rebuilt.
    let after = draw(&mut text);
    assert!(after.iter().any(|&pixel| pixel != 0));
    assert!(after != before);
    assert!(after == draw(&mut Text::hermetic()));
    assert!(!text.fonts_pending());
}
