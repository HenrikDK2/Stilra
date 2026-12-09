use super::*;
use std::os::unix::fs::PermissionsExt;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stilra-cue-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    dir
}

/// Installs a fake player that appends its argument to `log`.
fn shim(dir: &Path, player: &str, log: &Path) {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let path = bin.join(player);
    let script = format!("#!/bin/sh\necho \"$1\" >> '{}'\n", log.display());
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn environment(dir: &Path) -> Environment {
    Environment {
        path: dir.join("bin").into(),
        data_dirs: vec![dir.join("share")],
        scratch: dir.to_path_buf(),
    }
}

fn theme_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join("share/sounds/freedesktop/stereo").join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"x").unwrap();

    path
}

fn wait_for(log: &Path) -> String {
    for _ in 0..300 {
        if let Ok(text) = fs::read_to_string(log)
            && !text.is_empty()
        {
            return text;
        }

        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    String::new()
}

#[test]
fn cue_follows_state() {
    assert_eq!(Cue::microphone(true), Cue::Muted);
    assert_eq!(Cue::microphone(false), Cue::Unmuted);
    assert_ne!(Cue::Muted.names(), Cue::Unmuted.names());
}

#[test]
fn theme_sound_is_chosen_per_state() {
    let dir = scratch("theme");
    shim(&dir, "pw-play", &dir.join("log"));
    let removed = theme_file(&dir, "device-removed.oga");
    let added = theme_file(&dir, "device-added.wav");
    let environment = environment(&dir);

    let muted = plan(Cue::Muted, &environment).unwrap();
    let unmuted = plan(Cue::Unmuted, &environment).unwrap();

    assert_eq!((muted.file.clone(), muted.generated), (removed, false));
    assert_eq!((unmuted.file, unmuted.generated), (added, false));
    assert!(muted.player.ends_with("pw-play"));
}

#[test]
fn specific_name_wins_over_fallback() {
    let dir = scratch("specific");
    shim(&dir, "pw-play", &dir.join("log"));
    theme_file(&dir, "device-removed.oga");
    let specific = theme_file(&dir, "microphone-sensitivity-muted.oga");

    assert_eq!(plan(Cue::Muted, &environment(&dir)).unwrap().file, specific);
}

#[test]
fn missing_theme_generates_a_tone_and_plays_it() {
    let dir = scratch("tone");
    let log = dir.join("log");
    shim(&dir, "paplay", &log);
    let environment = environment(&dir);

    let chosen = plan(Cue::Muted, &environment).unwrap();
    assert!(chosen.generated && chosen.player.ends_with("paplay"));
    assert!(play(Cue::Muted, &environment).unwrap());

    let played = wait_for(&log);
    assert!(played.trim().contains("stilra-cue-"), "{played:?}");
    assert!(played.trim().ends_with("Muted.wav"));
}

#[test]
fn pw_play_is_preferred_and_no_player_is_silent() {
    let dir = scratch("players");
    let log = dir.join("log");
    shim(&dir, "paplay", &log);
    shim(&dir, "pw-play", &log);
    let chosen = plan(Cue::Unmuted, &environment(&dir)).unwrap();
    assert!(chosen.player.ends_with("pw-play"));

    let empty = scratch("none");
    assert_eq!(plan(Cue::Unmuted, &environment(&empty)), None);
    assert!(!play(Cue::Unmuted, &environment(&empty)).unwrap());
}

fn crossings(wav: &[u8]) -> (usize, usize) {
    let samples: Vec<i16> = wav[44..]
        .chunks(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let count = |part: &[i16]| part.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
    let half = samples.len() / 2;

    (count(&samples[..half]), count(&samples[half..]))
}

#[test]
fn generated_tones_are_valid_and_distinct() {
    let (down, up) = (tone::wav(Cue::Muted), tone::wav(Cue::Unmuted));

    assert_eq!(&down[..4], b"RIFF");
    assert_eq!(&down[8..16], b"WAVEfmt ");
    assert_eq!(down.len(), up.len());
    assert_ne!(down, up);

    let (first, second) = crossings(&down);
    assert!(first > second, "mute descends");
    let (first, second) = crossings(&up);
    assert!(first < second, "unmute ascends");
}
