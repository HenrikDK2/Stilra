//! People invited for a folder before it was shared keep the permission
//! chosen for them. When a share of that folder lists them, it decides
//! whether they view or edit.
use super::{Export, people::Person};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Permission {
    #[default]
    View,
    Edit,
}

impl Permission {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "view" => Some(Self::View),
            "edit" => Some(Self::Edit),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Edit => "edit",
        }
    }
}

/// Put the pending people `share` lists for their own folder into readers
/// or writers by their chosen permission. `people` are the share owner's.
pub fn place(share: &mut Export, people: &[Person]) {
    for person in people {
        if person.pending.as_deref() != share.path.to_str()
            || !share.people().contains(&person.account)
        {
            continue;
        }
        share.readers.retain(|a| a != &person.account);
        share.writers.retain(|a| a != &person.account);
        match person.permission {
            Permission::View => share.readers.push(person.account.clone()),
            Permission::Edit => share.writers.push(person.account.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Availability;

    fn person(account: &str, pending: Option<&str>, permission: Permission) -> Person {
        Person {
            account: account.into(),
            name: "Anna".into(),
            owner: 1000,
            uid: 60706,
            disabled: false,
            pending: pending.map(Into::into),
            permission,
        }
    }

    #[test]
    fn listed_pending_people_get_their_chosen_permission_on_their_folder_only() {
        let mut share = Export {
            owner: "alex".into(),
            name: "Photos".into(),
            path: "/home/alex/Photos".into(),
            readers: vec!["anna-k7f3".into(), "carl-2222".into()],
            writers: vec!["bob-2222".into()],
            available: Availability::Private,
        };
        let people = [
            person("anna-k7f3", Some("/home/alex/Photos"), Permission::Edit),
            person("bob-2222", Some("/home/alex/Photos"), Permission::View),
            person("carl-2222", Some("/home/alex/Other"), Permission::Edit),
            person("dora-2222", Some("/home/alex/Photos"), Permission::Edit),
        ];
        place(&mut share, &people);
        assert_eq!(share.readers, ["carl-2222", "bob-2222"]);
        assert_eq!(share.writers, ["anna-k7f3"]);
        assert_eq!(Permission::parse("edit"), Some(Permission::Edit));
        assert_eq!(
            Permission::parse(Permission::View.text()),
            Some(Permission::View)
        );
        assert_eq!(Permission::parse("write"), None);
    }
}
