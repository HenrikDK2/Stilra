//! `restrict withdraw PATH` ends the caller's shares at PATH and below it and
//! removes the people who had nothing else; `restrict prune` ends the shares
//! whose folder is gone. Both only take access away, so they need no
//! administrator, and neither ever gives access back: a step that fails is
//! reported, the steps after it still run, and running the operation again
//! finishes the job. PATH is compared as text, because its folder may be gone.
use crate::{access, person, reconcile, sessions, state, units};
use std::path::Path;
use stilra_samba_admin::{
    Error, FILE, encode,
    folder::{Place, Record, Standing, within},
    people::{Permission, Person},
    records,
    runtime::{self, Fault},
};

/// What the operations change, in the order they change it.
trait System {
    fn save_people(&mut self, people: &[Person]) -> Result<(), Error>;
    fn save_shares(&mut self, shares: &[Record]) -> Result<(), Error>;
    /// Name the shares about to end, for this run or the next one to close.
    fn announce(&mut self, shares: &[String]) -> Result<(), Error>;
    /// Drop everyone connected to an announced share.
    fn end_sessions(&mut self) -> Result<(), Error>;
    /// Remove a person's password, account and devices.
    fn erase(&mut self, person: &Person) -> Result<(), Error>;
    /// Keep recorded attempts only for `shares` of `owner`.
    fn keep_attempts(&mut self, owner: u32, shares: &[String]) -> Result<(), Error>;
    /// Networks and firewall follow what is still shared, by anyone.
    fn settle(&mut self, shared: bool) -> Result<(), Error>;
}

struct Owner<'a> {
    uid: u32,
    login: &'a str,
}

/// Remembers the first failure while the remaining steps run.
#[derive(Default)]
struct Outcome(Option<Error>);

impl Outcome {
    fn note(&mut self, step: &str, result: Result<(), Error>) {
        if let Err(error) = result {
            eprintln!("stilra-samba-admin: could not {step}: {error:?}");
            self.0.get_or_insert(error);
        }
    }

    fn result(self) -> Result<(), Error> {
        self.0.map_or(Ok(()), Err)
    }
}

/// End the shares `ends` selects. `false` for a share that stays.
fn end_shares(
    owner: &Owner<'_>,
    records: Vec<Record>,
    ends: impl Fn(&Record) -> bool,
) -> (Vec<Record>, Vec<Record>) {
    records
        .into_iter()
        .partition(|r| !(r.export.owner == owner.login && ends(r)))
}

/// Leave only `kept` in shares.conf.
fn save(kept: &[Record], ended: &[Record], system: &mut impl System) -> Result<(), Error> {
    let names: Vec<_> = ended.iter().map(|r| r.export.name.clone()).collect();
    if !names.is_empty() {
        system.announce(&names)?;
    }
    system.save_shares(kept)
}

/// After shares.conf, also for what an earlier run left open.
fn close(owner: &Owner<'_>, kept: &[Record], outcome: &mut Outcome, system: &mut impl System) {
    outcome.note("end the connections", system.end_sessions());
    let theirs: Vec<_> = kept
        .iter()
        .filter(|r| r.export.owner == owner.login)
        .map(|r| r.export.name.to_lowercase())
        .collect();
    outcome.note(
        "forget the attempts",
        system.keep_attempts(owner.uid, &theirs),
    );
}

fn withdraw(
    owner: &Owner<'_>,
    scope: &Path,
    records: Vec<Record>,
    people: Vec<Person>,
    system: &mut impl System,
) -> Result<(), Error> {
    let (kept, ended) = end_shares(owner, records, |r| r.export.path.starts_with(scope));
    let listed = |shares: &[Record], person: &Person| {
        shares
            .iter()
            .position(|r| r.export.people().contains(&person.account))
    };
    // People who lose their last share wait for its folder again. Samba
    // refuses them from here on, and if a later step fails they are still
    // found by the folder they wait for.
    let mut marked = people.clone();
    for person in marked.iter_mut().filter(|p| p.owner == owner.uid) {
        if let Some(index) = listed(&ended, person)
            && listed(&kept, person).is_none()
        {
            let share = &ended[index].export;
            person.pending = share.path.to_str().map(Into::into);
            person.permission = if share.writers.contains(&person.account) {
                Permission::Edit
            } else {
                Permission::View
            };
        }
    }
    if marked != people {
        system.save_people(&marked)?;
    }
    let mut outcome = Outcome::default();
    if !ended.is_empty()
        && let Err(error) = save(&kept, &ended, system)
    {
        // Nothing ended, so nobody loses access either.
        if marked != people {
            outcome.note("restore the people", system.save_people(&people));
        }
        return Err(error);
    }
    close(owner, &kept, &mut outcome, system);
    let leaving = |person: &Person| {
        person.owner == owner.uid
            && listed(&kept, person).is_none()
            && person
                .pending
                .as_deref()
                .is_some_and(|folder| Path::new(folder).starts_with(scope))
    };
    let before = marked.len();
    marked.retain(|person| {
        if !leaving(person) {
            return true;
        }
        let erased = system.erase(person);
        let failed = erased.is_err();
        outcome.note("remove a person", erased);
        failed
    });
    if marked.len() != before {
        outcome.note("save the people", system.save_people(&marked));
    }
    outcome.note("settle the services", system.settle(!kept.is_empty()));
    outcome.result()
}

