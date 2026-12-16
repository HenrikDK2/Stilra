//! `--notify-burst`: the notifications daemon on the private session bus and a driver that sends
//! bursts through `gdbus`: plain, with an image, with actions, replaced, closed and urgent. Toasts
//! enter, reflow and exit as they expire. The sequence is fixed and every call is bounded.

use super::super::dbus::call;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const GAP: Duration = Duration::from_millis(250);
const REST: Duration = Duration::from_millis(3500);
const TOAST_MS: u32 = 3000;
/// Edge of the square `image-data` hint, in pixels.
const EDGE: usize = 48;

/// What one `Notify` call carries.
pub(super) struct Toast {
    pub summary: &'static str,
    pub replaces: u32,
    pub actions: &'static [&'static str],
    pub image: bool,
    pub urgent: bool,
}

fn quote(texts: &[&str]) -> String {
    let items: Vec<String> = texts.iter().map(|text| format!("'{text}'")).collect();

    format!("@as [{}]", items.join(", "))
}

/// A square RGBA gradient as the `(iiibiiay)` hint.
fn image() -> String {
    let bytes: Vec<String> = (0..EDGE * EDGE)
        .flat_map(|index| {
            let (x, y) = (index % EDGE, index / EDGE);
            [x * 255 / EDGE, y * 255 / EDGE, 128, 255]
        })
        .map(|byte| byte.to_string())
        .collect();

    format!(
        "<({EDGE}, {EDGE}, {}, true, 8, 4, @ay [{}])>",
        EDGE * 4,
        bytes.join(",")
    )
}

/// The `Notify` parameters for `toast`, in gdbus text form.
pub(super) fn parameters(toast: &Toast) -> Vec<String> {
    let mut hints = Vec::new();
    if toast.image {
        hints.push(format!("'image-data': {}", image()));
    }
    if toast.urgent {
        hints.push("'urgency': <byte 2>".into());
    }
    let hints = if hints.is_empty() {
        "@a{sv} {}".into()
    } else {
        format!("{{{}}}", hints.join(", "))
    };

    vec![
        "StressBurst".into(),
        format!("uint32 {}", toast.replaces),
        String::new(),
        toast.summary.into(),
        "Burst body with a second line of text that wraps in the toast card.".into(),
        quote(toast.actions),
        hints,
        format!("int32 {TOAST_MS}"),
    ]
}

/// The id in a `(uint32 7,)` reply.
pub(super) fn parse_id(reply: &str) -> Option<u32> {
    reply
        .split("uint32")
        .nth(1)?
        .trim_start()
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// Ids that may still be on screen, so the driver can close them when the workload ends.
/// Toasts expire after `TOAST_MS`, so only the burst in flight and the urgent ones remain.
#[derive(Default)]
struct Sent {
    burst: Vec<u32>,
    urgent: Vec<u32>,
}

fn send(address: &str, toast: &Toast, sent: &mut Sent) -> Option<u32> {
    let parameters = parameters(toast);
    let parameters: Vec<&str> = parameters.iter().map(String::as_str).collect();
    let reply = call(address, NAME, PATH, &format!("{NAME}.Notify"), &parameters).ok()?;
    let id = parse_id(&reply)?;
    let ids = if toast.urgent {
        &mut sent.urgent
    } else {
        &mut sent.burst
    };
    if !ids.contains(&id) {
        ids.push(id);
    }

    Some(id)
}

fn close(address: &str, id: u32) {
    let id = format!("uint32 {id}");
    let _ = call(
        address,
        NAME,
        PATH,
        &format!("{NAME}.CloseNotification"),
        &[&id],
    );
}

/// One burst: three plain toasts, one with an image, one with actions, a replacement of the first,
/// a close of the second and an urgent one.
fn burst(address: &str, stop: &AtomicBool, sent: &mut Sent) {
    let plain = |summary| Toast {
        summary,
        replaces: 0,
        actions: &[],
        image: false,
        urgent: false,
    };
    // A stop request ends the burst at its next step, so the final close is not delayed by it.
    let pause = || std::thread::sleep(GAP);
    let stopped = || stop.load(Ordering::Relaxed);
    // The previous burst's toasts expired during the rest.
    sent.burst.clear();
    let first = send(address, &plain("Build finished"), sent);
    pause();
    if stopped() {
        return;
    }
    let second = send(address, &plain("Backup complete"), sent);
    pause();
    if stopped() {
        return;
    }
    send(address, &plain("Update available"), sent);
    pause();
    if stopped() {
        return;
    }
    send(
        address,
        &Toast {
            image: true,
            ..plain("Photo received")
        },
        sent,
    );
    pause();
    if stopped() {
        return;
    }
    let actions = &["default", "Open", "reply", "Reply"];
    send(
        address,
        &Toast {
            actions,
            ..plain("Message from Ada")
        },
        sent,
    );
    pause();
    if stopped() {
        return;
    }
    if let Some(id) = first {
        send(
            address,
            &Toast {
                replaces: id,
                ..plain("Build finished again")
            },
            sent,
        );
        pause();
        if stopped() {
            return;
        }
    }
    if let Some(id) = second {
        close(address, id);
        pause();
        if stopped() {
            return;
        }
    }
    if !stop.load(Ordering::Relaxed) {
        send(
            address,
            &Toast {
                urgent: true,
                ..plain("Battery low")
            },
            sent,
        );
    }
}

/// Send bursts until `stop`, then close the toasts still showing, urgent ones included, so the
/// daemon's settle and idle phases measure an empty stack, not a workload that is still sending.
pub(super) fn spawn(stop: Arc<AtomicBool>, address: String) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut sent = Sent::default();
        while !stop.load(Ordering::Relaxed) {
            burst(&address, &stop, &mut sent);
            // Sleep in slices so a stop request ends the thread promptly.
            for _ in 0..(REST.as_millis() / 100) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        // Closing is one process each: run them together so the stop does not stall the run.
        std::thread::scope(|scope| {
            for id in sent.burst.into_iter().chain(sent.urgent) {
                let address = &address;
                scope.spawn(move || close(address, id));
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_read_from_the_reply() {
        assert_eq!(parse_id("(uint32 7,)\n"), Some(7));
        assert_eq!(parse_id("(uint32 1234,)"), Some(1234));
        assert_eq!(parse_id("()"), None);
    }

    #[test]
    fn parameters_carry_replacement_actions_and_hints() {
        let toast = Toast {
            summary: "Hi",
            replaces: 9,
            actions: &["default", "Open"],
            image: true,
            urgent: true,
        };
        let parameters = parameters(&toast);

        assert_eq!(parameters[1], "uint32 9");
        assert_eq!(parameters[3], "Hi");
        assert_eq!(parameters[5], "@as ['default', 'Open']");
        assert!(parameters[6].starts_with("{'image-data': <(48, 48, 192, true, 8, 4, @ay ["));
        assert!(parameters[6].ends_with("'urgency': <byte 2>}"));
        assert_eq!(parameters[7], "int32 3000");
    }

    #[test]
    fn plain_toasts_have_empty_actions_and_hints() {
        let toast = Toast {
            summary: "x",
            replaces: 0,
            actions: &[],
            image: false,
            urgent: false,
        };
        let parameters = parameters(&toast);

        assert_eq!(parameters[5], "@as []");
        assert_eq!(parameters[6], "@a{sv} {}");
    }

    #[test]
    fn the_image_has_one_pixel_per_four_bytes() {
        let text = image();
        let body = text
            .split("@ay [")
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap();

        assert_eq!(body.split(',').count(), EDGE * EDGE * 4);
    }
}
