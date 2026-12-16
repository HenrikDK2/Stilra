//! Share-only accounts. One per person an owner invites: no shell, no home,
//! locked for every login service. Stilra picks the account name and the
//! password, so neither is guessable from the person's display name.
use stilra_json::{Dict, Style, Value, dumps, parse};

pub use super::pending::Permission;

pub const PEOPLE: &str = "/var/lib/stilra-samba/people.json";
/// Between the dynamic greeter users and `DynamicUser=` ranges. systemd
/// documents 60706–61183 as unassigned; the helper still checks NSS.
pub const UIDS: std::ops::RangeInclusive<u32> = 60706..=61183;
/// Letters and digits that survive being read aloud or retyped.
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const SUFFIX: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// Four groups of five from 55 symbols: about 115 bits.
pub const PASSWORD_GROUPS: usize = 4;
pub const PASSWORD_GROUP: usize = 5;
pub const MAX_PEOPLE: usize = 256;
/// `pdbedit -c` values. pdbedit sets only the [NDHLX] flags and refuses any
/// other, such as `U`; it keeps the account type itself.
pub const DISABLE: &str = "[D]";
/// Clears the disable and lockout flags.
pub const ENABLE: &str = "[]";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Person {
    pub account: String,
    pub name: String,
    pub owner: u32,
    pub uid: u32,
    pub disabled: bool,
    /// Invited for this folder before it was shared. Samba refuses the
    /// account until a share lists the person.
    pub pending: Option<String>,
    /// While pending: what a share of that folder gives them. Shares decide
    /// for everyone else, so it is `View` once they are active.
    pub permission: Permission,
}

/// An absolute folder path that fits one line of state.
pub fn folder_path(path: &str) -> bool {
    path.starts_with('/') && path.len() <= 4096 && !path.chars().any(char::is_control)
}

pub fn display_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && name.chars().count() <= 64
        && !name.chars().any(char::is_control)
}

/// `anna-k7f3`: a readable stem plus a random suffix.
pub fn account_name(display: &str, random: &[u8; 4]) -> String {
    let stem: String = display
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .take(12)
        .collect();
    let stem = if stem.is_empty() { "person" } else { &stem };
    let suffix: String = random
        .iter()
        .map(|b| SUFFIX[*b as usize % SUFFIX.len()] as char)
        .collect();
    format!("{stem}-{suffix}")
}

pub fn generated_account(name: &str) -> bool {
    let Some((stem, suffix)) = name.rsplit_once('-') else {
        return false;
    };
    (1..=12).contains(&stem.len())
        && stem.bytes().all(|b| b.is_ascii_lowercase())
        && suffix.len() == 4
        && suffix.bytes().all(|b| SUFFIX.contains(&b))
}

/// Rejection sampling keeps every symbol equally likely.
pub fn password(mut random: impl FnMut() -> u8) -> String {
    let limit = (256 / ALPHABET.len() * ALPHABET.len()) as u8;
    let mut groups = Vec::with_capacity(PASSWORD_GROUPS);
    for _ in 0..PASSWORD_GROUPS {
        let mut group = String::with_capacity(PASSWORD_GROUP);
        while group.len() < PASSWORD_GROUP {
            let byte = random();
            if byte < limit {
                group.push(ALPHABET[byte as usize % ALPHABET.len()] as char);
            }
        }
        groups.push(group);
    }
    groups.join("-")
}

impl Person {
    pub fn valid(&self) -> bool {
        generated_account(&self.account)
            && display_name(&self.name)
            && UIDS.contains(&self.uid)
            && (1000..60000).contains(&self.owner)
            && self.pending.as_deref().is_none_or(folder_path)
            && (self.pending.is_some() || self.permission == Permission::View)
    }

    fn value(&self) -> Value {
        let mut row = Dict::new();
        row.insert("account", Value::Str(self.account.clone()));
        row.insert("name", Value::Str(self.name.clone()));
        row.insert("owner", Value::Int(self.owner.into()));
        row.insert("uid", Value::Int(self.uid.into()));
        row.insert("disabled", Value::Bool(self.disabled));
        if let Some(folder) = &self.pending {
            row.insert("pending", Value::Str(folder.clone()));
            row.insert("permission", Value::Str(self.permission.text().into()));
        }
        Value::Dict(row)
    }

    fn from_value(row: &Value) -> Option<Self> {
        let Value::Dict(dict) = row else { return None };
        let number = |key| u32::try_from(row.get(key).as_i64()?).ok();
        let person = Self {
            account: row.get("account").as_str()?.into(),
            name: row.get("name").as_str()?.into(),
            owner: number("owner")?,
            uid: number("uid")?,
            disabled: matches!(row.get("disabled"), Value::Bool(true)),
            pending: match row.get("pending") {
                Value::Null => None,
                folder => Some(folder.as_str()?.into()),
            },
            // Invitations from before permissions were kept view.
            permission: match row.get("permission") {
                Value::Null => Permission::View,
                text => Permission::parse(text.as_str()?)?,
            },
        };
        let stored = !matches!(row.get("permission"), Value::Null);
        let fields = 5 + usize::from(person.pending.is_some()) + usize::from(stored);
        (dict.len() == fields && matches!(row.get("disabled"), Value::Bool(_)) && person.valid())
            .then_some(person)
    }

