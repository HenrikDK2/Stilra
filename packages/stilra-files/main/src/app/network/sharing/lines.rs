//! What the popover shows, line by line, for the current state.
use super::{Access, Availability, Question, Sharing};
use files_ops::devices::sharing::{Device, Unsafe, address};
use stilra_app::ui::IconKind;

const ROW: i32 = 36;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// Read-only value with hover/focus Copy.
    Property(IconKind, &'static str, String),
    /// Another network's name and the share's address there.
    Network(String, String),
    /// The Samba sign-in name of a person just added.
    Account(String),
    /// The one-time password of a person just added.
    Secret(String),
    Available(String),
    /// The current local network and whether it is private.
    Here(String, bool, bool),
    Group(&'static str),
    Person {
        account: String,
        name: String,
        note: &'static str,
        access: Access,
    },
    Add,
    /// After a failed start: try to share again.
    Retry,
    Field,
    Disclosure(bool),
    /// A blocked device, its name, and where and when it last tried.
    Banned(Device, String, String),
    Back(String),
    Device {
        account: String,
        device: Device,
        waiting: bool,
        name: String,
        /// Where and when it last tried to connect.
        seen: String,
    },
    Note(String),
    Title(&'static str),
    Caption(String),
}

impl Line {
    pub(super) fn height(&self) -> i32 {
        match self {
            Self::Group(_) => ROW + 4,
            Self::Caption(_) => 28,
            Self::Note(_) => 52,
            Self::Title(_) => 32,
            Self::Back(_) => 0,
            Self::Device { .. } | Self::Banned(..) => 40,
            _ => ROW,
        }
    }

    pub(super) fn focusable(&self) -> bool {
        !matches!(
            self,
            Self::Group(_) | Self::Note(_) | Self::Title(_) | Self::Caption(_)
        )
    }
}

pub(super) fn refusal(reason: Unsafe) -> String {
    match reason {
        Unsafe::Home => "Your home folder can’t be shared. Share a folder inside it.".into(),
        Unsafe::Outside => "Only folders in your home folder can be shared.".into(),
        Unsafe::Hidden => "Hidden folders can’t be shared.".into(),
        Unsafe::PrivateKeys(name) => format!("Holds private keys ({name}), so it can’t be shared."),
    }
}

fn names(sharing: &Sharing) -> String {
    let members = sharing.members();
    let names: Vec<&str> = members
        .iter()
        .map(|(account, _)| sharing.display(account))
        .collect();
    match names.as_slice() {
        [] => "Files stay here.".into(),
        [one] => format!("{one} loses access. Files stay here."),
        [rest @ .., last] => format!(
            "{} and {last} lose access. Files stay here.",
            rest.join(", ")
        ),
    }
}

pub(super) fn build(sharing: &Sharing) -> Vec<Line> {
    if sharing.status.is_none() {
        return Vec::new();
    }
    if let Some(reason) = sharing.refusal() {
        return vec![Line::Caption(reason)];
    }
    if let Some(account) = &sharing.page {
        return devices(sharing, account);
    }
    match &sharing.question {
        Some(Question::Stop) => {
            return vec![Line::Title("Stop sharing?"), Line::Caption(names(sharing))];
        }
        Some(Question::Risk(_) | Question::Trust) => {
            let name = match &sharing.question {
                Some(Question::Risk(Availability::Only(network))) => sharing.network_name(network),
                _ => sharing.here.as_ref().map(|h| h.name.clone()),
            };
            let name = name.unwrap_or_else(|| "this network".into());
            let mut lines = main(sharing);
            lines.truncate(usize::from(sharing.shared()) + 1);
            lines.push(Line::Note(format!(
                "Anyone on {name} can see this share and try to sign in."
            )));
            return lines;
        }
        _ => {}
    }
    let mut lines = main(sharing);
    if sharing.question == Some(Question::Ask)
        && let Some(here) = &sharing.here
    {
        lines.push(Line::Note(format!(
            "Share on {} too? Only choose Yes for home or work networks.",
            here.name
        )));
    } else if sharing.starting() {
        lines.push(Line::Caption(
            "Approve the administrator prompt to continue.".into(),
        ));
    } else if let Some(error) = sharing.error {
        lines.push(Line::Caption(error.message().into()));
    }
    lines
}

/// "1 new device", then "N devices waiting".
fn waiting_note(count: usize) -> &'static str {
    const NOTES: [&str; 8] = [
        "1 new device",
        "2 devices waiting",
        "3 devices waiting",
        "4 devices waiting",
        "5 devices waiting",
        "6 devices waiting",
        "7 devices waiting",
        "8 devices waiting",
    ];
    NOTES.get(count - 1).copied().unwrap_or("Devices waiting")
}

fn main(sharing: &Sharing) -> Vec<Line> {
    let mut lines = Vec::new();
    let name = sharing.share_name().unwrap_or_default();
    let smb = address(&sharing.main_host(), name).unwrap_or_default();
    if let Some(reason) = sharing.off() {
        lines.push(Line::Caption(format!("Sharing is off: {reason}")));
        lines.push(Line::Retry);
    } else if sharing.shared() {
        lines.push(Line::Property(IconKind::Plug, "Address", smb));
    }
    if sharing.shared()
        && let Some(attempt) = sharing.last_attempt()
    {
        lines.push(Line::Caption(attempt));
    }
    lines.push(Line::Available(
        sharing.available_label(&sharing.availability()),
    ));
    if let Some(here) = sharing.here.as_ref().filter(|_| sharing.not_here()) {
        let private = sharing.trusted(&here.network);
        lines.push(Line::Here(here.name.clone(), private, here.wifi));
        if sharing.availability() == Availability::Private {
            lines.push(Line::Caption(
                "Not shared here. Private networks still reach it.".into(),
            ));
        }
    }
    lines.push(Line::Group("People"));
    for (account, access) in sharing.members() {
        let person = sharing.person(&account);
        let waiting = sharing.waiting(&account).len();
        let note = match person {
            Some(p) if p.disabled => "Blocked",
            _ if waiting > 0 => waiting_note(waiting),
            _ => "",
        };
        let issued = sharing.issued.as_ref().filter(|i| i.account == account);
        let display = sharing.display(&account);
        let caption = issued.map(|_| format!("Send {display} the address, username and password."));
        let name = display.to_owned();
        lines.push(Line::Person {
            account,
            name,
            note,
            access,
        });
        if let (Some(issued), Some(caption)) = (issued, caption) {
            lines.push(Line::Account(issued.account.clone()));
            lines.push(Line::Secret(issued.password.clone()));
            lines.push(Line::Caption(caption));
        }
    }
    lines.push(if sharing.name.is_some() {
        Line::Field
    } else {
        Line::Add
    });
    // Addresses only exist once something is shared.
    if sharing.shared() {
        lines.push(Line::Disclosure(sharing.details));
        if sharing.details {
            details(sharing, &mut lines);
        }
    }
    lines
}

fn details(sharing: &Sharing, lines: &mut Vec<Line>) {
    if let Some(here) = sharing
        .here
        .as_ref()
        .filter(|_| !lines.iter().any(|l| matches!(l, Line::Here(..))))
    {
        let private = sharing.trusted(&here.network);
        lines.push(Line::Here(here.name.clone(), private, here.wifi));
    }
    let status = sharing.status.as_ref().expect("inspected");
    let name = sharing.share_name().unwrap_or_default();
    for (network, ip) in sharing.other_places() {
        let smb = address(&super::reach::host(ip), name).unwrap_or_default();
        lines.push(Line::Network(network, smb));
    }
    let windows = format!("\\\\{}\\{name}", sharing.windows_host());
    lines.push(Line::Property(IconKind::Window, "Windows", windows));
    let banned = &status.people.banned;
    if !banned.is_empty() {
        lines.push(Line::Group("Blocked devices"));
    }
    for entry in banned {
        if let Some(device) = Device::parse(&entry.key) {
            // Where and when it last tried, else when it was blocked.
            let detail = Some(sharing.device_detail(device))
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| super::menus::when(&sharing.zone, entry.at));
            lines.push(Line::Banned(device, sharing.device_label(device), detail));
        }
    }
}

fn devices(sharing: &Sharing, account: &str) -> Vec<Line> {
    let name = sharing.display(account);
    let mut lines = vec![Line::Back(format!("{name}’s devices"))];
    let pins = sharing
        .status
        .as_ref()
        .and_then(|s| s.people.pins.get(account));
    let listed = pins.into_iter().flatten().map(|&d| (d, false));
    let waiting = sharing.waiting(account).into_iter().map(|d| (d, true));
    for (device, waiting) in listed.chain(waiting) {
        lines.push(Line::Device {
            account: account.into(),
            device,
            waiting,
            name: sharing.device_label(device),
            seen: sharing.device_detail(device),
        });
    }
    lines.push(Line::Caption(if lines.len() == 1 {
        "The first device that signs in is allowed.".into()
    } else {
        "A new device waits until you allow it.".into()
    }));
    lines
}
