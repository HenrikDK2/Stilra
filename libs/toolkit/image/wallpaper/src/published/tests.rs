use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use stilra_test::Sandbox;

fn image(width: usize, height: usize, color: u32) -> Image {
    Image {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| color ^ (i as u32 & 0xff))
            .collect(),
    }
}

fn me() -> u32 {
    peercred::effective_uid()
}

/// Publish `image` through a socket pair into `directory`.
fn exchange(directory: &Path, output: &str, image: &Image) -> io::Result<()> {
    let (client, service) = UnixStream::pair()?;
    let directory = directory.to_owned();
    let stored = std::thread::spawn(move || receive(&service, &directory));
    let (output, image) = (output.to_owned(), image.clone());
    let sent = std::thread::spawn(move || send(client, &output, &image));

    stored.join().unwrap()?;
    sent.join().unwrap()
}

/// `publish` over an already connected stream.
fn send(mut stream: UnixStream, output: &str, image: &Image) -> io::Result<()> {
    let mut message = vec![output.len() as u8];
    message.extend_from_slice(output.as_bytes());
    message.extend_from_slice(&encode(image)?);
    stream.write_all(&message)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;

    (answer == *b"A")
        .then_some(())
        .ok_or_else(|| invalid("refused"))
}

/// Feed raw bytes to the service, as a hostile client would.
fn raw(directory: &Path, bytes: Vec<u8>) -> io::Result<()> {
    let (mut client, service) = UnixStream::pair()?;
    let writer = std::thread::spawn(move || {
        let _ = client.write_all(&bytes);
        let _ = client.shutdown(std::net::Shutdown::Write);
    });
    let result = receive(&service, directory);
    drop(service);
    writer.join().unwrap();

    result
}

fn message(name: &str, frame: &[u8]) -> Vec<u8> {
    let mut bytes = vec![name.len() as u8];
    bytes.extend_from_slice(name.as_bytes());
    bytes.extend_from_slice(frame);

    bytes
}

#[test]
fn a_published_frame_reads_back_exactly_and_replaces_the_last() {
    let sandbox = Sandbox::new("published-roundtrip");
    let directory = sandbox.join("backdrops");
    let first = image(64, 48, 0xff10_2030);
    exchange(&directory, "DP-1", &first).unwrap();
    let path = directory.join(me().to_string()).join("DP-1");
    assert_eq!(read(&path).unwrap().pixels, first.pixels);
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        fs::metadata(path.parent().unwrap()).unwrap().mode() & 0o777,
        0o700
    );

    let second = image(32, 20, 0xff40_5060);
    exchange(&directory, "DP-1", &second).unwrap();
    let frames = read_account(&directory, me());
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].0, "DP-1");
    assert_eq!(frames[0].1.pixels, second.pixels);
    assert_eq!((frames[0].1.width, frames[0].1.height), (32, 20));
}

/// Named risk: a client publishing for another account. The message carries no account; the
/// service files every frame under the peer's own uid.
#[test]
fn the_account_comes_from_peer_credentials_only() {
    let sandbox = Sandbox::new("published-peer");
    let directory = sandbox.join("backdrops");
    exchange(&directory, "1000", &image(4, 4, 0xff00_0000)).unwrap();

    assert!(read_account(&directory, me().wrapping_add(1)).is_empty());
    assert_eq!(read_account(&directory, me())[0].0, "1000");
    let other = me().wrapping_add(1).to_string();
    assert!(!directory.join(other).exists());
}