    /// systemd JSON user record. `locked` refuses every PAM login. The display
    /// name stays out: user records are world-readable.
    pub fn user_record(&self, gid: u32, shell: &str) -> String {
        let mut row = Dict::new();
        row.insert("userName", Value::Str(self.account.clone()));
        row.insert("uid", Value::Int(self.uid.into()));
        row.insert("gid", Value::Int(gid.into()));
        row.insert("homeDirectory", Value::Str("/var/empty".into()));
        row.insert("shell", Value::Str(shell.into()));
        row.insert("locked", Value::Bool(true));
        let mut privileged = Dict::new();
        privileged.insert("hashedPassword", Value::List(vec![Value::Str("!*".into())]));
        row.insert("privileged", Value::Dict(privileged));
        dumps(&Value::Dict(row), Style::Indent) + "\n"
    }
}

pub fn encode(people: &[Person]) -> Option<String> {
    Some(dumps(&to_value(people)?, Style::Indent) + "\n")
}

pub fn to_value(people: &[Person]) -> Option<Value> {
    let mut accounts = std::collections::BTreeSet::new();
    let mut uids = std::collections::BTreeSet::new();
    if people.len() > MAX_PEOPLE
        || !people
            .iter()
            .all(|p| p.valid() && accounts.insert(&p.account) && uids.insert(p.uid))
    {
        return None;
    }
    Some(Value::List(people.iter().map(Person::value).collect()))
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Person>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    from_value(&parse(bytes).ok()?)
}

pub fn from_value(value: &Value) -> Option<Vec<Person>> {
    let Value::List(rows) = value else {
        return None;
    };
    let people = rows
        .iter()
        .map(Person::from_value)
        .collect::<Option<Vec<_>>>()?;
    to_value(&people)?;
    Some(people)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anna() -> Person {
        Person {
            account: "anna-k7f3".into(),
            name: "Anna".into(),
            owner: 1000,
            uid: 60706,
            disabled: false,
            pending: None,
            permission: Permission::View,
        }
    }

    #[test]
    fn names_are_generated_and_hard_to_guess() {
        assert_eq!(account_name("Anna Åberg", &[0, 1, 2, 3]), "annaberg-abcd");
        assert_eq!(account_name("李", &[30, 31, 62, 255]), "person-9aah");
        for name in ["anna-k7f3", "person-2222"] {
            assert!(generated_account(name));
        }
        for name in [
            "anna",
            "root",
            "anna-k7f",
            "Anna-k7f3",
            "anna-k7f1",
            "-k7f3",
            "a1-k7f3",
        ] {
            assert!(!generated_account(name), "{name}");
        }
        assert!(!display_name(" Anna"));
        assert!(!display_name("A\nB"));
        assert!(display_name("Anna Åberg"));
    }

    #[test]
    fn passwords_use_every_symbol_evenly_and_have_the_documented_shape() {
        let mut bytes = (0..=255u8).cycle();
        let text = password(|| bytes.next().unwrap());
        assert_eq!(text.len(), PASSWORD_GROUPS * (PASSWORD_GROUP + 1) - 1);
        assert_eq!(text.split('-').count(), PASSWORD_GROUPS);
        assert!(
            text.split('-')
                .all(|g| g.bytes().all(|b| ALPHABET.contains(&b)))
        );
        // Bytes above the largest multiple of the alphabet are discarded.
        let mut high = [255u8, 0].into_iter().cycle();
        assert!(password(|| high.next().unwrap()).starts_with("aaaaa"));
    }

    #[expect(
        clippy::redundant_clone,
        reason = "perf-ok: security code left unchanged; clone kept as reviewed"
    )]
    #[test]
    fn records_round_trip_and_reject_duplicates_or_foreign_ranges() {
        let people = vec![anna()];
        let text = encode(&people).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(people.clone()));
        assert_eq!(decode(b""), Some(Vec::new()));
        let mut twin = anna();
        twin.uid += 1;
        assert!(encode(&[anna(), twin]).is_none());
        for change in [
            |p: &mut Person| p.uid = 1000,
            |p: &mut Person| p.owner = 0,
            |p: &mut Person| p.account = "alex".into(),
        ] {
            let mut bad = anna();
            change(&mut bad);
            assert!(encode(&[bad]).is_none());
        }
        assert!(decode(text.replace("false", "0").as_bytes()).is_none());
        let waiting = Person {
            pending: Some("/home/alex/Photos".into()),
            ..anna()
        };
        let text = encode(std::slice::from_ref(&waiting)).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(vec![waiting.clone()]));
        assert!(decode(text.replace("/home", "home").as_bytes()).is_none());
        let record = anna().user_record(990, "/run/current-system/sw/bin/nologin");
        let parsed = parse(record.as_bytes()).unwrap();
        assert_eq!(parsed.get("locked"), &Value::Bool(true));
        assert_eq!(parsed.get("homeDirectory").as_str(), Some("/var/empty"));
        assert!(!record.contains("Anna"));
    }

    #[test]
    fn a_pending_person_keeps_the_chosen_permission_and_older_records_view() {
        let editor = Person {
            pending: Some("/home/alex/Photos".into()),
            permission: Permission::Edit,
            ..anna()
        };
        let text = encode(std::slice::from_ref(&editor)).unwrap();
        assert!(text.contains("\"edit\""));
        assert_eq!(decode(text.as_bytes()), Some(vec![editor.clone()]));
        let Ok(Value::List(mut rows)) = parse(text.as_bytes()) else {
            panic!("not a list");
        };
        let Value::Dict(row) = &mut rows[0] else {
            panic!("not a record");
        };
        row.remove("permission");
        let older = from_value(&Value::List(rows)).unwrap();
        assert_eq!(older[0].permission, Permission::View);
        assert!(decode(text.replace("\"edit\"", "\"own\"").as_bytes()).is_none());
        // Active people carry no permission of their own.
        assert!(
            encode(&[Person {
                pending: None,
                ..editor
            }])
            .is_none()
        );
        assert!(!encode(&[anna()]).unwrap().contains("permission"));
    }
}
