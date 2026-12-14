//! Versioned, role-bound and session-bound cumulative document knowledge ledgers.

use super::agent_documents::{self, Document};
use super::agent_manifest_path;
use crate::common::{Result, json::Json};
use std::collections::{BTreeMap, BTreeSet};
use std::str::Chars;

const FIELDS: &[&str] = &["version", "role", "session", "packet_sha256", "documents"];

pub(super) struct Manifest {
    role: String,
    session: String,
    packet_sha256: String,
    documents: BTreeMap<String, String>,
}

fn object<'a>(value: &'a Json, field: &str) -> Result<&'a [(String, Json)]> {
    match value {
        Json::Obj(fields) => Ok(fields),
        _ => Err(format!("agent context: manifest {field} must be an object")),
    }
}

fn string<'a>(value: &'a Json, field: &str) -> Result<&'a str> {
    value
        .get(field)
        .as_str()
        .ok_or_else(|| format!("agent context: manifest {field} must be a string"))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn fields(value: &Json, role: &str, session: &str) -> Result<()> {
    let mut names = BTreeSet::new();

    for (name, _) in object(value, "root")? {
        if !FIELDS.contains(&name.as_str()) || !names.insert(name.as_str()) {
            return Err(format!(
                "agent context: unknown or duplicate manifest field {name:?}"
            ));
        }
    }

    if names.len() != FIELDS.len() || value.get("version").as_f64() != Some(1.0) {
        return Err("agent context: missing fields or unsupported manifest version".into());
    }

    if string(value, "role")? != role || string(value, "session")? != session {
        return Err("agent context: manifest role or session does not match".into());
    }

    if !valid_hash(string(value, "packet_sha256")?) {
        return Err("agent context: invalid manifest packet_sha256".into());
    }

    Ok(())
}

fn document_hashes(value: &Json, role: &str) -> Result<BTreeMap<String, String>> {
    let known = agent_documents::known(role);
    let mut documents = BTreeMap::new();

    for (path, value) in object(value.get("documents"), "documents")? {
        if !known.contains(&path.as_str()) || documents.contains_key(path) {
            return Err(format!(
                "agent context: unknown or duplicate manifest document {path:?}"
            ));
        }

        let hash = value
            .as_str()
            .filter(|value| valid_hash(value))
            .ok_or_else(|| format!("agent context: invalid manifest hash for {path}"))?;
        documents.insert(path.clone(), hash.to_string());
    }

    Ok(documents)
}

fn hex_escape(characters: &mut Chars<'_>) -> Result<u32> {
    let mut value = 0;

    for _ in 0..4 {
        let digit = characters
            .next()
            .and_then(|character| character.to_digit(16))
            .ok_or("agent context: invalid manifest Unicode escape")?;
        value = value * 16 + digit;
    }

    Ok(value)
}

fn escape(characters: &mut Chars<'_>) -> Result<()> {
    match characters.next() {
        Some('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') => return Ok(()),
        Some('u') => {}
        _ => return Err("agent context: invalid manifest JSON escape".into()),
    }

    let code = hex_escape(characters)?;

    if (0xD800..=0xDBFF).contains(&code) {
        if characters.next() != Some('\\')
            || characters.next() != Some('u')
            || !(0xDC00..=0xDFFF).contains(&hex_escape(characters)?)
        {
            return Err("agent context: invalid manifest surrogate pair".into());
        }
    } else if (0xDC00..=0xDFFF).contains(&code) {
        return Err("agent context: unpaired manifest surrogate".into());
    }

    Ok(())
}

// This schema needs two object levels, strings and the integer version 1. Validate that
// subset before the general parser, whose deliberately permissive JSON is used elsewhere.
fn bounded(text: &str) -> Result<()> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut characters = text.chars();

    while let Some(character) = characters.next() {
        if quoted {
            match character {
                '"' => quoted = false,
                '\\' => escape(&mut characters)?,
                '\0'..='\u{1f}' => return Err("agent context: control in manifest string".into()),
                _ => {}
            }
        } else {
            match character {
                '"' => quoted = true,
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '1' | ':' | ',' | ' ' | '\t' | '\r' | '\n' => {}
                _ => return Err("agent context: invalid manifest JSON schema".into()),
            }
        }

        if depth > 2 {
            return Err("agent context: manifest nesting exceeds its schema".into());
        }
    }

    Ok(())
}

impl Manifest {
    pub fn empty(role: &str, session: &str) -> Self {
        Self {
            role: role.to_string(),
            session: session.to_string(),
            packet_sha256: String::new(),
            documents: BTreeMap::new(),
        }
    }

    pub fn read(path: &str, role: &str, session: &str) -> Result<Self> {
        let text = agent_manifest_path::read(path)?;
        bounded(&text)?;
        let value = Json::parse(&text)?;
        fields(&value, role, session)?;
        Ok(Self {
            role: role.to_string(),
            session: session.to_string(),
            packet_sha256: string(&value, "packet_sha256")?.to_string(),
            documents: document_hashes(&value, role)?,
        })
    }

    pub fn knows(&self, document: &Document) -> bool {
        self.documents.get(document.path) == Some(&document.sha256)
    }

    pub fn updated(mut self, documents: &[Document], packet: &str) -> String {
        for document in documents {
            self.documents
                .insert(document.path.to_string(), document.sha256.clone());
        }

        self.packet_sha256 = agent_documents::fingerprint(packet.as_bytes());
        let entries = self
            .documents
            .into_iter()
            .map(|(path, hash)| (path, Json::Str(hash)))
            .collect();
        let fields = vec![
            ("version".into(), Json::Num(1.0)),
            ("role".into(), Json::Str(self.role)),
            ("session".into(), Json::Str(self.session)),
            ("packet_sha256".into(), Json::Str(self.packet_sha256)),
            ("documents".into(), Json::Obj(entries)),
        ];
        format!("{}\n", Json::Obj(fields).write())
    }
}
