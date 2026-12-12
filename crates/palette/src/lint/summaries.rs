//! P026: summaries whose text changed since they were written.
//!
//! A summary is the `Summary` field with the `Summary-base` digest prefix of the text it
//! summarizes, in a document's header or at the start of a section's body. Records
//! (whose summary is their Summary section), changesets and generated documents are
//! not read.

use super::{Cx, Finding};
use crate::docs::Role;
use crate::graph::{
    SUMMARY_BASE_FIELD, SUMMARY_FIELD, base_of, document_digest, heading_path, leading_fields,
    section_digest,
};
use crate::rst::Field;

pub(super) fn check(cx: &Cx, out: &mut Vec<Finding>) {
    for f in &cx.snap.files {
        if matches!(
            f.role,
            Role::Layout
                | Role::Index(_)
                | Role::Staging(_)
                | Role::Rfc
                | Role::Adr
                | Role::Changeset
        ) {
            continue;
        }
        let Some(doc) = &f.doc else { continue };
        check_one(
            f,
            &doc.header_fields(),
            || document_digest(doc),
            "the document",
            out,
        );
        for idx in 0..doc.headings.len() {
            if doc.headings[idx].level < 2 {
                continue;
            }
            let what = format!("section `{}`", heading_path(doc, idx));
            check_one(
                f,
                &leading_fields(doc, idx),
                || section_digest(doc, idx),
                &what,
                out,
            );
        }
    }
}

fn check_one(
    f: &crate::docs::DocFile,
    fields: &[Field],
    digest: impl FnOnce() -> String,
    what: &str,
    out: &mut Vec<Finding>,
) {
    let text = fields.iter().find(|x| x.name == SUMMARY_FIELD);
    let base = fields.iter().find(|x| x.name == SUMMARY_BASE_FIELD);
    match (text, base) {
        (None, None) => {}
        (None, Some(b)) => out.push(Finding::error(
            "P026",
            f,
            b.start,
            format!("{what} has `:{SUMMARY_BASE_FIELD}:` without `:{SUMMARY_FIELD}:`; write the summary through palette_summarize or remove the field"),
        )),
        (Some(t), None) => out.push(Finding::warning(
            "P026",
            f,
            t.start,
            format!("the summary of {what} has no `:{SUMMARY_BASE_FIELD}:`, so its staleness cannot be told; rewrite it through palette_summarize"),
        )),
        (Some(_), Some(b)) => {
            let current = base_of(&digest());
            if b.value.trim() != current {
                out.push(Finding::warning(
                    "P026",
                    f,
                    b.start,
                    format!("the summary of {what} is stale: its text changed since the summary was written; read it and rewrite the summary through palette_summarize"),
                ));
            }
        }
    }
}
