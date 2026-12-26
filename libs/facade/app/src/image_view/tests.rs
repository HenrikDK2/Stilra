//! The loader's queue, mailbox and visibility.

use super::*;

#[test]
fn shared_loader_rejects_fifo_and_oversize_then_opens_a_linked_image() {
    use std::{env, fs, os::unix::fs::symlink, process::Command, time::Duration};

    let dir = stilra_os_files::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let pipe = dir.path().join("pipe.ppm");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    let mut read = |path: &Path| {
        let expected = loader.load(path);
        let ready =
            stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap();
        if !ready && path == pipe {
            // Release a stuck reader before reporting the regression.
            drop(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe)
                    .unwrap(),
            );
        }
        assert!(ready);
        loader.ready.read().unwrap();
        let (generation, picture) = loader.mailbox.lock().unwrap().reply.take().unwrap();
        assert_eq!(generation, expected);
        picture
    };
    assert!(read(&pipe).is_none());
    let large = dir.path().join("large.ppm");
    let valid = dir.path().join("valid.ppm");
    let link = dir.path().join("linked.ppm");
    let image = b"P3 1 1 255 255 0 0\n";
    fs::write(&large, image).unwrap();
    fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(read(&large).is_none());
    fs::write(&valid, image).unwrap();
    symlink(valid, &link).unwrap();
    let picture = read(&link).unwrap();
    assert_eq!((picture.width, picture.height), (1, 1));
}

#[test]
fn pending_decode_replies_keep_only_the_latest_generation() {
    use std::{env, time::Duration};

    let dir = stilra_os_files::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let valid = dir.path().join("valid.ppm");
    std::fs::write(&valid, b"P3 1 1 255 255 0 0\n").unwrap();
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    for _ in 0..3 {
        loader.load(&valid);
        assert!(
            stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap()
        );
        loader.ready.read().unwrap();
    }
    let mut view = ImageView::new(vec![valid.clone()], 0, &mut loader);
    let ready = loader.readiness();
    assert!(stilra_sys::event::wait_readable(ready.as_fd(), Duration::from_secs(3)).unwrap());
    assert!(loader.receive(Some(&mut view)).unwrap());
    assert!(!loader.receive(Some(&mut view)).unwrap());

    loader.load(&valid);
    assert!(stilra_sys::event::wait_readable(ready.as_fd(), Duration::from_secs(3)).unwrap());
    assert!(!loader.receive(None).unwrap());
    assert!(loader.mailbox.lock().unwrap().reply.is_none());
}

#[test]
fn decoded_pictures_arrive_with_their_reductions_built() {
    use std::{env, time::Duration};

    let dir = stilra_os_files::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let path = dir.path().join("four.ppm");
    std::fs::write(&path, format!("P3 4 4 255 {}\n", "255 0 0 ".repeat(16))).unwrap();
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    loader.load(&path);
    assert!(
        stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap()
    );
    let (_, picture) = loader.mailbox.lock().unwrap().reply.take().unwrap();
    assert_eq!(picture.unwrap().levels.levels(), 2);
}

#[test]
fn a_hidden_view_keeps_its_picture_and_gives_back_the_neighbours() {
    use std::{env, time::Duration};

    let dir = stilra_os_files::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let paths: Vec<_> = ["a.ppm", "b.ppm", "c.ppm"]
        .into_iter()
        .map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"P3 1 1 255 255 0 0\n").unwrap();
            path
        })
        .collect();
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    let wait = |loader: &ImageLoader| {
        assert!(
            stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap()
        );
    };

    let mut view = ImageView::new(paths, 1, &mut loader);
    wait(&loader);
    assert!(loader.receive(Some(&mut view)).unwrap());
    assert!(loader.prefetch.settles_at(2));
    loader.set_hidden(true, Some(&view));
    assert!(loader.prefetch.settles_at(0));
    loader.set_hidden(false, Some(&view));
    assert!(loader.prefetch.settles_at(2));

    // A picture that arrives while hidden is kept, and its neighbours wait.
    let selected = view.adjacent()[0].to_owned();
    let generation = loader.load(&selected);
    loader.set_hidden(true, Some(&view));
    wait(&loader);
    let reply = loader.mailbox.lock().unwrap().reply.take().unwrap();
    assert!(reply.0 == generation && reply.1.is_some());
    assert!(loader.prefetch.settles_at(0));
}

#[test]
fn disconnected_decoder_wakes_the_waiting_view() {
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    loader.commands = mpsc::channel().0;
    let expected = loader.load(Path::new("missing"));
    assert!(
        stilra_sys::event::wait_readable(loader.ready.as_fd(), std::time::Duration::ZERO).unwrap()
    );
    let (generation, picture) = loader.mailbox.lock().unwrap().reply.take().unwrap();
    assert_eq!(generation, expected);
    assert!(picture.is_none());
}
