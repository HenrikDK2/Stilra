//! Renderer a compositor session used: the `--renderer` flag and the startup log line
//! (port of the observation half of bench_renderer.py).

use regex_lite::Regex;
use std::path::Path;
use std::time::Duration;

const LOG_POLLS: usize = 20;
const LOG_POLL: Duration = Duration::from_millis(100);
const LOGGED: &str = r"renderer\W[^\n]*?\b(software|vulkan)\b|\b(software|vulkan)\b[^\n]*renderer";

/// Flag and logged renderer of one session; either is `None` when absent.
pub type Seen = (Option<String>, Option<String>);

/// The value of `--renderer` in a compositor command line.
pub fn flag_of(command: &str) -> Option<String> {
    let mut words = command.split_whitespace();

    words.find(|word| *word == "--renderer")?;

    words.next().map(str::to_owned)
}

/// The renderer a compositor startup log names.
pub fn logged_in(log: &str) -> Option<String> {
    let pattern = Regex::new(LOGGED).ok()?;
    let found = pattern.captures(log)?;

    found
        .get(1)
        .or_else(|| found.get(2))
        .map(|name| name.as_str().to_owned())
}

/// The renderer in the log file, waiting up to two seconds for it.
pub fn wait_logged(log: &Path) -> Option<String> {
    for poll in 0..LOG_POLLS {
        let text = std::fs::read(log).unwrap_or_default();

        if let Some(name) = logged_in(&String::from_utf8_lossy(&text)) {
            return Some(name);
        }

        if poll + 1 < LOG_POLLS {
            std::thread::sleep(LOG_POLL);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_follows_the_renderer_option() {
        assert_eq!(
            flag_of("/x/wm --backend headless --renderer vulkan --hdr on").as_deref(),
            Some("vulkan")
        );
        assert_eq!(flag_of("/x/wm --backend headless"), None);
        assert_eq!(flag_of("/x/wm --renderer"), None);
    }

    #[test]
    fn log_names_either_word_order() {
        assert_eq!(
            logged_in("info renderer: software").as_deref(),
            Some("software")
        );
        assert_eq!(
            logged_in("vulkan renderer ready").as_deref(),
            Some("vulkan")
        );
        assert_eq!(logged_in("started\nno match"), None);
    }
}
