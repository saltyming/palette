//! Rules that keep staging the whole contract: P018 (a text that marks itself
//! unimplemented), P019 (a partly implemented record without a changeset), P020 (a
//! changeset that never applies) and P021 (an edit that no longer fits its target,
//! by the edit check mode in force).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::{Cx, Finding, Severity};
use crate::changeset::{
    self, Edit, EditKind, apply_edit, create_document, records_base, target_section,
};
use crate::checks::EditCheck;
use crate::docs::Role;
use crate::graph::{base_of, section_digest, summary_ranges};
use crate::records::Records;
use crate::rst::{Doc, Kind, is_field_start, is_item_start, mask_inline_literals};
use crate::text::Source;
use crate::util::re;

pub(super) fn check(
    cx: &Cx,
    states: &super::States<impl std::borrow::Borrow<crate::text::Source>>,
    out: &mut Vec<Finding>,
) {
    markers(cx, out);
    missing_changesets(cx, out);
    dead_changesets(cx, out);
    edit_check(cx, states, out);
}

static MARKER_RE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bnot\s+yet\s+implemented\b"));

/// The lines of `range` in `doc` that hold the marker, read across a line break.
fn marker_lines(doc: &Doc, range: Range<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    let end = range.end.min(doc.src.len());
    for i in range.start..end {
        if !doc.is_prose(i) {
            continue;
        }
        // A marker quoted in literal markup (``not yet implemented``) is not one.
        let line = mask_inline_literals(doc.src.text(i));
        let joined = if i + 1 < end && doc.is_prose(i + 1) {
            format!(
                "{line} {}",
                mask_inline_literals(doc.src.text(i + 1)).trim()
            )
        } else {
            line.clone()
        };
        if MARKER_RE
            .find(&joined)
            .is_some_and(|m| m.start() < line.len())
        {
            out.push(i);
        }
    }
    out
}

/// P018: a maintained document states what is implemented; a changeset's text is
/// already the view of accepted, unimplemented text.
fn markers(cx: &Cx, out: &mut Vec<Finding>) {
    for f in &cx.snap.files {
        let Some(doc) = &f.doc else { continue };
        match f.role {
            Role::Design | Role::Spec | Role::Principles | Role::Glossary | Role::Contributing => {
                for i in marker_lines(doc, 0..doc.src.len()) {
                    out.push(Finding::warning(
                        "P018",
                        f,
                        i,
                        "a maintained document states what the source implements; move the unimplemented text into its record's changeset and remove the marker",
                    ));
                }
            }
            _ => {}
        }
    }
    for cs in cx.an.sets.values() {
        let f = &cx.snap.files[cs.file];
        let Some(doc) = &f.doc else { continue };
        for de in &cs.docs {
            for e in &de.edits {
                for i in marker_lines(doc, e.body_start..e.end) {
                    out.push(Finding::error(
                        "P018",
                        f,
                        i,
                        "an edit's text reads as the maintained document will read once implemented; staging already shows it as accepted and unimplemented, so remove the marker",
                    ));
                }
            }
        }
    }
}

/// P019: an accepted record with unimplemented parts whose `Changes` names a document
/// a changeset may edit, and no changeset.
fn missing_changesets(cx: &Cx, out: &mut Vec<Finding>) {
    for r in &cx.an.records.list {
        let Some(id) = Records::id_of(r) else {
            continue;
        };
        if r.status.as_deref() != Some("Accepted") || cx.an.sets.contains_key(&id) {
            continue;
        }
        let Some(imp) = r.field("Implementation") else {
            continue;
        };
        let token = imp.value.split_whitespace().next().unwrap_or("");
        if !matches!(token, "not-started" | "in-progress" | "partial") {
            continue;
        }
        let editable: Vec<&str> = r
            .changes
            .iter()
            .filter(|d| cx.snap.loc.resolve_target(&d.doc).is_ok())
            .map(|d| d.doc.as_str())
            .collect();
        if editable.is_empty() {
            continue;
        }
        out.push(Finding::warning(
            "P019",
            &cx.snap.files[r.file],
            imp.start,
            format!(
                "{id} is accepted and {token}, and changes {}, but has no changeset; write its unimplemented edits with palette_changeset_edit so staging shows the whole contract, or refresh its Implementation if it has landed",
                editable.join(", ")
            ),
        ));
    }
}

/// P020: the changeset of a record that will never be implemented.
fn dead_changesets(cx: &Cx, out: &mut Vec<Finding>) {
    for (id, cs) in &cx.an.sets {
        let status = cx
            .an
            .records
            .get(*id)
            .and_then(|r| r.status.clone())
            .unwrap_or_default();
        if matches!(status.as_str(), "Withdrawn" | "Rejected" | "Superseded") {
            out.push(Finding::warning(
                "P020",
                &cx.snap.files[cs.file],
                0,
                format!(
                    "{id} is {status}, so its changeset never applies; delete its edits (palette_changeset_edit with action remove), or move what still holds into the record that replaced it"
                ),
            ));
        }
    }
}