/// Named risk: oversized, truncated, malformed or translucent frames reaching the greeter.
#[test]
fn hostile_frames_are_refused_and_leave_the_last_frame() {
    let sandbox = Sandbox::new("published-hostile");
    let directory = sandbox.join("backdrops");
    let good = image(8, 8, 0xff11_2233);
    exchange(&directory, "eDP-1", &good).unwrap();
    let valid = encode(&good).unwrap();

    let mut oversized = header(MAX_EDGE + 1, 1).to_vec();
    oversized.extend_from_slice(&[0xff; 64]);
    let mut too_many = header(MAX_EDGE, MAX_EDGE).to_vec();
    too_many.extend_from_slice(&[0xff; 64]);
    let mut empty = header(0, 10).to_vec();
    empty.extend_from_slice(&[0xff; 64]);
    let mut magic = valid.clone();
    magic[0] = b'X';
    let mut translucent = valid.clone();
    translucent[HEADER + 7] = 0x7f;
    let mut trailing = valid.clone();
    trailing.push(0);

    for frame in [
        oversized,
        too_many,
        empty,
        magic,
        translucent,
        trailing,
        valid[..valid.len() - 1].to_vec(),
        valid[..HEADER - 2].to_vec(),
    ] {
        assert!(raw(&directory, message("eDP-1", &frame)).is_err());
    }

    let frames = read_account(&directory, me());
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].1.pixels, good.pixels);
    let account = directory.join(me().to_string());
    let left: Vec<_> = fs::read_dir(&account).unwrap().flatten().collect();
    assert_eq!(left.len(), 1, "no temporary file stays behind");
}

/// Named risk: an output name escaping the account directory or hiding a file.
#[test]
fn output_names_are_plain_file_names() {
    let sandbox = Sandbox::new("published-names");
    let directory = sandbox.join("backdrops");
    let frame = encode(&image(2, 2, 0xff00_00ff)).unwrap();

    for name in ["", "..", "../x", "a/b", ".hidden", "DP 1", &"x".repeat(64)] {
        assert!(!valid_name(name), "{name}");
        assert!(raw(&directory, message(name, &frame)).is_err(), "{name}");
    }

    let mut long = vec![200];
    long.extend(std::iter::repeat_n(b'x', 200));
    assert!(raw(&directory, long).is_err());
    assert!(read_account(&directory, me()).is_empty());
    assert!(valid_name("HDMI-A-1") && valid_name("Virtual-1") && valid_name("wl_1.2"));
}

/// Named risk: frames of monitors that are long gone keep a new monitor from having one.
#[test]
fn a_ninth_output_replaces_the_oldest_frame() {
    let sandbox = Sandbox::new("published-count");
    let directory = sandbox.join("backdrops");
    let account = directory.join(me().to_string());
    let frame = image(2, 2, 0xff00_ff00);
    let age = |name: &str, seconds| {
        let file = fs::File::options()
            .append(true)
            .open(account.join(name))
            .unwrap();
        let time = std::time::SystemTime::now() - Duration::from_secs(seconds);
        file.set_modified(time).unwrap();
    };

    for index in 0..MAX_OUTPUTS {
        let name = format!("DP-{index}");
        exchange(&directory, &name, &frame).unwrap();
        age(&name, 100);
    }

    let incomplete = header(2, 2);
    assert!(raw(&directory, message("DP-99", &incomplete)).is_err());
    let saved = read_account(&directory, me());
    assert_eq!(saved.len(), MAX_OUTPUTS);
    for (i, (name, image)) in saved.iter().enumerate() {
        assert_eq!(*name, format!("DP-{i}"));
        assert_eq!(image.pixels, frame.pixels);
    }

    age("DP-5", 200);
    exchange(&directory, "DP-0", &frame).unwrap();
    assert!(
        account.join("DP-5").exists(),
        "a known output needs no room"
    );
    exchange(&directory, "DP-99", &frame).unwrap();
    let frames = read_account(&directory, me());
    assert_eq!(frames.len(), MAX_OUTPUTS);
    let has = |wanted: &str| frames.iter().any(|(name, _)| name == wanted);
    assert!(has("DP-0") && has("DP-99") && !has("DP-5"));
}