/// People keep their account: the folder may only have a new name, and the
/// owner may share it with them again. `standing` also tells which older
/// entries can now record their folder, which `place` reads.
fn prune(
    owner: &Owner<'_>,
    mut records: Vec<Record>,
    standing: impl Fn(&Record) -> Standing,
    place: impl Fn(&Record) -> Option<Place>,
    system: &mut impl System,
) -> Result<(), Error> {
    let mut adopted = false;
    for record in &mut records {
        if record.export.owner == owner.login && standing(record) == Standing::Unrecorded {
            record.place = place(record);
            adopted |= record.place.is_some();
        }
    }
    let (kept, ended) = end_shares(owner, records, |r| standing(r) == Standing::Gone);
    if !ended.is_empty() || adopted {
        save(&kept, &ended, system)?;
    }
    let mut outcome = Outcome::default();
    close(owner, &kept, &mut outcome, system);
    if !ended.is_empty() || kept.is_empty() {
        outcome.note("settle the services", system.settle(!kept.is_empty()));
    }
    outcome.result()
}

/// Replacing a file can fail after the new one is in place, while its folder
/// is flushed. Then the shares did end, and everything after must follow.
fn written(result: Result<(), Error>, in_place: impl FnOnce() -> bool) -> Result<(), Error> {
    result.or_else(|error| if in_place() { Ok(()) } else { Err(error) })
}

struct Installed;

impl System for Installed {
    fn save_people(&mut self, people: &[Person]) -> Result<(), Error> {
        person::save(people)
    }

    fn save_shares(&mut self, shares: &[Record]) -> Result<(), Error> {
        let text = encode(shares).ok_or(Error::Invalid)?;
        written(state::replace(Path::new(FILE), &text), || {
            records().is_ok_and(|now| now == shares)
        })
    }

    fn announce(&mut self, shares: &[String]) -> Result<(), Error> {
        sessions::announce(shares)
    }

    fn end_sessions(&mut self) -> Result<(), Error> {
        sessions::end()
    }

    fn erase(&mut self, person: &Person) -> Result<(), Error> {
        person::erase(person)
    }

    fn keep_attempts(&mut self, owner: u32, shares: &[String]) -> Result<(), Error> {
        access::keep_attempts(owner, shares)
    }

    fn settle(&mut self, shared: bool) -> Result<(), Error> {
        if shared {
            return units::refresh_guard();
        }
        if !units::started() {
            return Ok(());
        }
        let stopped = units::sync(false);
        runtime::record(stopped.err()).map_err(|_| Error::Failed)?;
        stopped.map_err(|_: Fault| Error::Failed)
    }
}

/// Runs without Samba's own checks: access must end even when its settings
/// don't validate. The caller chooses nothing but PATH.
pub(super) fn run(uid: u32, login: &str, home: &Path, args: &[String]) -> Result<(), Error> {
    let owner = Owner { uid, login };
    let records = records().map_err(|_| Error::Unavailable)?;
    let result = match args {
        [op, path] if op == "withdraw" => {
            within(home, path)?;
            let people = person::load()?;
            withdraw(&owner, Path::new(path), records, people, &mut Installed)
        }
        [op] if op == "prune" => prune(
            &owner,
            records,
            |r| r.standing(uid, home),
            |r| Place::read(uid, &r.export.path, home).ok(),
            &mut Installed,
        ),
        _ => return Err(Error::Invalid),
    };
    // The owner sees what ended even when a step failed.
    result.and(reconcile::republish())
}

#[cfg(test)]
mod tests;
