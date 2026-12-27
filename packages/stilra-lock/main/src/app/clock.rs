use stilra_time::{LocalTime, TimeZone};

#[test]
fn loads_once_per_minute_even_after_a_backward_adjustment() {
    let mut loads = 0;
    let mut clock = Clock::default();
    for second in [0, 1, 59, 60, 61, 0] {
        let time = clock.at(second, || {
            loads += 1;
            TimeZone::utc()
        });
        assert_eq!(time.second, (second % 60) as u8);
    }
    assert_eq!(loads, 3);
}

/// Keep the system timezone through animation frames and recheck it each minute.
#[derive(Default)]
pub(super) struct Clock(Option<(u64, TimeZone)>);

impl Clock {
    pub(super) fn read(&mut self) -> LocalTime {
        use std::time::{SystemTime, UNIX_EPOCH};
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        stilra_sys::test_only! {
            let seconds = stilra_sys::test_string!("WM_TEST_LOCK_SECONDS")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(seconds);
        }
        self.at(seconds, || {
            TimeZone::load().unwrap_or_else(|_| TimeZone::utc())
        })
    }

    fn at(&mut self, seconds: u64, load: impl FnOnce() -> TimeZone) -> LocalTime {
        let minute = seconds / 60;
        let zone = match &mut self.0 {
            Some((cached, zone)) if *cached == minute => zone,
            slot => &mut slot.insert((minute, load())).1,
        };
        zone.local_time(seconds as i64)
    }
}
