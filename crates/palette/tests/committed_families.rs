//! Committed family placements in the checks document, the walk that skips nested
//! repositories, and P027 (RFC-0005).

mod common;

use common::*;
use palette::docs::Snapshot;
use palette::layout::{Family, Placement};
use palette::lint::Severity;
use palette::vfs::DiskSource;

const FAMILIES: &str = ":rfc: docs/rfc\n:adr: docs/adr\n:changeset: docs/changeset\n:staging: docs/staging\n:design: docs/design\n:spec: docs/spec\n:principles: docs/principles.rst\n:glossary: docs/glossary.rst\n:contributing: docs/contributing.rst\n";

fn checks(families: &str) -> String {
    format!(
        "Checks — Sample\n===============\n\n:Status: Maintained\n:Date: 2026-12-01\n\nFamilies\n--------\n\n{families}\nSettings\n--------\n\nNone.\n\nRules\n-----\n\nNone.\n\nModules\n-------\n\nNone.\n\nLicense\n-------\n\nNone.\n"
    )
}

/// The valid fixture as a checkout sees it: no `_palette/`.
fn checkout() -> Proj {
    let p = Proj::valid();
    std::fs::remove_dir_all(p.path("_palette")).expect("remove _palette");
    p
}

/// A foreign project's record inside the tree.
fn foreign(p: &Proj, dir: &str) {
    p.write(
        &format!("{dir}/docs/rfc/rfc-0009-foreign.rst"),
        "RFC-0009: Foreign\n=================\n\n:Status: Draft\n",
    );
}

fn snapshot(p: &Proj) -> Snapshot {
    Snapshot::load(&DiskSource, &p.root).expect("load")
}

#[test]
fn listed_families_are_read_and_nothing_else_is_walked() {
    let p = checkout();
    p.write("docs/checks.rst", &checks(FAMILIES));
    foreign(&p, "vendor");
    let snap = snapshot(&p);
    assert!(snap.inferred);
    assert_eq!(
        snap.layout.placement(Family::Rfc),
        Placement::Path("docs/rfc".into())
    );
    assert_eq!(snap.layout.placement(Family::Backlog), Placement::Internal);
    assert!(snap.files.iter().all(|f| !f.rel.starts_with("vendor/")));
    let f = p.lint();
    assert!(f.is_empty(), "{}", show(&f));
}

#[test]
fn without_the_section_the_walk_skips_nested_repositories() {
    let p = checkout();
    p.write("docs/checks.rst", &checks("None.\n"));
    // A submodule (`.git` is a file) and a clone (`.git` is a folder).
    foreign(&p, "shared/palette");
    p.write(
        "shared/palette/.git",
        "gitdir: ../../.git/modules/shared/palette\n",
    );
    foreign(&p, "toolchain/llvm");
    std::fs::create_dir_all(p.path("toolchain/llvm/.git")).expect("mkdir");
    let snap = snapshot(&p);
    assert_eq!(
        snap.layout.placement(Family::Rfc),
        Placement::Path("docs/rfc".into())
    );
    assert!(
        snap.files
            .iter()
            .all(|f| !f.rel.starts_with("shared/") && !f.rel.starts_with("toolchain/"))
    );
    let f = p.lint();
    assert!(f.is_empty(), "{}", show(&f));
    // The same tree without the `.git` marker is walked, and its record collides.
    std::fs::remove_file(p.path("shared/palette/.git")).expect("rm");
    assert!(
        p.errors()
            .iter()
            .any(|e| e.rule == "P012" && e.file.starts_with("shared/palette/"))
    );
}

#[test]
fn a_checks_document_elsewhere_is_found_by_its_title() {
    let p = checkout();
    p.write("meta/checks.rst", &checks(FAMILIES));
    foreign(&p, "vendor");
    let snap = snapshot(&p);
    assert_eq!(
        snap.layout.placement(Family::Checks),
        Placement::Path("meta/checks.rst".into())
    );
    assert!(snap.files.iter().all(|f| !f.rel.starts_with("vendor/")));
    assert!(p.lint().is_empty(), "{}", show(&p.lint()));
}

#[test]
fn p027_reports_placements_that_disagree_with_the_layout() {
    let p = Proj::valid();
    p.write(
        "docs/checks.rst",
        &checks(
            &FAMILIES
                .replace(":design: docs/design\n", "")
                .replace("docs/adr", "docs/decisions"),
        ),
    );
    let f: Vec<_> = p.lint().into_iter().filter(|x| x.rule == "P027").collect();
    assert!(
        f.iter()
            .any(|x| x.severity == Severity::Error
                && x.message.contains("`adr` at `docs/decisions`")),
        "{}",
        show(&f)
    );
    assert!(
        f.iter()
            .any(|x| x.severity == Severity::Warning && x.message.contains("`design`")),
        "{}",
        show(&f)
    );
    p.write("docs/checks.rst", &checks(FAMILIES));
    assert!(
        p.lint().iter().all(|x| x.rule != "P027"),
        "{}",
        show(&p.lint())
    );
}

#[test]
fn p022_reports_each_invalid_families_field() {
    for (field, needle) in [
        (":records: docs/rfc\n", "not a family"),
        (":checks: docs/checks.rst\n", "not a family"),
        (":backlog: internal\n", "internal"),
        (":rfc: ../rfc\n", "`rfc`:"),
        (":rfc: docs/rfc\n:adr: docs/rfc\n", "both placed at"),
    ] {
        let p = Proj::valid();
        p.write("docs/checks.rst", &checks(field));
        let f = p.lint();
        assert!(
            f.iter()
                .any(|x| x.rule == "P022" && x.message.contains(needle)),
            "{field}: {}",
            show(&f)
        );
    }
}
