//! The black reveal and the wait for the wallpaper. The frame by frame tests are
//! beside the KMS gate, in `backend/kms/draw/steps/tests.rs`.
use stilra_journey::testing::PassHarness;
use wm::internals::output::output_size::display_replaced;
use wm_core::{config::Animations as Settings, layout::Rect};
use wm_render::animation::login::AnimationLoginState as _;
use wm_render::animation::login::report::LoginReportState as _;
use wm_render::animation::session::AnimationSessionState as _;
use wm_state::State;
use wm_window::outputs::add_outputs;

fn state() -> State {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.anim.settings = Settings::default();
    state.clock.presentation = true;
    state
}

/// A wallpaper surface covering `rect`, mapped. Returns its id.
fn map_wallpaper(scene: &mut stilra_journey::testing::scene::Scene, id: u32, rect: Rect) -> u32 {
    let index = scene.surface(0, id);
    let surface = &mut scene.state.surfaces[index];
    surface.layer_shell.namespace = "wallpaper".into();
    surface.order.layer = -2;
    surface.mapped = true;
    surface.rect = Some(rect);
    surface.id
}

#[stilra_unit::test]
fn only_outputs_with_content_skip_the_black_reveal() {
    let mut state = state();
    state.begin_login(&[]);
    state.reveal_login();
    assert!(
        state.render.anim.scene_overlay(),
        "no content keeps the fade"
    );
    let mut state = self::state();
    let id = state.outputs[0].id;
    state.begin_login(&[id + 1]);
    state.reveal_login();
    let canvas = state.outputs[0].canvas;
    assert_eq!(
        state.render.anim.session_shades(canvas).next(),
        Some((canvas, stilra_color::Rgba::opaque(0, 0, 0))),
        "another output's content does not skip this one"
    );
    let mut state = self::state();
    state.begin_login(&[id]);
    state.reveal_login();
    assert!(!state.render.anim.scene_overlay());
}

#[stilra_unit::test]
fn the_first_present_waits_at_most_the_hold_for_a_wallpaper() {
    let mut state = state();
    assert_eq!(state.login_hold(0), None, "no content, no wait");
    let id = state.outputs[0].id;
    state.begin_login(&[id]);
    let until = state.render.anim.login.until.unwrap();
    let start = until - wm_render::animation::login::HOLD_NS;
    assert_eq!(state.login_hold(start), Some(until));
    assert_eq!(state.login_hold(until), None);
    assert_eq!(state.login_hold(start), None, "a passed hold never returns");
}

#[stilra_unit::test]
fn the_wait_ends_as_soon_as_the_wallpaper_is_there() {
    let mut scene = stilra_journey::testing::scene::Scene::new(1);
    let id = scene.state.outputs[0].id;
    let canvas = scene.state.outputs[0].canvas;
    scene.state.begin_login(&[id]);
    let start = scene.state.render.anim.login.until.unwrap() - wm_render::animation::login::HOLD_NS;
    assert!(scene.state.login_hold(start).is_some(), "not there yet");
    map_wallpaper(&mut scene, 4, canvas);
    assert_eq!(scene.state.login_hold(start + 1), None);
}

const MS: u64 = 1_000_000;

/// A desktop revealing itself over the outputs whose indices are in `copied`,
/// told at `start` nanoseconds.
struct Login {
    scene: stilra_journey::testing::scene::Scene,
    start: u64,
}

impl Login {
    fn new(wallpaper: bool, outputs: usize, copied: &[usize]) -> Self {
        let mut scene = stilra_journey::testing::scene::Scene::new(1);
        let state = &mut scene.state;
        add_outputs(state, outputs - 1);
        // A change of size lays the outputs out beside each other.
        display_replaced(state, 1, (640, 480), 60_000);
        state.render.anim.settings = Settings::default();
        state.clock.presentation = true;

        if wallpaper {
            // No such program in a test: only the wish for it is kept.
            state
                .session
                .programs
                .wallpaper(Some(Vec::new()), None)
                .expect("wish for a wallpaper");
        }

        let copied: Vec<_> = copied.iter().map(|&at| state.outputs[at].id).collect();
        state.begin_login(&copied);
        state.reveal_login();
        let start = state.render.anim.login.report.started.unwrap();

        Self { scene, start }
    }

    /// One wakeup: the login gate, then a committed frame of each output.
    fn frame(&mut self, ms: u64) {
        let state = &mut self.scene.state;
        let now = self.start + ms * MS;

        if state.login_hold(now).is_some() {
            return;
        }

        let outputs: Vec<_> = state.outputs.iter().map(|output| output.id).collect();

        for output in outputs {
            state.login_frame_composed(output, now);
        }
    }

    /// The wallpaper of `output` gets its first buffer at `ms`.
    fn wallpaper(&mut self, output: usize, ms: u64) {
        let canvas = self.scene.state.outputs[output].canvas;
        let id = map_wallpaper(&mut self.scene, 4 + output as u32, canvas);
        let now = self.start + ms * MS;
        self.scene.state.login_layer_mapped(id, now);
    }

    /// How many lines warn, and all lines as text.
    fn told(&self) -> (usize, String) {
        let notes = self.scene.state.login_notes();
        let warnings = notes.iter().filter(|note| note.warns()).count();

        (warnings, format!("{notes:?}"))
    }
}

