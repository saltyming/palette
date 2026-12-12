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

fn init_project(p: &Proj, placements: serde_json::Value) {
    palette::ops::init::init(
        &p.ctx,
        params(
            p,
            serde_json::json!({"name": "Demo", "placements": placements}),
        ),
    )
    .expect("init");
}

#[test]
fn init_writes_the_committed_families_and_a_checkout_reads_only_them() {
    let p = Proj::empty();
    init_project(
        &p,
        serde_json::json!({"rfc": "docs/rfc", "spec": "docs/spec", "staging": "docs/staging"}),
    );
    let checks = p.read("docs/checks.rst");
    assert!(
        checks.starts_with("Checks — Demo\n============="),
        "{checks}"
    );
    assert!(
        checks.contains(":rfc: docs/rfc\n:staging: docs/staging\n:spec: docs/spec\n"),
        "{checks}"
    );
    assert!(p.errors().is_empty(), "{}", show(&p.errors()));
    // A checkout: no _palette/, and a foreign record elsewhere in the tree.
    std::fs::remove_dir_all(p.path("_palette")).expect("rm");
    foreign(&p, "vendor");
    let snap = snapshot(&p);
    assert!(snap.files.iter().all(|f| !f.rel.starts_with("vendor/")));
    assert_eq!(
        snap.layout.placement(Family::Spec),
        Placement::Path("docs/spec".into())
    );
}

#[test]
fn init_with_every_family_internal_writes_no_checks_document() {
    let p = Proj::empty();
    init_project(&p, serde_json::json!({}));
    assert!(!p.exists("docs/checks.rst"));
}

#[test]
fn init_keeps_an_existing_checks_document_and_writes_its_families() {
    let p = Proj::empty();
    let rule = "S001 No records\n~~~~~~~~~~~~~~~\n\n:Severity: warning\n:Families: spec\n:Forbid: RFC-\\d{4}\n:Message: m\n";
    let without = checks("None.\n").replace("Families\n--------\n\nNone.\n\n", "");
    p.write(
        "docs/checks.rst",
        &without.replace(
            "Rules\n-----\n\nNone.\n",
            &format!("Rules\n-----\n\n{rule}"),
        ),
    );
    init_project(&p, serde_json::json!({"rfc": "docs/rfc"}));
    let text = p.read("docs/checks.rst");
    assert!(
        text.contains("Families\n--------\n\n:rfc: docs/rfc\n\nSettings"),
        "{text}"
    );
    assert!(text.contains("S001 No records"), "{text}");
}

fn layout_set(p: &Proj, family: &str, placement: &str) {
    palette::ops::init::layout_set(
        &p.ctx,
        params(
            p,
            serde_json::json!({"family": family, "placement": placement, "confirmed_by_user": true}),
        ),
    )
    .expect("layout_set");
}

#[test]
fn a_move_keeps_the_families_section_in_step() {
    let p = Proj::valid();
    p.write("docs/checks.rst", &checks(FAMILIES));
    layout_set(&p, "adr", "docs/decisions");
    let text = p.read("docs/checks.rst");
    assert!(text.contains(":adr: docs/decisions\n"), "{text}");
    layout_set(&p, "design", "internal");
    let text = p.read("docs/checks.rst");
    assert!(!text.contains(":design:"), "{text}");
    layout_set(&p, "design", "docs/design");
    assert!(p.read("docs/checks.rst").contains(":design: docs/design\n"));
    assert!(
        p.lint().iter().all(|f| f.rule != "P027"),
        "{}",
        show(&p.lint())
    );
    // A section stating None. stays as it is.
    p.write("docs/checks.rst", &checks("None.\n"));
    layout_set(&p, "adr", "docs/adr");
    assert!(
        p.read("docs/checks.rst")
            .contains("Families\n--------\n\nNone.\n")
    );
}

#[test]
fn moving_the_checks_document_adds_its_layout_line() {
    let p = Proj::valid();
    p.write("docs/checks.rst", &checks(FAMILIES));
    assert!(!p.read("_palette/layout.rst").contains(":checks:"));
    layout_set(&p, "checks", "docs/meta/checks.rst");
    let layout = p.read("_palette/layout.rst");
    assert!(
        layout.contains(":checks: docs/meta/checks.rst\n:checker: none\n"),
        "{layout}"
    );
    assert!(p.exists("docs/meta/checks.rst") && !p.exists("docs/checks.rst"));
    assert!(p.errors().is_empty(), "{}", show(&p.errors()));
}
