//! What the popover shows, line by line, for the current state.
use super::{Access, Availability, Question, Sharing};
use files_ops::devices::sharing::{Device, Unsafe, address};
use stilra_app::ui::IconKind;

const ROW: i32 = 36;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// Read-only value with hover/focus Copy.
    Property(IconKind, &'static str, String),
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
    Field,
    Disclosure(bool),
    Banned(Device, String),
    Back(String),
    Device {
        account: String,
        device: Device,
        waiting: bool,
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

pub(super) fn device_name(device: Device) -> String {
    match device {
        Device::ZeroTier(node) => format!("{node:010x}"),
        Device::Mac(mac) => mac.map(|b| format!("{b:02X}")).join(":"),
        Device::Ip(ip) => ip.to_string(),
    }
}

fn names(sharing: &Sharing) -> String {
    let names: Vec<_> = sharing
        .members()
        .iter()
        .map(|(account, _)| sharing.display(account).to_owned())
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
            let name = sharing
                .here
                .as_ref()
                .map_or("this network", |h| h.name.as_str());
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

fn main(sharing: &Sharing) -> Vec<Line> {
    let mut lines = Vec::new();
    let status = sharing.status.as_ref().expect("inspected");
    let name = sharing.share_name().unwrap_or_default();
    let smb = address(&status.host, name).unwrap_or_default();
    if sharing.shared() {
        lines.push(Line::Property(IconKind::Plug, "Address", smb.clone()));
    }
    lines.push(Line::Available(
        sharing.available_label(&sharing.availability()),
    ));
    if let Some(here) = &sharing.here
        && sharing.shared()
        && !sharing.trusted(&here.network)
        && sharing.availability() == Availability::Private
    {
        lines.push(Line::Here(here.name.clone(), false, here.wifi));
        lines.push(Line::Caption(
            "Not shared here. Private networks still reach it.".into(),
        ));
    }
    lines.push(Line::Group("People"));
    for (account, access) in sharing.members() {
        let person = sharing.person(&account);
        let waiting = sharing.waiting(&account).len();
        let note = match person {
            Some(p) if p.disabled => "Blocked",
            _ if waiting == 1 => "1 new device",
            _ if waiting > 1 => "New devices",
            _ => "",
        };
        let issued = sharing.issued.as_ref().filter(|i| i.account == account);
        let display = sharing.display(&account).to_owned();
        lines.push(Line::Person {
            account,
            name: display.clone(),
            note,
            access,
        });
        if let Some(issued) = issued {
            lines.push(Line::Secret(issued.password.clone()));
            lines.push(Line::Caption(format!(
                "Send {display} the address and this password."
            )));
        }
    }
    lines.push(if sharing.name.is_some() {
        Line::Field
    } else {
        Line::Add
    });
    lines.push(Line::Disclosure(sharing.details));
    if sharing.details {
        details(sharing, &mut lines, smb);
    }
    lines
}

fn details(sharing: &Sharing, lines: &mut Vec<Line>, smb: String) {
    if let Some(here) = sharing
        .here
        .as_ref()
        .filter(|_| !lines.iter().any(|l| matches!(l, Line::Here(..))))
    {
        let private = sharing.trusted(&here.network);
        lines.push(Line::Here(here.name.clone(), private, here.wifi));
    }
    let status = sharing.status.as_ref().expect("inspected");
    let windows = format!(
        "\\\\{}\\{}",
        status.host,
        sharing.share_name().unwrap_or_default()
    );
    if !sharing.shared() {
        return;
    }
    lines.push(Line::Property(IconKind::Plug, "Name", smb));
    lines.push(Line::Property(IconKind::Window, "Windows", windows));
    let banned = &status.people.banned;
    if !banned.is_empty() {
        lines.push(Line::Group("Blocked devices"));
    }
    for entry in banned {
        if let Some(device) = Device::parse(&entry.key) {
            lines.push(Line::Banned(
                device,
                super::menus::when(&sharing.zone, entry.at),
            ));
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
    for &device in pins.into_iter().flatten() {
        lines.push(Line::Device {
            account: account.into(),
            device,
            waiting: false,
        });
    }
    for device in sharing.waiting(account) {
        lines.push(Line::Device {
            account: account.into(),
            device,
            waiting: true,
        });
    }
    lines.push(Line::Caption(if lines.len() == 1 {
        "The first device that signs in is allowed.".into()
    } else {
        "A new device waits until you allow it.".into()
    }));
    lines
}

impl Sharing {
    pub(super) fn waiting(&self, account: &str) -> Vec<Device> {
        self.status
            .as_ref()
            .and_then(|s| s.people.waiting.get(account))
            .cloned()
            .unwrap_or_default()
    }

    pub(super) fn trusted(&self, network: &super::Lan) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.people.trusted.iter().any(|t| &t.network == network))
    }

    pub(super) fn available_label(&self, available: &Availability) -> String {
        match available {
            Availability::Private => "Private networks".into(),
            Availability::All => "All networks".into(),
            Availability::Only(network) => {
                let trusted = self
                    .status
                    .as_ref()
                    .and_then(|s| s.people.trusted.iter().find(|t| &t.network == network));
                let here = self.here.as_ref().filter(|h| &h.network == network);
                let name = trusted
                    .map(|t| t.name.as_str())
                    .or(here.map(|h| h.name.as_str()))
                    .unwrap_or("one network");
                format!("Only {name}")
            }
        }
    }
}