#[stilra_unit::test]
fn a_login_with_its_wallpaper_in_time_does_not_warn() {
    let mut login = Login::new(true, 1, &[0]);
    login.frame(0);
    login.wallpaper(0, 60);
    login.frame(80);
    login.frame(96);

    assert_eq!(
        login.told(),
        (
            0,
            "[FirstFrame { output: 1, wallpaper: true, waited_ms: 80, wait: Wallpaper, \
             black: false, kept_picture: true, map_after_commit_ms: Some(-20) }]"
                .into()
        )
    );
}

#[stilra_unit::test]
fn a_login_without_a_wallpaper_configured_does_not_warn() {
    for copied in [&[0][..], &[]] {
        let mut login = Login::new(false, 1, copied);
        login.frame(600);
        login.scene.state.render.anim.session.clear();
        login.frame(900);
        assert_eq!(login.told().0, 0, "{}", login.told().1);
    }
}

#[stilra_unit::test]
fn a_late_wallpaper_warns_once_and_tells_how_long_it_was_plain() {
    let mut login = Login::new(true, 1, &[0]);
    login.frame(499);
    assert_eq!(login.told().1, "[]", "still held");
    login.frame(500);
    login.frame(600);
    login.wallpaper(0, 700);
    login.frame(720);
    login.frame(900);

    assert_eq!(
        login.told(),
        (
            1,
            "[FirstFrame { output: 1, wallpaper: false, waited_ms: 500, wait: TimedOut, \
             black: false, kept_picture: true, map_after_commit_ms: None }, \
             PlainBackground { output: 1, waited_ms: 500 }, WallpaperReplacedPlain { output: 1, \
             plain_ms: 220, map_after_commit_ms: Some(200) }]"
                .into()
        )
    );
}

#[stilra_unit::test]
fn a_missing_wallpaper_warns_once_and_is_given_up() {
    let mut login = Login::new(true, 1, &[0]);

    for ms in [500, 600, 30_000, 60_500, 61_000] {
        login.frame(ms);
    }

    let (warnings, lines) = login.told();
    assert_eq!(warnings, 1, "{lines}");
    assert!(
        lines.ends_with(
            "PlainBackground { output: 1, waited_ms: 500 }, \
             WallpaperMissing { output: 1, plain_ms: 60000 }]"
        ),
        "{lines}"
    );
}

/// Without a copied picture the desktop fades in from black, which is meant.
#[stilra_unit::test]
fn the_black_fade_does_not_warn_but_a_plain_frame_after_it_does() {
    let mut login = Login::new(true, 1, &[]);
    login.frame(10);
    login.frame(200);
    assert_eq!(login.told().0, 0, "{}", login.told().1);
    assert!(login.told().1.contains("wait: NotWaited, black: true"));

    login.scene.state.render.anim.session.clear();
    login.frame(320);
    assert_eq!(login.told().0, 1, "{}", login.told().1);
}

#[stilra_unit::test]
fn each_output_is_told_on_its_own() {
    let mut login = Login::new(true, 2, &[0]);
    let [one, two] = [0, 1].map(|at| login.scene.state.outputs[at].canvas);
    assert!(one.clip(two).is_empty(), "beside each other");
    // The second one had no copy, so it fades in from black.
    login.scene.state.render.anim.session.clear();
    login.wallpaper(0, 40);
    login.frame(80);
    login.frame(96);
    let (warnings, lines) = login.told();
    assert_eq!(warnings, 1, "{lines}");
    assert!(lines.contains("FirstFrame { output: 1, wallpaper: true"));
    assert!(lines.contains("PlainBackground { output: 2, waited_ms: 80 }"));

    login.wallpaper(1, 190);
    login.frame(200);
    let (warnings, lines) = login.told();
    assert_eq!(warnings, 1, "{lines}");
    assert!(lines.contains("kept_picture: false, map_after_commit_ms: None"));
    assert!(lines.ends_with(
        "WallpaperReplacedPlain { output: 2, plain_ms: 120, map_after_commit_ms: Some(110) }]"
    ));
}

/// The hook the commit path calls for a new layer surface keeps the map time.
#[stilra_unit::test]
fn a_mapped_wallpaper_is_timed_by_the_map_hook() {
    let mut login = Login::new(true, 1, &[0]);
    let canvas = login.scene.state.outputs[0].canvas;
    let id = map_wallpaper(&mut login.scene, 4, canvas);
    login.scene.state.fade_panel_on_map(id);
    login.frame(80);

    let lines = login.told().1;
    assert!(lines.contains("map_after_commit_ms: Some("), "{lines}");
}

#[stilra_unit::test]
fn a_wallpaper_that_arrives_during_the_black_fade_is_timed() {
    let mut login = Login::new(true, 1, &[]);
    login.frame(10);
    login.wallpaper(0, 90);
    login.frame(100);
    login.frame(120);

    assert_eq!(
        login.told(),
        (
            0,
            "[FirstFrame { output: 1, wallpaper: false, waited_ms: 10, wait: NotWaited, \
             black: true, kept_picture: false, map_after_commit_ms: None }, \
             WallpaperAfterBlack { output: 1, map_after_commit_ms: Some(80) }]"
                .into()
        )
    );
}

/// A monitor plugged in long after the sign-in is no part of it.
#[stilra_unit::test]
fn a_frame_long_after_the_start_is_not_told() {
    let mut login = Login::new(true, 1, &[]);
    login.frame(10_001);
    assert_eq!(login.told().1, "[]");
}
