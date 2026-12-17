//! Without `--nocapture`, a test thread's panic message is kept for the failure report instead of
//! printed, as libtest does; with it (nextest passes it), panics print at once.

use std::sync::Mutex;

static MESSAGES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Keeps panic messages from threads named after tests in `names`.
pub(crate) fn capture(names: Vec<String>) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let Some(name) = thread
            .name()
            .filter(|name| names.binary_search(&(*name).to_owned()).is_ok())
        else {
            return default(info);
        };
        let at = info.location().map(ToString::to_string).unwrap_or_default();
        let message = info.payload_as_str().unwrap_or("Box<dyn Any>");
        let text = format!("thread '{name}' panicked at {at}:\n{message}");
        MESSAGES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((name.to_owned(), text));
    }));
}

/// The kept panic messages of `name`, removed.
pub(crate) fn take(name: &str) -> String {
    let mut messages = MESSAGES.lock().unwrap_or_else(|e| e.into_inner());
    let (taken, kept) = messages
        .drain(..)
        .partition::<Vec<_>, _>(|(thread, _)| thread == name);
    *messages = kept;
    taken
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}
