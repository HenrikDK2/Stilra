use super::*;
use stilra_test::Sandbox;

struct Reading;

impl Card for Reading {
    fn caption(&self) -> String {
        String::new()
    }
}

/// The user's config is found through the environment, so each case runs in a child process.
#[test]
fn the_feedback_card_fades_at_the_users_motion_setting() {
    const NAME: &str = "timed_overlay::tests::the_feedback_card_fades_at_the_users_motion_setting";
    const EXPECTED: &str = "STILRA_FADE_TEST_NS";

    if let Ok(expected) = std::env::var(EXPECTED) {
        let popup = Popup::<Reading>::new(Duration::from_secs(1), true);
        assert_eq!(popup.fade_ns.to_string(), expected);
        assert!(popup.centered);
        return;
    }

    for (index, (config, expected)) in [
        ("animations = off\n", "0"),
        ("animations {\n speed = 2\n}\n", "110000000"),
        ("", "220000000"),
    ]
    .into_iter()
    .enumerate()
    {
        let sandbox = Sandbox::new(&format!("overlay-fade-{index}"));
        std::fs::write(sandbox.create_dir("config/stilra").join("config"), config).unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        sandbox.apply_xdg(command.env_clear());
        let status = command
            .args(["--exact", NAME])
            .env(EXPECTED, expected)
            .status()
            .unwrap();
        assert!(status.success(), "{config}");
    }
}
