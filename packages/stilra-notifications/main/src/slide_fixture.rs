//! Toast stacks mid-animation without a bus or a surface, for the slide bench and tests.

use crate::{config::Config, motion, reply::Reply, toast::Stack};
use stilra_dbus::{Message, Type, Value};
use stilra_notifications::{NAME, Notifications};
use stilra_ui::{
    Text,
    interact::{Focus, Interact},
};

pub const FRAME_NS: u64 = 16_666_667;
/// When the animation under test starts; the earlier stack settled long before.
pub const START: u64 = 1_000_000_000;
const LONG: &str = "The quarterly report is ready for review; the summary covers revenue, hiring \
                    and the roadmap for the next two releases.";

pub struct Slide {
    pub config: Config,
    pub text: Text,
    pub history: Notifications,
    /// The layout the animation runs towards.
    pub stack: Stack,
    pub motion: motion::Motion<crate::toast::Card>,
    pub height: i32,
    pub pointer: Interact,
    pub focus: Focus,
    pub tint: motion::ActionTint,
    pub reply: Reply,
}

/// Send `Notify` without a bus; the reply and signals are dropped.
fn notify(history: &mut Notifications, summary: &str, body: &str, timeout: i32) -> u32 {
    notify_with_hints(history, summary, body, timeout, Value::dict_sv([]))
}
fn notify_with_hints(
    history: &mut Notifications,
    summary: &str,
    body: &str,
    timeout: i32,
    hints: Value,
) -> u32 {
    let strings = |values: &[&str]| {
        Value::Array(
            Type::Basic('s'),
            values
                .iter()
                .map(|text| Value::String((*text).into()))
                .collect(),
        )
    };
    let mut call = Message::call(
        NAME,
        "/org/freedesktop/Notifications",
        NAME,
        "Notify",
        vec![
            Value::String("Mail".into()),
            Value::U32(0),
            Value::String(String::new()),
            Value::String(summary.into()),
            Value::String(body.into()),
            strings(&["reply", "Reply", "archive", "Archive"]),
            hints,
            Value::I32(timeout),
        ],
    );
    call.sender = Some(":1.100".into());
    history.handle(&call, &mut vec![]);
    history.toasts().next().map_or(0, |item| item.id)
}

fn close(history: &mut Notifications, id: u32) {
    let mut call = Message::call(
        NAME,
        "/org/freedesktop/Notifications",
        NAME,
        "CloseNotification",
        vec![Value::U32(id)],
    );
    call.sender = Some(":1.100".into());
    history.handle(&call, &mut vec![]);
}

impl Slide {
    /// A new timed card slides in and pushes two settled cards down.
    pub fn arrival() -> Self {
        Self::run(|history| {
            notify(history, "New message from Robin", LONG, -1);
        })
    }

    /// The middle of three cards fades out and the one below closes the gap.
    pub fn dismissal() -> Self {
        Self::run(|history| {
            let middle = history.toasts().nth(1).map_or(0, |item| item.id);
            close(history, middle);
        })
    }

    /// A new card slides in while the two upper cards fade out, so fading cards overlap.
    pub fn crossing() -> Self {
        Self::run(|history| {
            let upper: Vec<_> = history.toasts().take(2).map(|item| item.id).collect();
            for id in upper {
                close(history, id);
            }
            notify(history, "New message from Robin", LONG, -1);
        })
    }

    fn run(change: impl FnOnce(&mut Notifications)) -> Self {
        let config = Config::load(None).expect("default config");
        let mut text = Text::new("Inter", "monospace");
        let mut history = Notifications::default();
        notify(
            &mut history,
            "Weekly sync moved",
            "Thursday 10:00 in the large room.",
            0,
        );
        notify(&mut history, "Build finished", LONG, -1);
        notify(&mut history, "Disk almost full", "12 GB left on /home.", 0);
        let layout = |history: &Notifications, text: &mut Text| {
            Stack::layout(&config, history, text, (1920, 1080), (None, 3))
        };
        let settled = layout(&history, &mut text);
        change(&mut history);
        let stack = layout(&history, &mut text);

        let mut motion = motion::Motion::with(motion::Edge::Right, 1_000_000_000);
        motion.sync(0, settled.live());
        motion.sync(START, stack.live());
        let height = motion.extent(START).max(stack.height).max(settled.height);

        Self {
            config,
            text,
            history,
            stack,
            motion,
            height,
            pointer: Interact::default(),
            focus: Focus::default(),
            tint: motion::ActionTint::default(),
            reply: Reply::default(),
        }
    }

    /// Cards at their poses `frame` frames into the animation.
    pub fn placed(&self, frame: u64) -> Stack {
        let poses = self.motion.poses(START + frame * FRAME_NS);
        self.stack.placed(&poses, self.height, false)
    }
}

#[cfg(test)]
pub fn thumbnail() -> Notifications {
    let mut history = Notifications::default();
    notify_with_hints(
        &mut history,
        "Image",
        "Preview",
        0,
        Value::dict_sv([(
            "image-data".into(),
            Value::Struct(vec![
                Value::I32(1),
                Value::I32(1),
                Value::I32(3),
                Value::Bool(false),
                Value::I32(8),
                Value::I32(3),
                Value::Bytes(vec![12, 34, 56]),
            ]),
        )]),
    );
    history
}
