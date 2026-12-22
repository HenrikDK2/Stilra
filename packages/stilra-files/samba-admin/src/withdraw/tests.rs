use super::*;
use stilra_samba_admin::{Availability, Export, folder::Identity};

const ALEX: Owner<'static> = Owner {
    uid: 1000,
    login: "alex",
};
const ANNA: &str = "anna-2222";
const BOB: &str = "bob-2222";
const CARL: &str = "carl-2222";
const DORA: &str = "dora-2222";

/// Everything the operations may change, and the step that fails.
#[derive(Clone, Default)]
struct Fake {
    shares: Vec<Record>,
    people: Vec<Person>,
    /// Shares someone still has open.
    open: Vec<String>,
    closing: Vec<String>,
    accounts: Vec<String>,
    attempts: Vec<String>,
    running: bool,
    log: Vec<&'static str>,
    failing: Option<usize>,
    /// Every step from here on does nothing.
    killed: Option<usize>,
}

impl Fake {
    /// Counts every step; the chosen one fails without doing anything.
    fn step(&mut self, name: &'static str) -> Result<(), Error> {
        self.log.push(name);
        let step = self.log.len() - 1;
        if self.failing == Some(step) || self.killed.is_some_and(|last| step >= last) {
            return Err(Error::Failed);
        }
        Ok(())
    }

    fn withdraw(&mut self, scope: &str) -> Result<(), Error> {
        let (shares, people) = (self.shares.clone(), self.people.clone());
        withdraw(&ALEX, Path::new(scope), shares, people, self)
    }

    fn paths(&self) -> Vec<&str> {
        self.shares
            .iter()
            .map(|r| r.export.path.to_str().unwrap())
            .collect()
    }
}

impl System for Fake {
    fn save_people(&mut self, people: &[Person]) -> Result<(), Error> {
        self.step("people")?;
        self.people = people.to_vec();
        Ok(())
    }
    fn save_shares(&mut self, shares: &[Record]) -> Result<(), Error> {
        self.step("shares")?;
        self.shares = shares.to_vec();
        Ok(())
    }
    fn announce(&mut self, shares: &[String]) -> Result<(), Error> {
        self.step("announce")?;
        self.closing.extend(shares.iter().cloned());
        Ok(())
    }
    fn end_sessions(&mut self) -> Result<(), Error> {
        self.step("sessions")?;
        let closing = std::mem::take(&mut self.closing);
        self.open.retain(|s| !closing.contains(s));
        Ok(())
    }
    fn erase(&mut self, person: &Person) -> Result<(), Error> {
        self.step("erase")?;
        self.accounts.retain(|a| *a != person.account);
        Ok(())
    }
    fn keep_attempts(&mut self, _: u32, shares: &[String]) -> Result<(), Error> {
        self.step("attempts")?;
        self.attempts.retain(|a| shares.contains(a));
        Ok(())
    }
    fn settle(&mut self, shared: bool) -> Result<(), Error> {
        self.step("settle")?;
        self.running &= shared;
        Ok(())
    }
}

fn share(owner: &str, path: &str, readers: &[&str], writers: &[&str]) -> Record {
    let list = |names: &[&str]| names.iter().map(|s| s.to_string()).collect();
    Record {
        export: Export {
            owner: owner.into(),
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            readers: list(readers),
            writers: list(writers),
            available: Availability::All,
        },
        place: None,
    }
}

fn person(account: &str, owner: u32, pending: Option<&str>) -> Person {
    Person {
        account: account.into(),
        name: "Someone".into(),
        owner,
        uid: 60706,
        disabled: false,
        pending: pending.map(Into::into),
        permission: Permission::View,
    }
}

