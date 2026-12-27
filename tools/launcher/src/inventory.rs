//! The bounded input inventory: identities and content digests of every file Cargo may read.

use crate::inputs::{Env, VERSION, digest, identity_among};
use crate::json::{self, Json};
use crate::py::{self, join1};
use crate::realpath::Links;
use crate::{Error, os_error};
use std::collections::HashMap;

pub struct Inventory<'a> {
    pub files: Vec<(Vec<u8>, Json)>,
    index: HashMap<Vec<u8>, usize>,
    pub directories: Vec<(Vec<u8>, Json)>,
    pub absent: Vec<Vec<u8>>,
    prior: HashMap<&'a [u8], &'a Json>,
    pending: Vec<bool>,
    links: Links,
}

impl<'a> Inventory<'a> {
    pub fn new(previous: Option<&'a Json>) -> Self {
        let prior = previous
            .and_then(|state| state.get("files"))
            .and_then(Json::as_obj)
            .map(|fields| {
                fields
                    .iter()
                    .map(|(path, record)| (&path[..], record))
                    .collect()
            })
            .unwrap_or_default();
        Inventory {
            files: Vec::new(),
            index: HashMap::new(),
            directories: Vec::new(),
            absent: Vec::new(),
            prior,
            pending: Vec::new(),
            links: Links::default(),
        }
    }

    pub fn file(&mut self, path: &[u8]) -> Result<(), Error> {
        if !py::lexists(path) {
            self.absent.push(path.to_vec());
            return Ok(());
        }
        let value =
            identity_among(path, &mut self.links).map_err(|error| os_error(&error, path))?;
        let old = self.prior.get(path).and_then(|record| record.as_arr());
        let reused = match old {
            Some([recorded, content]) if *recorded == value => Some(content.clone()),
            _ => None,
        };
        let slot = match self.index.get(path) {
            Some(slot) => *slot,
            None => {
                self.files.push((path.to_vec(), Json::Null));
                self.index.insert(path.to_vec(), self.files.len() - 1);
                self.files.len() - 1
            }
        };

        self.pending.resize(self.files.len(), false);
        self.pending[slot] = false;
        let content = match reused {
            Some(content) => content,
            None if !py::isfile(path) => Json::Null,
            None => {
                self.pending[slot] = true;
                Json::Null
            }
        };
        self.files[slot].1 = Json::Arr(vec![value, content]);
        Ok(())
    }

    pub fn directory(&mut self, path: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
        if !py::isdir(path) {
            self.absent.push(path.to_vec());
            return Ok(Vec::new());
        }
        let names = py::listdir(path).map_err(|error| os_error(&error, path))?;
        let value =
            identity_among(path, &mut self.links).map_err(|error| os_error(&error, path))?;
        let record = Json::Arr(vec![value, Json::strs(&names)]);
        match self.directories.iter_mut().find(|(known, _)| known == path) {
            Some(slot) => slot.1 = record,
            None => self.directories.push((path.to_vec(), record)),
        }
        Ok(names)
    }

    pub fn tree(&mut self, path: &[u8]) -> Result<(), Error> {
        self.walk(path, &mut Vec::new())
    }

    fn walk(&mut self, path: &[u8], ancestors: &mut Vec<Vec<u8>>) -> Result<(), Error> {
        let resolved = self
            .links
            .realpath(path)
            .map_err(|error| os_error(&error, path))?;
        if ancestors.contains(&resolved) {
            return Err(Error::Fail("cyclic launcher input directory".into()));
        }
        ancestors.push(resolved);
        for name in self.directory(path)? {
            let child = join1(path, &name);
            if py::isdir(&child) {
                self.walk(&child, ancestors)?;
            } else {
                self.file(&child)?;
            }
        }
        ancestors.pop();
        Ok(())
    }

    /// Hash every new or changed regular file, in parallel.
    pub fn finish(&mut self) -> Result<(), Error> {
        let paths: Vec<(usize, Vec<u8>)> = self
            .pending
            .drain(..)
            .enumerate()
            .filter_map(|(slot, pending)| pending.then_some(slot))
            .map(|slot| (slot, self.files[slot].0.clone()))
            .collect();
        for (slot, content) in crate::hash::files(&paths)? {
            if let Json::Arr(record) = &mut self.files[slot].1 {
                record[1] = Json::str(content);
            }
        }
        Ok(())
    }

    pub fn files_json(&self) -> Json {
        Json::Obj(self.files.clone())
    }

    pub fn directories_json(&self) -> Json {
        Json::Obj(self.directories.clone())
    }

    pub fn absent_json(&self) -> Json {
        let mut absent = self.absent.clone();
        json::py_sort(&mut absent);
        absent.dedup();
        Json::strs(absent)
    }
}

/// Repository, registry and compiler inputs of `tool`, keyed for the stamp.
pub fn snapshot(
    root: &[u8],
    tool: &str,
    environment: &Env,
    compiler: &Json,
    previous: Option<&Json>,
    parts: &[(String, String)],
) -> Result<Json, Error> {
    let mut inventory = Inventory::new(previous);
    let local = crate::inventory_scan::scan(&mut inventory, root, environment, compiler, parts)?;
    inventory.finish()?;
    let mut codes = Json::obj();
    for (name, paths) in &local {
        let entries: Vec<Json> = paths
            .iter()
            .filter(|path| !path.ends_with(b"/Cargo.toml"))
            .map(|path| {
                let record = inventory.files[inventory.index[&path[..]]]
                    .1
                    .as_arr()
                    .map(<[Json]>::to_vec)
                    .unwrap_or_default();
                let links = record[0]
                    .as_arr()
                    .map(|items| items.iter().skip(6).take(2).cloned().collect());
                Json::Arr(vec![
                    Json::str(path),
                    record[1].clone(),
                    Json::Arr(links.unwrap_or_default()),
                ])
            })
            .collect();
        codes.set(
            name,
            Json::str(digest(&Json::Arr(vec![
                Json::str(root),
                Json::Arr(entries),
            ]))),
        );
    }

    let mut combined: Vec<Json> = parts
        .iter()
        .map(|(name, _)| codes.get(name).cloned().unwrap_or(Json::Null))
        .collect();
    // Cargo fingerprints the linker path. Bind the executable to the script
    // and the tools behind it as well, even when Cargo reports a fresh link.
    for (path, record) in &inventory.files {
        if matches!(
            py::basename(path),
            b"mold-linker" | b"cc" | b"wild" | b"mold"
        ) {
            combined.push(Json::Arr(vec![Json::str(path), record.clone()]));
        }
    }

    codes.set(tool, Json::str(digest(&Json::Arr(combined))));
    let mut state = Json::obj();
    state.set("tool", Json::str(tool));
    state.set("version", Json::Int(VERSION));
    state.set("root", Json::str(root));
    state.set("environment", Json::str(digest(&environment.json())));
    state.set("files", inventory.files_json());
    state.set("directories", inventory.directories_json());
    state.set("absent", inventory.absent_json());
    state.set("codes", codes);
    let components = parts
        .iter()
        .map(|(name, path)| (name.as_bytes().to_vec(), Json::str(path)));
    state.set("components", Json::Obj(components.collect()));
    state.set("compiler", compiler.clone());
    state.set("routes", crate::inputs::routes(root, environment));
    Ok(state)
}
