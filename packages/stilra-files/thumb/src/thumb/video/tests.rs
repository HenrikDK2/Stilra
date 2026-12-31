#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{
    fs::{self, File},
    os::unix::fs::PermissionsExt,
    sync::{Arc, atomic::AtomicU64, atomic::Ordering},
    thread,
    time::Instant,
};

use super::*;
use crate::thumb::{Limits, Scope};
use stilra_os_files::file_tree::Stage;

const PPM: &str = "P3 2 2 255 255 0 0 0 255 0 0 0 255 255 255 0\n";

struct Fixture {
    _stage: Stage,
    root: PathBuf,
    scripts: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let stage =
            Stage::with_prefix(&std::env::temp_dir(), &format!(".stilra-video-{name}-")).unwrap();
        let root = stage.path().to_path_buf();

        for part in ["data/thumbnailers", "bin", "run", "media"] {
            fs::create_dir_all(root.join(part)).unwrap();
        }

        fs::write(root.join("frame.ppm"), PPM).unwrap();

        Self {
            scripts: root.join("bin"),
            root,
            _stage: stage,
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

fn asked(path: PathBuf, scope: Scope) -> (Request, Arc<AtomicU64>) {
    let active = Arc::new(AtomicU64::new(1));
    let request = Request {
        slot: 0,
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
    let (request, _) = asked(fresh.clone(), Scope::All);
    let before = monotonic_ns();
    assert!(matches!(run(&mut worker, request), Result::Settling(due) if due>before));
    assert!(!marker.exists());
    let (request, generation) = asked(fresh.clone(), Scope::All);
    generation.fetch_add(1, Ordering::Relaxed);
    assert!(matches!(run(&mut worker, request), Result::Cancelled));
    File::options()
        .write(true)
        .open(&fresh)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(10))
        .unwrap();
    let mut worker = fixture.thumbnailer(r#"cp "$frame" "$2""#);
    let (request, _) = asked(fresh, Scope::All);
    assert!(matches!(
        run(&mut worker, request),
        Result::Finished(Some(_))
    ));
}

#[test]
fn special_thumbnail_entries_cannot_stall_the_next_video() {
    use std::{env, process::Command};
    let Some(kind) = env::var_os("ISOLATED_VIDEO_FIFO") else {
        let fixture = Fixture::new("special-entry");
        let mut failed = Vec::new();
        for kind in ["cache", "output"] {
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .arg("special_thumbnail_entries_cannot_stall_the_next_video")
                .env("TMPDIR", &fixture.root)
                .env("XDG_CACHE_HOME", fixture.root.join(kind))
                .env("ISOLATED_VIDEO_FIFO", kind);
            match run_timeout(command, Duration::from_secs(3), || false, 4096) {
                Ok((status, _)) if status.success() => {}
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => failed.push(kind),
                other => panic!("unexpected child result {other:?}"),
            }
        }
        assert!(failed.is_empty(), "blocked on {failed:?}");
        return;
    };
    let fixture = Fixture::new("special");
    let path = fixture.video(b"video");
    let mut worker = fixture.thumbnailer(
        r#"
        if [ -e "$frame.special" ]; then
            rm "$frame.special" "$2"
            mkfifo "$2"
        else
            cp "$frame" "$2"
        fi
    "#,
    );
    let load = |worker: &mut Worker| run(worker, asked(path.clone(), Scope::All).0);
    assert!(matches!(load(&mut worker), Result::Finished(Some(_))));
    if kind == "cache" {
        let dir = xdg::cache_home().unwrap().join("thumbnails/x-large");
        fs::create_dir_all(&dir).unwrap();
        let uri = shared::uri(&path).unwrap();
        let name = format!("{}.png", crate::thumb::md5::hex(uri.as_bytes()));
        assert!(
            Command::new("mkfifo")
                .arg(dir.join(name))
                .status()
                .unwrap()
                .success()
        );
    } else {
        fs::write(fixture.root.join("frame.ppm.special"), "").unwrap();
        assert!(matches!(load(&mut worker), Result::Finished(None)));
    }
    assert!(matches!(load(&mut worker), Result::Finished(Some(_))));
    assert_eq!(fixture.leftovers(), 0);
}

#[test]
fn replacing_a_video_cannot_publish_or_cache_a_substituted_frame() {
    use stilra_image_thumbnail::thumbnail::DiskCache;
    let fixture = Fixture::new("source-swap");
    let path = fixture.video(b"original");
    let probe = fixture.scripts.join("ffprobe");
    let decode = fixture.scripts.join("ffmpeg");
    fs::write(
        &probe,
        format!(
            r#"#!/bin/sh
root="{}"
echo replacement > "$root/new"
mv "$root/new" "$root/media/clip.test"
cat "$7" > "$root/probed"
echo 10
"#,
            fixture.root.display()
        ),
    )
    .unwrap();
    fs::write(
        &decode,
        format!(
            r#"#!/bin/sh
root="{}"
while [ "$#" -gt 1 ]; do
    if [ "$1" = -i ]; then cat "$2" > "$root/decoded"; fi
    shift
done
cp "$root/frame.ppm" "$1"
"#,
            fixture.root.display()
        ),
    )
    .unwrap();
    for program in [&probe, &decode] {
        fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let decoders = Decoders::discover(&[], std::slice::from_ref(&fixture.scripts));
    let mut worker = Worker::new(Some(decoders), Some(fixture.root.join("run")));
    let loader = Mutex::new(Loader {
        disk: Some(Some(DiskCache::open(fixture.root.join("cache")).unwrap())),
        ..Loader::default()
    });
    let (mut request, _) = asked(path.clone(), Scope::All);
    request.limits.disk = 1 << 20;
    let key = Key::new(&path.metadata().unwrap(), request.size).with_variant(VARIANT);
    let (size, limits) = (request.size, request.limits);
    let result = worker.run(&loader, request, "video/x-test");
    assert_eq!(fs::read(path).unwrap(), b"replacement\n");
    assert_eq!(fs::read(fixture.root.join("probed")).unwrap(), b"original");
    assert_eq!(fs::read(fixture.root.join("decoded")).unwrap(), b"original");
    assert!(matches!(result, Result::Finished(None)));
    assert!(loader.lock().unwrap().cached(key, size, limits).is_none());
    assert_eq!(fixture.leftovers(), 0);
}