/// The sentences of the prose in `range` of `doc`, whitespace collapsed; headings,
/// literal blocks, explicit markup and summary fields are not prose here.
fn sentences(doc: &Doc, range: Range<usize>) -> Vec<String> {
    let skip = summary_ranges(doc);
    let mut blocks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for i in range.start..range.end.min(doc.src.len()) {
        let line = doc.src.text(i);
        let prose = doc.kinds[i] == Kind::Text && !skip.iter().any(|r| r.contains(&i));
        let trimmed = line.trim();
        if !prose || trimmed.is_empty() || is_item_start(trimmed) || is_field_start(trimmed) {
            if !cur.trim().is_empty() {
                blocks.push(std::mem::take(&mut cur));
            }
            cur.clear();
            if !prose || trimmed.is_empty() {
                continue;
            }
        }
        cur.push(' ');
        cur.push_str(trimmed);
    }
    if !cur.trim().is_empty() {
        blocks.push(cur);
    }
    let mut out = Vec::new();
    for b in blocks {
        let chars: Vec<char> = collapse(&b).chars().collect();
        let mut s = String::new();
        for (k, c) in chars.iter().enumerate() {
            s.push(*c);
            // A sentence ends at `.`, `!` or `?` before a space or the block's end.
            let ends =
                matches!(c, '.' | '!' | '?') && chars.get(k + 1).is_none_or(|n| n.is_whitespace());
            if ends {
                let t = s.trim().to_string();
                if !t.is_empty() {
                    out.push(t);
                }
                s.clear();
            }
        }
        let t = s.trim().to_string();
        if !t.is_empty() {
            out.push(t);
        }
    }
    out
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn quote(list: &[String]) -> String {
    let shown: Vec<String> = list
        .iter()
        .take(3)
        .map(|s| {
            let short: String = s.chars().take(120).collect();
            if short.len() < s.len() {
                format!("“{short}…”")
            } else {
                format!("“{short}”")
            }
        })
        .collect();
    let more = list.len().saturating_sub(3);
    if more > 0 {
        format!("{} and {more} more", shown.join("; "))
    } else {
        shown.join("; ")
    }
}

/// The sentences of the target `e` sees in `src` that `e`'s text does not keep, or
/// `None` when the target does not resolve (P007 reports that).
fn dropped(src: &Source, cs: &Doc, e: &Edit) -> Option<(Vec<String>, String)> {
    let (doc, idx) = target_section(src, &e.target)?;
    let h = &doc.headings[idx];
    let range = match e.kind {
        EditKind::ReplaceBody => h.start..h.body_end,
        _ => h.start..h.end,
    };
    let kept = if e.kind == EditKind::Delete {
        String::new()
    } else {
        collapse(&changeset::body_text(cs, e))
    };
    let lost: Vec<String> = sentences(&doc, range)
        .into_iter()
        .filter(|s| !kept.contains(s.as_str()))
        .collect();
    Some((lost, base_of(&section_digest(&doc, idx))))
}

/// P021: an edit that removes text and no longer fits its target, by the mode in force.
fn edit_check(
    cx: &Cx,
    states: &super::States<impl std::borrow::Borrow<crate::text::Source>>,
    out: &mut Vec<Finding>,
) {
    let mode = cx.checks.mode(cx.opts.edit_check);
    if mode == EditCheck::Off {
        return;
    }
    for (id, cs) in &cx.an.sets {
        let checked = cx
            .an
            .records
            .get(*id)
            .and_then(|r| r.status.as_deref())
            .is_some_and(changeset::is_checked_status);
        if !checked {
            continue;
        }
        let f = &cx.snap.files[cs.file];
        let Some(cs_doc) = &f.doc else { continue };
        let state = states.get(id);
        for de in &cs.docs {
            let Some(target) = &de.target else { continue };
            let mut src: Option<Source> = match state {
                Some(st) => st.source(cx.snap, &de.doc, false),
                None => cx.snap.target_source(target),
            };
            for e in &de.edits {
                if let Some(s) = &src
                    && records_base(e.kind)
                {
                    report(mode, cs_doc, e, s, f, out);
                }
                match (e.kind, src.as_mut()) {
                    (EditKind::Create, None) => src = create_document(cs_doc, e).ok(),
                    (EditKind::Create, Some(_)) | (_, None) => {}
                    (_, Some(s)) => {
                        let _ = apply_edit(s, cs_doc, e);
                    }
                }
            }
        }
    }
}

fn report(
    mode: EditCheck,
    cs_doc: &Doc,
    e: &Edit,
    src: &Source,
    f: &crate::docs::DocFile,
    out: &mut Vec<Finding>,
) {
    let by_base = e.base.is_some() && matches!(mode, EditCheck::Base | EditCheck::Both);
    let by_sentences = e.kind != EditKind::Delete
        && (mode == EditCheck::Sentences || (mode == EditCheck::Both && e.base.is_none()));
    if !by_base && !by_sentences {
        return;
    }
    let Some((lost, now)) = dropped(src, cs_doc, e) else {
        return;
    };
    let what = format!("`{}: {}`", e.kind.verb(), e.target);
    if by_base {
        let want = e.base.as_deref().unwrap_or("");
        if want == now {
            return;
        }
        let tail = if lost.is_empty() {
            "it keeps every sentence the target has now".to_string()
        } else {
            format!("it would drop {}", quote(&lost))
        };
        out.push(Finding::at(
            "P021",
            Severity::Warning,
            &f.rel,
            e.line,
            format!(
                "{what}: its target changed after the edit was written (base {want}, now {now}); {tail}. Read the section as it stands and rewrite the edit through palette_changeset_edit"
            ),
        ));
    } else if !lost.is_empty() {
        out.push(Finding::at(
            "P021",
            Severity::Warning,
            &f.rel,
            e.line,
            format!(
                "{what} drops {} sentence(s) its target has now: {}. Keep what still holds, or rewrite the edit through palette_changeset_edit to record its base",
                lost.len(),
                quote(&lost)
            ),
        ));
    }
}
