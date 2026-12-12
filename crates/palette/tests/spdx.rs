//! The license header: written into new documents, kept by edits, carried by staging,
//! reported by P025 and added by the spdx tool.

mod common;

use common::*;
use palette::errors::ErrCode;
use palette::lint::Severity;
use palette::ops::records;
use palette::ops::spdx::spdx;
use serde_json::json;

const HEADER: &str = ".. SPDX-License-Identifier: GPL-2.0-only OR CC-BY-4.0\n\n";

fn checks(license: &str) -> String {
    format!(
        "Checks — Sample\n===============\n\n:Status: Maintained\n:Date: 2026-12-01\n\nFamilies\n--------\n\nNone.\n\nSettings\n--------\n\nNone.\n\nRules\n-----\n\nNone.\n\nModules\n-------\n\nNone.\n\nLicense\n-------\n\n{license}"
    )
}

/// The valid fixture with a license setting and every committed document already
/// carrying the header.
fn licensed(extra: &str) -> Proj {
    let p = Proj::valid();
    p.write(
        "docs/checks.rst",
        &checks(&format!(":Expression: GPL-2.0-only OR CC-BY-4.0\n{extra}")),
    );
    spdx(&p.ctx, &p.arg(), true, false).expect("fix");
    p
}

#[test]
fn without_a_license_nothing_is_written_or_checked() {
    let p = Proj::valid();
    assert!(p.rule("P025").is_empty());
    let err = spdx(&p.ctx, &p.arg(), true, false).expect_err("no license");
    assert_eq!(err.code, ErrCode::InvalidParams);
    p.write("docs/checks.rst", &checks("None.\n"));
    assert!(p.rule("P025").is_empty());
}

#[test]
fn p025_reports_a_missing_or_other_header_in_the_listed_families() {
    let p = Proj::valid();
    p.write(
        "docs/checks.rst",
        &checks(":Expression: GPL-2.0-only OR CC-BY-4.0\n:Families: spec; design\n"),
    );
    let f = p.rule("P025");
    let files: Vec<&str> = f.iter().map(|x| x.file.as_str()).collect();
    assert_eq!(
        files,
        vec!["docs/design/overview.rst", "docs/spec/thing.rst"],
        "{}",
        show(&f)
    );
    assert!(
        f.iter()
            .all(|x| x.severity == Severity::Error && x.line == 1)
    );
    p.mutate("docs/spec/thing.rst", |s| {
        format!(".. SPDX-License-Identifier: MIT\n\n{s}")
    });
    let f = p.rule("P025");
    assert!(
        f.iter().any(|x| x.file == "docs/spec/thing.rst"
            && x.message.contains("SPDX-License-Identifier: MIT"))
    );
    // An unparsable expression is P022, and then no header is asked for.
    p.write(
        "docs/checks.rst",
        &checks(":Expression: GPL-2.0-only or MIT\n"),
    );
    assert!(p.rule("P025").is_empty());
    assert!(has(
        &p.lint(),
        "P022",
        "docs/checks.rst",
        "not an SPDX license expression"
    ));
}

#[test]
fn spdx_without_fix_changes_nothing_and_with_fix_silences_p025() {
    let p = Proj::valid();
    p.write(
        "docs/checks.rst",
        &checks(":Expression: GPL-2.0-only OR CC-BY-4.0\n"),
    );
    let before = p.snapshot();
    let r = spdx(&p.ctx, &p.arg(), false, false).expect("report");
    assert_eq!(p.snapshot(), before);
    let files: Vec<&str> = r.files.iter().map(|(f, _)| f.as_str()).collect();
    for want in [
        "docs/rfc/rfc-0001-alpha.rst",
        "docs/changeset/rfc-0002.rst",
        "docs/spec/thing.rst",
        "docs/checks.rst",
        "docs/contributing.rst",
    ] {
        assert!(files.contains(&want), "{want} in {files:?}");
    }
    // Internal families and indexes are not given a header; staging is regenerated
    // from the documents that gain one.
    assert!(files.iter().all(|f| !f.starts_with("_palette/")));
    assert!(!files.contains(&"docs/rfc/index.rst"));
    let fixed = spdx(&p.ctx, &p.arg(), true, false).expect("fix");
    assert_eq!(fixed.diff, r.diff);
    assert!(p.rule("P025").is_empty(), "{}", show(&p.rule("P025")));
    assert!(p.errors().is_empty(), "{}", show(&p.errors()));
    assert!(p.read("docs/spec/thing.rst").starts_with(HEADER));
    // Staging carries its source's header; the index does not without Indexes yes.
    assert!(p.read("docs/staging/spec/thing.rst").starts_with(HEADER));
    assert!(!p.read("docs/rfc/index.rst").starts_with(".. SPDX"));
    // Only header lines changed.
    let body = p.read("docs/spec/thing.rst");
    let before_body = String::from_utf8(before["docs/spec/thing.rst"].clone()).unwrap();
    assert_eq!(body.strip_prefix(HEADER).unwrap(), before_body);
}

