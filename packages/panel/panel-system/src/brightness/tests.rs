use super::*;
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "panel-brightness-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("panel")).unwrap();

        Self(root)
    }

    fn level(&self, raw: u32) {
        fs::write(self.0.join("panel/brightness"), raw.to_string()).unwrap();
    }

    fn light(&self, maximum: u32) -> Backlight {
        fs::write(self.0.join("panel/max_brightness"), maximum.to_string()).unwrap();
        self.level(1);
        discover(&self.0).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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