/// Alex shares two folders in Trip and one beside it. Anna only sees Trip,
/// Bob is also on Trip2, Carl waits for a folder in Trip, Dora is Erik's.
fn everything() -> Fake {
    let shares = vec![
        share("alex", "/home/alex/Trip", &[ANNA], &[BOB]),
        share("alex", "/home/alex/Trip/Day1", &[], &[ANNA]),
        share("alex", "/home/alex/Trip2", &[BOB], &[]),
        share("erik", "/home/erik/Film", &[DORA], &[]),
    ];
    Fake {
        open: shares.iter().map(|r| r.export.name.clone()).collect(),
        attempts: vec!["trip".into(), "day1".into(), "trip2".into()],
        accounts: [ANNA, BOB, CARL, DORA].map(Into::into).to_vec(),
        people: vec![
            person(ANNA, 1000, None),
            person(BOB, 1000, None),
            person(CARL, 1000, Some("/home/alex/Trip/Day2")),
            person(DORA, 1001, None),
        ],
        shares,
        running: true,
        ..Fake::default()
    }
}

#[test]
fn a_folder_and_everything_below_it_ends_with_the_people_who_had_nothing_else() {
    let mut fake = everything();
    assert_eq!(fake.withdraw("/home/alex/Trip"), Ok(()));
    assert_eq!(fake.paths(), ["/home/alex/Trip2", "/home/erik/Film"]);
    assert_eq!(fake.accounts, [BOB, DORA]);
    let left: Vec<_> = fake.people.iter().map(|p| p.account.as_str()).collect();
    assert_eq!(left, [BOB, DORA]);
    assert_eq!(fake.people[0].pending, None);
    assert_eq!(fake.attempts, ["trip2"]);
    assert!(fake.running, "Trip2 stays shared");
    // Nothing else is found the second time.
    fake.log.clear();
    assert_eq!(fake.withdraw("/home/alex/Trip"), Ok(()));
    assert_eq!(fake.log, ["sessions", "attempts", "settle"]);
}

#[test]
fn access_ends_before_anything_is_cleaned_up() {
    let mut fake = everything();
    fake.withdraw("/home/alex/Trip/Day1").unwrap();
    // Anna is still on Trip, so nobody leaves.
    assert_eq!(
        fake.log,
        ["announce", "shares", "sessions", "attempts", "settle"]
    );
    assert_eq!(fake.accounts.len(), 4);
    let mut fake = everything();
    fake.withdraw("/home/alex/Trip").unwrap();
    assert_eq!(
        fake.log,
        [
            "people", "announce", "shares", "sessions", "attempts", "erase", "erase", "people",
            "settle"
        ]
    );
}

#[test]
fn the_last_share_stops_the_services_and_a_neighbour_is_left_alone() {
    let mut fake = Fake {
        shares: vec![share("alex", "/home/alex/Trip", &[ANNA], &[])],
        people: vec![person(ANNA, 1000, None)],
        accounts: vec![ANNA.into()],
        running: true,
        ..Fake::default()
    };
    for other in ["/home/alex/Tri", "/home/alex/Trip/Day1", "/home/erik/Film"] {
        assert_eq!(fake.withdraw(other), Ok(()));
        assert_eq!(fake.paths(), ["/home/alex/Trip"], "{other}");
        assert!(fake.running && fake.accounts.len() == 1);
    }
    assert_eq!(fake.withdraw("/home/alex/Trip"), Ok(()));
    assert!(!fake.running && fake.accounts.is_empty() && fake.people.is_empty());
}

#[test]
fn whichever_step_fails_access_stays_closed_and_a_second_run_finishes() {
    let scope = "/home/alex/Trip";
    let mut clean = everything();
    clean.withdraw(scope).unwrap();
    for failing in 0..clean.log.len() {
        let mut fake = everything();
        fake.failing = Some(failing);
        assert_eq!(fake.withdraw(scope), Err(Error::Failed), "step {failing}");
        let step = clean.log[failing];
        if failing < 3 {
            // Nothing ended yet: the owner still sees the share, and the
            // folder is not deleted.
            assert_eq!(fake.shares, everything().shares, "{step}");
            assert_eq!(fake.people, everything().people, "{step}");
        } else {
            assert_eq!(fake.paths(), ["/home/alex/Trip2", "/home/erik/Film"]);
            // Whoever is still recorded is refused by the connection check.
            let refused = |p: &Person| p.pending.is_some() || p.account != ANNA;
            assert!(fake.people.iter().all(refused), "{step}");
            assert_eq!(fake.log.last(), Some(&"settle"), "{step}");
        }
        fake.failing = None;
        assert_eq!(fake.withdraw(scope), Ok(()), "{step}");
        assert_eq!(fake.shares, clean.shares, "{step}");
        assert_eq!(fake.people, clean.people, "{step}");
        assert_eq!(fake.accounts, clean.accounts, "{step}");
        assert_eq!(fake.open, clean.open, "{step}");
        assert_eq!(fake.attempts, clean.attempts, "{step}");
    }
}