#[test]
fn indexes_carry_the_header_only_when_asked() {
    let p = licensed(":Indexes: yes\n");
    palette::ops::generate(&p.ctx, &p.arg()).expect("generate");
    assert!(p.read("docs/rfc/index.rst").starts_with(HEADER));
    assert!(p.errors().is_empty(), "{}", show(&p.errors()));
}

#[test]
fn new_documents_start_with_the_header_and_edits_keep_it() {
    let p = licensed("");
    let r = records::record_create(
        &p.ctx,
        params(
            &p,
            json!({"kind": "rfc", "title": "Delta", "authors": "A", "areas": "thing", "description": "Adds delta.", "implementation_scope": "delta"}),
        ),
    )
    .expect("record");
    let rel = r
        .files
        .iter()
        .find(|(f, a)| f.starts_with("docs/rfc/rfc-0004") && *a == "created")
        .expect("created")
        .0
        .clone();
    let text = p.read(&rel);
    assert!(
        text.starts_with(&format!("{HEADER}RFC-0004: Delta\n")),
        "{text}"
    );
    // A first edit creates the changeset with the header; a Create edit's staging
    // document carries it too, as its promoted document will.
    records::changeset_edit(
        &p.ctx,
        params(
            &p,
            json!({"record": "RFC-0002", "action": "add", "kind": "create", "document": "spec/other.rst", "target": "Other", "body": ":Status: Contract\n:Date: 2026-12-01\n\nScope and authority\n^^^^^^^^^^^^^^^^^^^\n\nNone.\n\nDefinitions and model\n^^^^^^^^^^^^^^^^^^^^^\n\nNone.\n\nContract\n^^^^^^^^\n\nNone.\n\nErrors and edge cases\n^^^^^^^^^^^^^^^^^^^^^\n\nNone.\n\nOwnership and ordering\n^^^^^^^^^^^^^^^^^^^^^^\n\nNone.\n\nCompatibility\n^^^^^^^^^^^^^\n\nNone.\n\nConformance\n^^^^^^^^^^^\n\nNone.\n\nReferences\n^^^^^^^^^^\n\nNone."}),
        ),
    )
    .expect("create edit");
    assert!(p.read("docs/staging/spec/other.rst").starts_with(HEADER));
    records::changeset_edit(
        &p.ctx,
        params(
            &p,
            json!({"record": "RFC-0004", "action": "add", "kind": "insert_after", "document": "spec/thing.rst", "target": "Conformance", "body": "Notes\n^^^^^\n\nA note."}),
        ),
    )
    .expect("first edit");
    assert!(p.read("docs/changeset/rfc-0004.rst").starts_with(HEADER));
    // Promotion creates the new specification with the header and keeps the
    // header of the document it edits.
    records::changeset_promote(
        &p.ctx,
        params(
            &p,
            json!({"record": "RFC-0002", "implementation": "complete", "implementers": "S", "verification": "static", "verification_note": "n"}),
        ),
    )
    .expect("promote");
    assert!(p.read("docs/spec/other.rst").starts_with(HEADER));
    assert!(p.read("docs/spec/thing.rst").starts_with(HEADER));
    assert!(p.rule("P025").is_empty(), "{}", show(&p.rule("P025")));
}

#[test]
fn a_report_is_not_held_back_by_an_error_the_fix_would_be() {
    let p = Proj::valid();
    p.write(
        "docs/checks.rst",
        &checks(":Expression: GPL-2.0-only OR CC-BY-4.0\n"),
    );
    p.replace(
        "docs/changeset/rfc-0002.rst",
        "The beta rules apply to every operation.",
        "The beta rules apply to every operation, not yet implemented.",
    );
    let before = p.snapshot();
    let r = spdx(&p.ctx, &p.arg(), false, false).expect("report");
    assert!(
        r.files
            .iter()
            .any(|(f, _)| f == "docs/changeset/rfc-0002.rst")
    );
    let err = spdx(&p.ctx, &p.arg(), true, false).expect_err("gate");
    assert_eq!(err.code, ErrCode::InvariantViolation);
    assert!(err.message.contains("P018"));
    assert_eq!(p.snapshot(), before);
}
