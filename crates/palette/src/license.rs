//! The SPDX header a project's documents carry, from its checks document's `License`
//! section.
//!
//! Owns which documents carry it (the listed families, every family placed at a
//! project path by default, never an internal family, staging following its sources
//! and indexes only when asked), how a header is written into a document, and how one
//! is read. Used by the write transaction (new files), generation (indexes and created
//! staging documents), rule P025 and the spdx tool. Entry points: [`carries`],
//! [`family_at`], [`state`], [`with_header`].

use std::path::Path;

use crate::checks::{License, SPDX_PREFIX};
use crate::layout::{Family, Locations, Placement};
use crate::text::Source;

/// Whether documents of `fam` carry the header under `license`: a family placed at a
/// project path, listed (or any when no list is given); never staging, whose documents
/// carry their sources' header, and never an internal family.
pub fn carries(license: &License, loc: &Locations, fam: Family) -> bool {
    if fam == Family::Staging || *loc.placement(fam) == Placement::Internal {
        return false;
    }
    license.families.as_ref().is_none_or(|l| l.contains(&fam))
}

/// The family whose document `path` would be, by where it lies: a single-file
/// family's file, a document inside a folder family's folder, a phase or deliverable
/// under their folders. `None` for the layout, an index, a staging document or a path
/// no family places.
pub fn family_at(loc: &Locations, path: &Path) -> Option<Family> {
    if path.file_name().is_some_and(|n| n == "index.rst") {
        return None;
    }
    if path.starts_with(loc.dir_of(Family::Staging)) || path == loc.layout_file() {
        return None;
    }
    for fam in Family::ALL {
        let hit = match fam {
            Family::Staging => false,
            f if f.is_single_file() => path == loc.file_of(f),
            Family::Phase => {
                path.starts_with(loc.phase_root())
                    && path.file_name().is_some_and(|n| n == "phase.rst")
            }
            Family::Deliverable => {
                path.starts_with(loc.deliverable_root())
                    && path
                        .parent()
                        .and_then(|p| p.file_name())
                        .is_some_and(|n| n == "deliverables")
            }
            f => path.parent() == Some(loc.dir_of(f).as_path()),
        };
        if hit {
            return Some(fam);
        }
    }
    None
}

/// How a document's first lines stand against the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeaderState {
    /// The header, then a blank line.
    Present,
    /// No SPDX comment on the first line.
    Missing,
    /// An SPDX comment with another expression, or not followed by a blank line; the
    /// first line as written.
    Different(String),
}

/// How `src` begins against `license`'s header.
pub fn state(src: &Source, license: &License) -> HeaderState {
    let first = if src.is_empty() {
        ""
    } else {
        src.text(0).trim_end()
    };
    if !first.starts_with(SPDX_PREFIX) {
        return HeaderState::Missing;
    }
    let blank_after = src.len() < 2 || src.text(1).trim().is_empty();
    if first == license.header() && blank_after {
        HeaderState::Present
    } else {
        HeaderState::Different(first.to_string())
    }
}

/// `src` with `license`'s header as its first line and a blank line after it, its
/// other lines unchanged: an SPDX comment on the first line is replaced, and without
/// one the header is inserted.
pub fn with_header(src: &Source, license: &License) -> Source {
    let mut out = src.clone();
    match state(src, license) {
        HeaderState::Present => {}
        HeaderState::Missing => out.splice(0..0, &[license.header(), String::new()]),
        HeaderState::Different(_) => {
            out.splice(0..1, &[license.header()]);
            if out.len() < 2 || !out.text(1).trim().is_empty() {
                out.splice(1..1, &[String::new()]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lic(expr: &str) -> License {
        License {
            expression: expr.to_string(),
            families: None,
            indexes: false,
        }
    }

    #[test]
    fn a_header_is_added_or_corrected_and_nothing_else_moves() {
        let l = lic("MIT");
        let plain = Source::from_text("Title\n=====\n\nText.\n");
        let with = with_header(&plain, &l);
        assert_eq!(
            with.to_text(),
            ".. SPDX-License-Identifier: MIT\n\nTitle\n=====\n\nText.\n"
        );
        assert_eq!(state(&with, &l), HeaderState::Present);
        assert_eq!(with_header(&with, &l).to_text(), with.to_text());
        let other = Source::from_text(".. SPDX-License-Identifier: GPL-2.0-only\n\nTitle\n=====\n");
        assert!(matches!(state(&other, &l), HeaderState::Different(_)));
        assert_eq!(
            with_header(&other, &l).to_text(),
            ".. SPDX-License-Identifier: MIT\n\nTitle\n=====\n"
        );
        assert_eq!(state(&plain, &l), HeaderState::Missing);
    }
}
