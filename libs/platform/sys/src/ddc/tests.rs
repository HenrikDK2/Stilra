//! Parser and transport against recorded replies.
use super::*;

/// Recorded reply of a monitor at 40 of 100 (checksum computed as the monitor does).
fn reply(value: u16, max: u16) -> Vec<u8> {
    let mut bytes = vec![0x6E, 0x88, 0x02, 0x00, 0x10, 0x00];
    bytes.extend(max.to_be_bytes());
    bytes.extend(value.to_be_bytes());
    bytes.push(bytes.iter().fold(HOST, |sum, byte| sum ^ byte));

    bytes
}

/// Replies handed out one per read; writes are recorded.
struct Script {
    replies: Vec<io::Result<Vec<u8>>>,
    written: Vec<Vec<u8>>,
}

impl Script {
    fn new(replies: Vec<io::Result<Vec<u8>>>) -> Self {
        Self {
            replies,
            written: Vec::new(),
        }
    }
}

impl Bus for Script {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.written.push(bytes.to_vec());
        Ok(())
    }

    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let next = if self.replies.is_empty() {
            Ok(Vec::new())
        } else {
            self.replies.remove(0)
        }?;
        into[..next.len()].copy_from_slice(&next);

        Ok(next.len())
    }
}

fn read(replies: Vec<io::Result<Vec<u8>>>) -> (Result<Brightness, String>, Vec<Vec<u8>>) {
    let mut bus = Script::new(replies);
    let result = read_brightness(&mut bus, Duration::ZERO);

    (result, bus.written)
}

#[test]
fn request_is_the_ddcutil_get_brightness_message() {
    assert_eq!(GET_BRIGHTNESS, [0x51, 0x82, 0x01, 0x10, 0xAC]);
    assert_eq!(GET_BRIGHTNESS.iter().fold(0x6E, |sum, b| sum ^ b), 0);
}

#[test]
fn good_reply_gives_value_and_maximum() {
    let (result, written) = read(vec![Ok(reply(40, 100))]);

    assert_eq!(
        result,
        Ok(Brightness {
            value: 40,
            max: 100
        })
    );
    assert_eq!(written, vec![GET_BRIGHTNESS.to_vec()]);
}

#[test]
fn short_reply_is_retried_then_reported() {
    let short = reply(40, 100)[..7].to_vec();
    let (result, written) = read(vec![Ok(short.clone()), Ok(short.clone()), Ok(short)]);

    assert_eq!(result, Err("short reply".into()));
    assert_eq!(written.len(), ATTEMPTS);
}

#[test]
fn bad_checksum_is_rejected_without_retry() {
    let mut bad = reply(40, 100);
    bad[10] ^= 0xFF;
    let (result, written) = read(vec![Ok(bad)]);

    assert_eq!(result, Err("bad checksum".into()));
    assert_eq!(written.len(), 1);
}

#[test]
fn null_message_is_retried_and_a_later_reply_wins() {
    let null = vec![0x6E, 0x80, 0xBE];
    assert_eq!(parse_reply(&null), Err(ReplyError::Null));

    let (result, written) = read(vec![Ok(null), Ok(reply(7, 255))]);

    assert_eq!(result, Ok(Brightness { value: 7, max: 255 }));
    assert_eq!(written.len(), 2);
}

#[test]
fn io_error_and_empty_reads_are_reasons_not_panics() {
    let (result, _) = read(vec![Err(io::ErrorKind::TimedOut.into())]);
    assert!(result.is_err_and(|error| error.starts_with("read:")));

    let (result, _) = read(vec![]);
    assert_eq!(result, Err("null message".into()));
}

#[test]
fn malformed_fields_are_rejected() {
    let with = |at: usize, byte: u8| {
        let mut bytes = reply(40, 100);
        bytes[at] = byte;
        let last = bytes.len() - 1;
        bytes[last] = bytes[..last].iter().fold(HOST, |sum, b| sum ^ b);

        parse_reply(&bytes)
    };

    assert_eq!(with(1, 0x87), Err(ReplyError::Length));
    assert_eq!(with(2, 0x03), Err(ReplyError::Opcode));
    assert_eq!(with(3, 0x01), Err(ReplyError::Unsupported));
    assert_eq!(with(4, 0x12), Err(ReplyError::Code));
    assert_eq!(parse_reply(&reply(101, 100)), Err(ReplyError::Max));
    assert_eq!(parse_reply(&reply(0, 0)), Err(ReplyError::Max));
    assert_eq!(with(0, 0x6F), Err(ReplyError::Length));
}

#[test]
fn a_hung_job_times_out_without_blocking_longer() {
    let start = std::time::Instant::now();
    let result = with_timeout::<u8>(Duration::from_millis(50), || {
        thread::sleep(Duration::from_secs(5));
        Ok(1)
    });

    assert_eq!(result, Err("timeout".into()));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(with_timeout(Duration::from_secs(2), || Ok(3)), Ok(3));
}

#[test]
fn adapter_comes_from_the_ddc_link_or_its_dp_aux_child() {
    let root = std::env::temp_dir().join(format!("stilra-ddc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let devices = root.join("devices");
    let drm = root.join("drm");
    std::fs::create_dir_all(devices.join("i2c-6")).unwrap();
    std::fs::create_dir_all(devices.join("aux/i2c-9")).unwrap();
    std::fs::create_dir_all(drm.join("card1-HDMI-A-1")).unwrap();
    std::fs::create_dir_all(drm.join("card1-DP-1")).unwrap();
    std::os::unix::fs::symlink(devices.join("i2c-6"), drm.join("card1-HDMI-A-1/ddc")).unwrap();
    std::os::unix::fs::symlink(devices.join("aux"), drm.join("card1-DP-1/ddc")).unwrap();

    assert_eq!(adapter_node(&drm, "HDMI-A-1"), Ok("/dev/i2c-6".into()));
    assert_eq!(adapter_node(&drm, "DP-1"), Ok("/dev/i2c-9".into()));
    assert!(adapter_node(&drm, "DP-2").is_err_and(|e| e.contains("no DRM connector")));
    let _ = std::fs::remove_dir_all(&root);
}
