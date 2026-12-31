//! One stopped or slow backdrop receiver must not create one thread per slide.
//! Keep one running publication and the last pending picture of each output.
use std::{collections::VecDeque, sync::Mutex};

type Task = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct Queue {
    running: bool,
    pending: VecDeque<(String, Task)>,
}

impl Queue {
    fn schedule(&mut self, output: String, task: Task) -> bool {
        // Preserve presentation order across outputs for shown::latest().
        self.pending.retain(|(name, _)| *name != output);
        self.pending.push_back((output, task));
        !std::mem::replace(&mut self.running, true)
    }
    fn take(&mut self) -> Option<Task> {
        let next = self.pending.pop_front();
        self.running = next.is_some();
        next.map(|(_, task)| task)
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn busy_publisher_keeps_only_the_latest_pending_frame_per_output() {
    let mut queue = Queue::default();
    let (send, recv) = std::sync::mpsc::channel();
    let work = |id| {
        let send = send.clone();
        Box::new(move || send.send(id).unwrap()) as Task
    };
    assert!(queue.schedule("A".into(), work(0)));
    let first = queue.take().unwrap();
    assert!(!queue.schedule("B".into(), work(1)));
    for id in 2..100 {
        assert!(!queue.schedule("A".into(), work(id)));
    }

    assert!(!queue.schedule("B".into(), work(100)));
    assert!(!queue.schedule("A".into(), work(101)));
    assert_eq!(queue.pending.len(), 2);
    first();
    while let Some(task) = queue.take() {
        task();
    }

    assert_eq!(recv.try_iter().collect::<Vec<_>>(), [0, 100, 101]);
    assert!(queue.schedule("A".into(), work(102)));
}

static QUEUE: std::sync::LazyLock<Mutex<Queue>> = std::sync::LazyLock::new(Default::default);

pub(super) fn publish(
    output: &str,
    shown: Option<&std::path::Path>,
    size: (usize, usize),
    pixels: impl FnOnce() -> Vec<u32>,
) {
    let socket = stilra_image::published::socket();
    let publish = stilra_image::published::valid_name(output) && socket.exists();

    if shown.is_none() && !publish {
        return;
    }

    let shown = shown.map(std::path::Path::to_owned);
    let image = publish.then(|| stilra_image::Image {
        width: size.0,
        height: size.1,
        pixels: pixels(),
    });
    let name = output.to_owned();
    let output = name.clone();
    let work = move || {
        if let Some(shown) = shown
            && let Err(error) = stilra_image::shown::remember(&output, &shown)
        {
            stilra_log::warn!("app", "wallpaper: remember shown: {error}");
        }

        if let Some(image) = image
            && let Err(error) = stilra_image::published::publish(&socket, &output, &image)
        {
            stilra_log::warn!("app", "wallpaper: publish backdrop: {error}");
        }
    };

    let mut queue = QUEUE.lock().expect("publication queue");
    if !queue.schedule(name, Box::new(work)) {
        return;
    }

    if let Err(error) = std::thread::Builder::new()
        .name("wallpaper-publish".into())
        .spawn(|| {
            loop {
                let task = QUEUE.lock().expect("publication queue").take();
                let Some(task) = task else {
                    break;
                };

                task();
            }
        })
    {
        queue.running = false;
        queue.pending.clear();
        stilra_log::warn!("app", "wallpaper: publish backdrop: {error}");
    }
}