#[test]
fn names_follow_the_monitor_and_are_valid_file_names() {
    let long = "x".repeat(200);
    for (connector, description) in [
        ("DP-1", "ACM Wide 27 42"),
        ("DP-1", ".hidden/../é"),
        ("DP-1", &long),
        ("Virtual-1", ""),
    ] {
        for name in lookup_names(connector, description) {
            assert!(valid_name(&name), "{name}");
        }
    }

    let [twin, plain, connector] = lookup_names("DP-2", &long);
    assert!(twin.ends_with("-DP-2") && twin != plain);
    assert_eq!(connector, "DP-2");
}

/// Named risk: link tricks or loose files in the store reaching the greeter.
#[test]
fn the_reader_refuses_links_loose_modes_and_wrong_lengths() {
    let sandbox = Sandbox::new("published-read");
    let directory = sandbox.join("backdrops");
    let frame = image(4, 2, 0xff12_3456);
    exchange(&directory, "DP-1", &frame).unwrap();
    let account = directory.join(me().to_string());
    let good = account.join("DP-1");

    symlink(&good, account.join("DP-2")).unwrap();
    assert!(read(&account.join("DP-2")).is_err());

    let loose = account.join("DP-3");
    fs::copy(&good, &loose).unwrap();
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read(&loose).is_err());

    let short = account.join("DP-4");
    let bytes = fs::read(&good).unwrap();
    AtomicWrite::private(&short)
        .write(&bytes[..bytes.len() - 4])
        .unwrap();
    assert!(read(&short).is_err());
    let long = account.join("DP-5");
    AtomicWrite::private(&long)
        .write(&[bytes.as_slice(), &[0xff; 4]].concat())
        .unwrap();
    assert!(read(&long).is_err());

    let names: Vec<_> = read_account(&directory, me())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["DP-1"]);

    // A linked account directory is not followed.
    let elsewhere = sandbox.join("elsewhere");
    fs::rename(&account, &elsewhere).unwrap();
    symlink(&elsewhere, &account).unwrap();
    assert!(read_account(&directory, me()).is_empty());
    assert!(raw(&directory, message("DP-1", &encode(&frame).unwrap())).is_err());
}

#[test]
fn publish_sends_over_the_service_socket() {
    let sandbox = Sandbox::new("published-socket");
    let directory = sandbox.join("backdrops");
    let socket = sandbox.join("socket");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let store = directory.clone();
    let service = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        receive(&stream, &store)
    });
    let frame = image(16, 9, 0xff22_4466);

    publish(&socket, "HDMI-A-1", &frame).unwrap();
    service.join().unwrap().unwrap();
    assert_eq!(read_account(&directory, me())[0].1.pixels, frame.pixels);
    assert!(publish(&socket, "../x", &frame).is_err());
}

/// Named risk: many large frames together exhausting the greeter's memory or the disk.
#[test]
fn an_account_total_is_bounded_before_allocating() {
    let sandbox = Sandbox::new("published-total");
    let directory = sandbox.join("backdrops");
    let frame = image(2, 2, 0xff00_ff00);
    exchange(&directory, "DP-1", &frame).unwrap();
    let account = directory.join(me().to_string());

    // A stored frame as large as the account may hold leaves no room for another output.
    let big = fs::File::create(account.join("DP-2")).unwrap();
    big.set_len((HEADER + MAX_ACCOUNT_PIXELS * 4) as u64)
        .unwrap();
    exchange(&directory, "DP-3", &frame).unwrap();
    assert!(!account.join("DP-2").exists());
    let held: usize = read_account(&directory, me())
        .iter()
        .map(|(_, image)| image.pixels.len())
        .sum();
    assert!(held <= MAX_ACCOUNT_PIXELS);
    // Replacing a frame counts only the others.
    exchange(&directory, "DP-1", &frame).unwrap();

    // The reader refuses a frame over its remaining budget without allocating it.
    let path = account.join("DP-1");
    assert!(read_within(&path, 3).is_err());
    assert_eq!(read_within(&path, 4).unwrap().pixels.len(), 4);
}
