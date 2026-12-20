use super::*;
use std::fs;

struct Fixture(stilra_os::file_tree::Stage);

impl Fixture {
    fn new() -> Self {
        let stage =
            stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".panel-brightness-")
                .unwrap();
        fs::create_dir(stage.path().join("panel")).unwrap();

        Self(stage)
    }

    fn root(&self) -> &std::path::Path {
        self.0.path()
    }

    fn level(&self, raw: u32) {
        fs::write(self.root().join("panel/brightness"), raw.to_string()).unwrap();
    }

    fn light(&self, maximum: u32) -> Backlight {
        fs::write(
            self.root().join("panel/max_brightness"),
            maximum.to_string(),
        )
        .unwrap();
        self.level(1);
        discover(self.root()).unwrap()
    }
}

#[test]
fn hardware_steps_advance_on_coarse_devices_and_wait_for_readback() {
    let fixture = Fixture::new();

    for maximum in [7, 10, 15, 20] {
        let mut light = fixture.light(maximum);
        let mut current = 1;

        for direction in [5, -5] {
            let limit = if direction > 0 { maximum } else { 0 };

            while current != limit {
                let observed = light.percent_ceil();
                let raw = stepped_level(&mut light, direction).unwrap();
                assert_eq!(light.percent_ceil(), observed, "wait for acknowledgment");
                assert!(raw <= maximum);
                assert!(if direction > 0 {
                    raw > current
                } else {
                    raw < current
                });
                fixture.level(raw);
                light.refresh().unwrap();
                current = raw;
            }

            assert_eq!(stepped_level(&mut light, direction).unwrap(), limit);
        }
    }
}

#[test]
fn an_unsent_step_does_not_change_the_next_request_or_absolute_slider() {
    let fixture = Fixture::new();
    let mut light = fixture.light(7);

    assert_eq!(light.percent_ceil(), 15);
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 2);
    // No acknowledgment or device write follows this request.
    assert_eq!(light.percent_ceil(), 15);
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 2);
    assert_eq!(stepped_level(&mut light, -5).unwrap(), 0);
    assert_eq!(light.raw_for_percent(20), 1);
}

#[test]
fn panel_and_osd_use_the_same_provider_but_different_readings() {
    let fixture = Fixture::new();
    fixture.light(10);
    let alternate = fixture.root().join("a");
    fs::create_dir(&alternate).unwrap();
    for (name, raw) in [
        ("actual_brightness", "4"),
        ("brightness", "6"),
        ("max_brightness", "10"),
    ] {
        fs::write(alternate.join(name), raw).unwrap();
    }
    let osd = Backlight::builder()
        .requested_level()
        .discover(fixture.root())
        .unwrap();
    let panel = discover(fixture.root()).unwrap();
    assert_eq!(panel.name(), osd.name());
    assert_eq!((panel.percent(), osd.percent()), (40, 60));
}

#[test]
fn steps_accumulate_from_submitted_levels_without_changing_the_observed_value() {
    let fixture = Fixture::new();
    let mut light = fixture.light(7);
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 2);
    light.submitted(2);
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 3);
    light.submitted(3);
    fixture.level(2);
    light.refresh().unwrap();
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 4);
    assert_eq!(light.percent_ceil(), 29);
    light.reconciled();
    assert_eq!(stepped_level(&mut light, 5).unwrap(), 3);
}
