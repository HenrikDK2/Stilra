//! Render exact source snapshots and publish ledgers only after successful delivery.

use super::agent_documents::{self, COMMON, Document, LEAD, WORKER};
use super::agent_manifest::Manifest;
use super::agent_manifest_path::Pending;
use super::agent_options::Selection;
use super::agent_routes;
use crate::common::Result;
use std::fmt::Write as _;
use std::io::Write;

pub(super) struct Packet {
    output: String,
    warnings: Vec<String>,
    manifest: Option<Pending>,
}

fn heading(role: &str) -> String {
    format!("# Agent context: {}\n\n", role.to_uppercase())
}

fn bodies(selected: &Selection<'_>, documents: &[Document], reused: &[bool]) -> String {
    let mut output = heading(selected.role);

    if selected.since.is_some() {
        let unchanged = reused.iter().filter(|&&reused| reused).count();
        let _ = write!(
            output,
            "Context continuation: {unchanged} of {} required documents unchanged for session {}.\n\n",
            documents.len(),
            selected.session.unwrap_or_default()
        );

        if unchanged == documents.len() {
            output.push_str(
                "No changed documents; continue with the previously delivered context.\n",
            );
        }
    }

    for (document, &reused) in documents.iter().zip(reused) {
        if !reused {
            let _ = write!(
                output,
                "## Source: {}\n\n{}\n\n",
                document.path,
                document.body.trim_end()
            );
        }
    }

    output
}

fn explanation(selected: &Selection<'_>, document: &Document) -> String {
    let path = document.path;
    let mut reasons = Vec::new();

    if COMMON.contains(&path)
        || agent_routes::GENERAL.contains(&path)
        || matches!(path, LEAD | WORKER)
    {
        reasons.push("bootstrap".to_string());
    }

    for (scope, docs) in &selected.scopes {
        if docs.contains(&path) {
            reasons.push(scope.clone());
        }
    }

    format!(
        "{path}: {} bytes, {} words, sha256 {}, reasons: {}\n",
        document.body.len(),
        document.words,
        document.sha256,
        reasons.join(", ")
    )
}

fn totals(documents: &[Document], reused: &[bool], packet_bytes: usize) -> String {
    let required = documents.len();
    let count = reused.iter().filter(|&&reused| reused).count();
    let emitted = required - count;
    let bytes: usize = documents.iter().map(|document| document.body.len()).sum();
    let words: usize = documents.iter().map(|document| document.words).sum();
    let emitted_bytes: usize = documents
        .iter()
        .zip(reused)
        .filter(|(_, reused)| !**reused)
        .map(|(document, _)| document.body.len())
        .sum();
    let emitted_words: usize = documents
        .iter()
        .zip(reused)
        .filter(|(_, reused)| !**reused)
        .map(|(document, _)| document.words)
        .sum();

    format!(
        "Totals: {required} required, {emitted} emitted, {count} reused documents; \
         {bytes} source bytes, {words} source words; \
         {emitted_bytes} emitted source bytes, {emitted_words} emitted source words; \
         {packet_bytes} emitted packet bytes\n"
    )
}

fn metadata(
    selected: &Selection<'_>,
    documents: &[Document],
    reused: &[bool],
    warnings: &[String],
    packet_bytes: usize,
) -> String {
    let mut output = heading(selected.role);

    for document in documents {
        if selected.explain {
            output.push_str(&explanation(selected, document));
        } else {
            let _ = writeln!(output, "{}", document.path);
        }
    }

    if selected.explain {
        for warning in warnings {
            let _ = writeln!(output, "{warning}");
        }

        output.push_str(&totals(documents, reused, packet_bytes));
    }

    output
}

fn stage(
    selected: &Selection<'_>,
    previous: Option<Manifest>,
    documents: &[Document],
    output: &str,
) -> Result<Option<Pending>> {
    let Some(path) = selected.manifest else {
        return Ok(None);
    };
    let session = selected.session.ok_or("--manifest requires --session ID")?;
    let ledger = previous.unwrap_or_else(|| Manifest::empty(selected.role, session));
    Pending::stage(path, &ledger.updated(documents, output)).map(Some)
}

pub(super) fn prepare(selected: &Selection<'_>) -> Result<Packet> {
    let documents = agent_documents::load(&selected.documents)?;
    let previous = selected
        .since
        .map(|path| {
            Manifest::read(
                path,
                selected.role,
                selected.session.ok_or("--since requires --session ID")?,
            )
        })
        .transpose()?;
    let reused: Vec<bool> = documents
        .iter()
        .map(|document| previous.as_ref().is_some_and(|known| known.knows(document)))
        .collect();
    let ordinary = bodies(selected, &documents, &reused);

    if let Some(limit) = selected.max_bytes
        && ordinary.len() > limit
    {
        return Err(format!(
            "agent context: emitted packet is {} bytes, exceeds --max-bytes {limit}",
            ordinary.len()
        ));
    }

    let warnings: Vec<String> = selected
        .scopes
        .iter()
        .filter(|(_, docs)| docs.is_empty())
        .map(|(scope, _)| format!("Unmatched {scope}: general context only"))
        .collect();
    let output = if selected.list || selected.explain {
        metadata(selected, &documents, &reused, &warnings, ordinary.len())
    } else {
        ordinary
    };
    let manifest = stage(selected, previous, &documents, &output)?;
    Ok(Packet {
        output,
        warnings: if selected.explain {
            Vec::new()
        } else {
            warnings
        },
        manifest,
    })
}

impl Packet {
    pub fn deliver(self) -> Result<()> {
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(self.output.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|error| format!("agent context: cannot deliver packet: {error}"))?;

        if let Some(manifest) = self.manifest {
            manifest.publish()?;
        }

        for warning in self.warnings {
            eprintln!("{warning}");
        }

        Ok(())
    }
}
