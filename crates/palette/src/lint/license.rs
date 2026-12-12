//! P025: a document of a family that carries the license header whose first line is
//! not that header, followed by a blank line.

use super::{Cx, Finding};
use crate::docs::Role;
use crate::license::{HeaderState, carries, state};

pub(super) fn check(cx: &Cx, out: &mut Vec<Finding>) {
    let Some(license) = &cx.checks.license else {
        return;
    };
    for f in &cx.snap.files {
        // Generated documents follow their sources and the Indexes setting; P008
        // reports one that drifted.
        if matches!(f.role, Role::Layout | Role::Index(_) | Role::Staging(_)) {
            continue;
        }
        let Some(fam) = f.role.family() else { continue };
        if !carries(license, &cx.snap.loc, fam) {
            continue;
        }
        let Some(doc) = &f.doc else { continue };
        let why = match state(&doc.src, license) {
            HeaderState::Present => continue,
            HeaderState::Missing => format!(
                "the document does not start with the license header `{}`",
                license.header()
            ),
            HeaderState::Different(first) => format!(
                "the first line `{first}` is not the license header `{}` followed by a blank line",
                license.header()
            ),
        };
        out.push(Finding::error(
            "P025",
            f,
            0,
            format!("{why}; run `palette spdx <project> --fix` or the palette_spdx tool with fix"),
        ));
    }
}