#[test]
fn a_helper_killed_after_any_step_is_finished_by_the_next_one() {
    let scope = "/home/alex/Trip";
    for last in [false, true] {
        let start = || {
            let mut fake = everything();
            if last {
                fake.shares.truncate(2);
                fake.open.truncate(2);
            }
            fake
        };
        let mut clean = start();
        clean.withdraw(scope).unwrap();
        for steps in 0..=clean.log.len() {
            let mut fake = start();
            fake.killed = Some(steps);
            let _ = fake.withdraw(scope);
            fake.killed = None;
            assert_eq!(fake.withdraw(scope), Ok(()), "killed after {steps}");
            assert_eq!(fake.shares, clean.shares, "{steps}");
            assert_eq!(fake.people, clean.people, "{steps}");
            assert_eq!(fake.accounts, clean.accounts, "{steps}");
            assert_eq!(fake.open, clean.open, "{steps}");
            assert_eq!(fake.attempts, clean.attempts, "{steps}");
            assert_eq!(fake.running, clean.running, "{steps}");
        }
    }
}

#[test]
fn prune_ends_only_the_callers_missing_folders_and_keeps_the_people() {
    let gone = |r: &Record| {
        if r.export.name == "Trip" {
            Standing::Gone
        } else {
            Standing::Here
        }
    };
    let mut fake = everything();
    let shares = fake.shares.clone();
    assert_eq!(prune(&ALEX, shares, gone, |_| None, &mut fake), Ok(()));
    assert_eq!(
        fake.paths(),
        [
            "/home/alex/Trip/Day1",
            "/home/alex/Trip2",
            "/home/erik/Film"
        ]
    );
    assert_eq!(fake.people, everything().people);
    assert_eq!(fake.accounts.len(), 4);
    assert_eq!(fake.open, ["Day1", "Trip2", "Film"]);
}

#[test]
fn prune_records_older_folders_and_leaves_what_it_cannot_tell() {
    let mut fake = everything();
    for standing in [Standing::Unknown, Standing::Here] {
        let shares = fake.shares.clone();
        prune(&ALEX, shares, |_| standing, |_| None, &mut fake).unwrap();
        assert_eq!(fake.shares, everything().shares);
        assert_eq!(fake.open.len(), 4);
    }
    let root = Path::new("/");
    let identity = Identity::of(&std::fs::symlink_metadata(root).unwrap());
    let place = Place {
        folder: identity,
        home: identity,
    };
    let standing = |r: &Record| match r.place {
        None => Standing::Unrecorded,
        Some(_) => Standing::Here,
    };
    let shares = fake.shares.clone();
    prune(&ALEX, shares, standing, |_| Some(place), &mut fake).unwrap();
    let recorded: Vec<_> = fake.shares.iter().map(|r| r.place.is_some()).collect();
    assert_eq!(recorded, [true, true, true, false], "Erik's stays as it is");
    assert!(fake.running && fake.open.len() == 4);
}

#[test]
fn a_list_that_was_replaced_counts_even_when_flushing_it_failed() {
    let failed = || Err(Error::Failed);
    assert_eq!(written(Ok(()), || unreachable!()), Ok(()));
    assert_eq!(written(failed(), || true), Ok(()));
    assert_eq!(written(failed(), || false), failed());
}
