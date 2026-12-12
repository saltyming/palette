//! `palette spdx` and `palette_spdx`: adding or correcting the license header of every
//! document that should carry it.
//!
//! Runs as one write transaction that changes only the header lines; without `fix` it
//! changes nothing and reports what it would change. Works on a checkout without
//! `_palette/`, finding the families from the documents. Entry point: [`spdx`].

use super::{Ctx, WriteResult, preview, run_transaction};
use crate::checks::Checks;
use crate::docs::Role;
use crate::errors::{PalError, Res};
use crate::license::{HeaderState, carries, state, with_header};

/// Adds or corrects the header of every document of a family that carries it; with
/// `fix` false, writes nothing and returns the diff it would write, without the lint
/// gate; with `dry_run`, the same behind the gate.
pub fn spdx(ctx: &Ctx, project: &str, fix: bool, dry_run: bool) -> Res<WriteResult> {
    let op = |s: &mut super::Session<'_, '_>| {
        let Some(license) = Checks::read(&s.snap).license else {
            return Err(PalError::invalid(
                "the checks document sets no license: add a `License` section with `:Expression:` to it first",
            ));
        };
        let mut changes = Vec::new();
        for f in &s.snap.files {
            if matches!(f.role, Role::Layout | Role::Index(_) | Role::Staging(_)) {
                continue;
            }
            let Some(fam) = f.role.family() else { continue };
            if !carries(&license, &s.snap.loc, fam) {
                continue;
            }
            let Some(doc) = &f.doc else { continue };
            if state(&doc.src, &license) != HeaderState::Present {
                changes.push((f.path.clone(), with_header(&doc.src, &license)));
            }
        }
        for (path, src) in changes {
            s.put_raw(&path, &src)?;
        }
        Ok(Vec::new())
    };
    if fix {
        run_transaction(ctx, project, dry_run, false, op)
    } else {
        // A report writes nothing, so the lint gate does not hold it back.
        preview(ctx, project, op)
    }
}
