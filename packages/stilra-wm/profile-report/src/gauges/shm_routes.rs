//! The `shm_routes` section of a recording. The counts live in `wm-profile-report-api`, so
//! the import path records them without loading the frame reporter.
use std::io::{self, Write};
pub use wm_profile_report_api::shm_routes::{Key, record, reset, rows};

pub fn write(out: &mut impl Write, rows: &[(Key, u64)]) -> io::Result<()> {
    out.write_all(br#""shm_routes":["#)?;

    for (index, (key, count)) in rows.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            r#"{{"step":"{}","errno":{},"count":{count},"width":{},"height":{},"bytes":{},"format":"{}","driver":"#,
            key.step, key.errno, key.width, key.height, key.bytes, key.format
        )?;
        stilra_trace::profile::json_string(out, &key.driver)?;
        out.write_all(b"}")?;
    }

    out.write_all(b"]")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn key(step: &'static str, errno: u16) -> Key {
        Key {
            step,
            errno,
            width: 800,
            height: 600,
            bytes: 1 << 21,
            format: "xrgb8888",
            driver: "radv".into(),
        }
    }

    #[test]
    fn failures_count_per_step_and_errno() {
        record(key("allocate", 12));
        record(key("allocate", 12));
        record(key("bind", 22));

        let rows = rows();
        let count = |step, errno| {
            rows.iter()
                .find(|(k, _)| k.step == step && k.errno == errno)
                .map(|(_, n)| *n)
        };

        assert_eq!(count("allocate", 12), Some(2));
        assert_eq!(count("bind", 22), Some(1));
        reset();
        assert!(super::rows().is_empty());
    }

    #[test]
    fn rows_name_size_format_and_driver() {
        let mut out = Vec::new();
        write(&mut out, &[(key("allocate", 12), 2)]).unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                r#""shm_routes":[{"step":"allocate","errno":12,"count":2,"width":800,"#,
                r#""height":600,"bytes":2097152,"format":"xrgb8888","driver":"radv"}]"#
            )
        );
    }
}
