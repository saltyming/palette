//! `palette_summarize`: writes the agent's summary of a document or section, with the
//! digest prefix of the text it summarizes.
//!
//! Owns where the two fields go (the end of a document's header field list, the start
//! of a section's body), replacing a summary already there, and which documents take
//! one. palette writes no summary it did not receive. Entry point: [`summarize`].

use crate::docs::Role;
use crate::edit::WRAP_COLUMN;
use crate::errors::{PalError, Res};
use crate::graph::{
    BASE_LEN, Graph, NodeKind, SUMMARY_BASE_FIELD, SUMMARY_FIELD, base_of, document_digest,
    heading_path, leading_fields, section_digest,
};
use crate::ops::{Ctx, WriteResult, run_write};
use crate::params::SummarizeParams;
use crate::rst::{Doc, Field, Kind};
use crate::util::wrap_words;

/// The families whose documents and sections take a summary.
const SUMMARIZED: [Role; 5] = [
    Role::Design,
    Role::Spec,
    Role::Principles,
    Role::Glossary,
    Role::Contributing,
];

/// The two field lines for `text` and `base`, wrapped at the house width.
fn field_lines(text: &str, base: &str) -> Vec<String> {
    let prefix = format!(":{SUMMARY_FIELD}: ");
    let mut lines = wrap_words(text, prefix.chars().count(), 2, WRAP_COLUMN);
    lines[0] = format!("{prefix}{}", lines[0]);
    lines.push(format!(":{SUMMARY_BASE_FIELD}: {base}"));
    lines
}

/// `palette_summarize`.
pub fn summarize(ctx: &Ctx, p: SummarizeParams) -> Res<WriteResult> {
    let text = p.summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(PalError::invalid(
            "`summary` is empty; give what the text states in one to three sentences",
        ));
    }
    run_write(ctx, &p.project, p.dry_run.unwrap_or(false), |s| {
        let g = Graph::build(&s.snap, &s.an);
        let n = g.lookup(&p.node).map_err(PalError::not_found)?;
        let node = &g.nodes[n];
        let rel = g.texts[node.text_of].rel.clone();
        let path = rel.split('/').fold(s.snap.root.clone(), |a, c| a.join(c));
        let role = s.snap.file(&path).map(|f| f.role);
        let allowed = !g.is_staged(n)
            && matches!(node.kind, NodeKind::Document | NodeKind::Section)
            && role.is_some_and(|r| SUMMARIZED.contains(&r));
        if !allowed {
            return Err(PalError::invalid(format!(
                "`{}` takes no summary: palette_summarize writes into a design, specification, principles, glossary or contributing document or one of its sections. A record's summary is its Summary section; staging is generated from the maintained documents.",
                node.id
            )));
        }
        let section_path = node.id.split_once('#').map(|(_, sp)| sp.to_string());
        let mut src = s.source(&path)?;
        let doc = Doc::parse(src.clone());
        let (digest, fields, insert_at, blank_after) = match &section_path {
            None => {
                let header = doc.header_fields();
                let at = match header.last() {
                    Some(f) => f.end,
                    None => first_body_line(&doc, doc.title().map(|t| t.body_start).unwrap_or(0)),
                };
                (document_digest(&doc), header, at, header_is_empty(&doc))
            }
            Some(sp) => {
                let idx = (0..doc.headings.len())
                    .find(|i| doc.headings[*i].level >= 2 && heading_path(&doc, *i) == *sp)
                    .ok_or_else(|| {
                        PalError::not_found(format!("section `{sp}` is not in {rel}"))
                    })?;
                let at = first_body_line(&doc, doc.headings[idx].body_start);
                (
                    section_digest(&doc, idx),
                    leading_fields(&doc, idx),
                    at,
                    true,
                )
            }
        };
        let base = base_of(&digest);
        debug_assert_eq!(base.len(), BASE_LEN);
        let new = field_lines(&text, &base);
        let existing: Vec<&Field> = fields
            .iter()
            .filter(|f| f.name == SUMMARY_FIELD || f.name == SUMMARY_BASE_FIELD)
            .collect();
        if let Some(first) = existing.first() {
            let at = first.start;
            // Remove from the last so the earlier ranges stay where they are.
            for f in existing.iter().rev() {
                src.splice(f.start..f.end, &[]);
            }
            src.splice(at..at, &new);
        } else {
            let mut lines = new;
            // A field list follows a title's underline after a blank line.
            if insert_at > 0 && doc.kinds[insert_at - 1] == Kind::Adornment {
                lines.insert(0, String::new());
            }
            if blank_after && insert_at < src.len() && !src.text(insert_at).trim().is_empty() {
                lines.push(String::new());
            }
            src.splice(insert_at..insert_at, &lines);
        }
        s.put(&path, &src)?;
        Ok(Vec::new())
    })
}

/// The first non-blank line at or after `from`, or `from` when every line after it is
/// blank.
fn first_body_line(doc: &Doc, from: usize) -> usize {
    (from..doc.src.len())
        .find(|i| doc.kinds[*i] != Kind::Blank)
        .unwrap_or(from)
}

fn header_is_empty(doc: &Doc) -> bool {
    doc.header_fields().is_empty()
}
