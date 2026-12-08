use std::{
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    sync::{Arc, atomic::AtomicU64, atomic::Ordering},
    thread,
    time::Instant,
};

use super::*;
use crate::thumb::{Limits, Scope};

const PPM: &str = "P3 2 2 255 255 0 0 0 255 0 0 0 255 255 255 0\n";

struct Fixture {
    root: PathBuf,
    scripts: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("stilra-video-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        for part in ["data/thumbnailers", "bin", "run", "media"] {
            fs::create_dir_all(root.join(part)).unwrap();
        }

        fs::write(root.join("frame.ppm"), PPM).unwrap();

        Self {
            scripts: root.join("bin"),
            root,
        }
    }

    /// Installs a `video/x-test` thumbnailer whose script body gets `$1` input, `$2` output.
    fn thumbnailer(&self, body: &str) -> Worker {
        let script = self.scripts.join("fake");
        let body = format!(
            "#!/bin/sh\nframe={}/frame.ppm\n{body}\n",
            self.root.display()
        );
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            self.root.join("data/thumbnailers/fake.thumbnailer"),
            format!(
                "[Thumbnailer Entry]\nExec={} %i %o\nMimeType=video/x-test;\n",
                script.display()
            ),
        )
        .unwrap();
        let decoders = Decoders::discover(&[self.root.join("data")], &[]);

        Worker::new(Some(decoders), Some(self.root.join("run")))
    }

    fn video(&self, content: &[u8]) -> PathBuf {
        let path = self.root.join("media/clip.test");
        fs::write(&path, content).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();

        path
    }

    fn leftovers(&self) -> usize {
        fs::read_dir(self.root.join("run")).unwrap().count()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn asked(path: PathBuf, scope: Scope) -> (Request, Arc<AtomicU64>) {
    let active = Arc::new(AtomicU64::new(1));
    let request = Request {
        path,
        size: (8, 8),
        limits: Limits {
            scope,
            bytes: 1,
            pixels: 1_000_000,
            disk: 0,
        },
        policy_revision: 0,
        generation: 1,
        active_generation: active.clone(),
    };

    (request, active)
}

fn run(worker: &mut Worker, request: Request) -> Result {
    worker.run(&Mutex::new(Loader::default()), request, "video/x-test")
}

#[test]
fn extracts_a_frame_and_ignores_the_byte_limit() {
    let fixture = Fixture::new("ok");
    let mut worker = fixture.thumbnailer(r#"cp "$frame" "$2""#);
    let (request, _) = asked(fixture.video(b"movie"), Scope::All);

    let Result::Finished(Some(ready)) = run(&mut worker, request) else {
        panic!("expected a tile");
    };

    assert!(!ready.hit);
    assert_eq!(fixture.leftovers(), 0, "the temporary PNG is removed");
}

#[test]
fn garbage_output_is_discarded_and_logged_once() {
    let fixture = Fixture::new("garbage");
    let mut worker = fixture.thumbnailer(r#"echo not an image > "$2""#);

    for _ in 0..2 {
        let (request, _) = asked(fixture.video(b"movie"), Scope::All);
        assert!(matches!(run(&mut worker, request), Result::Finished(None)));
    }

    assert_eq!(worker.logged.len(), 1);
    assert_eq!(fixture.leftovers(), 0);
}

#[test]
fn timeout_kills_the_decoder() {
    let fixture = Fixture::new("timeout");
    let mut worker = fixture.thumbnailer("trap '' TERM\nwhile :; do sleep 1; done");
    worker.timeout = Duration::from_millis(200);
    let (request, _) = asked(fixture.video(b"movie"), Scope::All);
    let start = Instant::now();

    assert!(matches!(run(&mut worker, request), Result::Finished(None)));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(fixture.leftovers(), 0);
}

#[test]
fn generation_change_cancels_a_running_decoder() {
    let fixture = Fixture::new("cancel");
    let mut worker = fixture.thumbnailer("sleep 30");
    let (request, active) = asked(fixture.video(b"movie"), Scope::All);
    let start = Instant::now();

    let result = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(200));
            active.store(2, Ordering::Relaxed);
        });
        run(&mut worker, request)
    });

    assert!(matches!(result, Result::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(fixture.leftovers(), 0);
}

#[test]
fn a_file_that_changes_while_decoding_is_discarded() {
    let fixture = Fixture::new("growing");
    let mut worker = fixture.thumbnailer(r#"cp "$frame" "$2"; echo more >> "$1""#);
    let (request, _) = asked(fixture.video(b"movie"), Scope::All);

    assert!(matches!(run(&mut worker, request), Result::Finished(None)));
}

#[test]
fn missing_decoders_log_once_and_never_spawn() {
    let fixture = Fixture::new("none");
    let mut worker = Worker::new(
        Some(Decoders::discover(&[], &[])),
        Some(fixture.root.join("run")),
    );

    for _ in 0..3 {
        let (request, _) = asked(fixture.video(b"movie"), Scope::All);
        assert!(matches!(run(&mut worker, request), Result::Finished(None)));
    }

    assert_eq!(worker.logged.len(), 1);
}

#[test]
fn empty_and_fresh_files_never_spawn() {
    let fixture = Fixture::new("skip");
    let marker = fixture.root.join("spawned");
    let mut worker = fixture.thumbnailer(&format!("touch {}", marker.display()));

    let (request, _) = asked(fixture.video(b""), Scope::All);
    assert!(matches!(run(&mut worker, request), Result::Finished(None)));

    let fresh = fixture.root.join("media/fresh.test");
    fs::write(&fresh, b"movie").unwrap();
    let (request, _) = asked(fresh, Scope::All);
    assert!(matches!(run(&mut worker, request), Result::Finished(None)));
    assert!(!marker.exists());
}

#[test]
fn scope_none_excludes_without_spawning() {
    let fixture = Fixture::new("scope");
    let marker = fixture.root.join("spawned");
    let mut worker = fixture.thumbnailer(&format!("touch {}", marker.display()));
    let (request, _) = asked(fixture.video(b"movie"), Scope::None);

    assert!(matches!(run(&mut worker, request), Result::Excluded));
    assert!(!marker.exists());
}
