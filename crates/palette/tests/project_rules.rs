//! The checks document, its declarative rules, the staging rules P018 to P022, the
//! edit base a changeset edit records, and the edit check modes.

mod common;

use common::*;
use palette::checks::EditCheck;
use palette::errors::ErrCode;
use palette::graph::{base_of, section_digest};
use palette::lint::{LintOptions, ModuleRun, Severity};
use palette::ops::records;
use palette::ops::summarize::summarize;
use palette::rst::Doc;
use palette::text::Source;
use palette::tools;
use serde_json::{Value, json};

const CHECKS: &str = "docs/checks.rst";
const SPEC: &str = "docs/spec/thing.rst";
const CS: &str = "docs/changeset/rfc-0002.rst";

/// A checks document with the given section bodies (`None.` when empty).
fn checks(settings: &str, rules: &str, modules: &str) -> String {
    let body = |s: &str| {
        if s.is_empty() {
            "None.\n".to_string()
        } else {
            s.to_string()
        }
    };
    format!(
        "Checks — Sample\n===============\n\n:Status: Maintained\n:Date: 2026-12-01\n\nFamilies\n--------\n\nNone.\n\nSettings\n--------\n\n{}\nRules\n-----\n\n{}\nModules\n-------\n\n{}\nLicense\n-------\n\nNone.\n",
        body(settings),
        body(rules),
        body(modules)
    )
}

const S001: &str = "S001 Specs name no record\n~~~~~~~~~~~~~~~~~~~~~~~~~\n\n:Severity: error\n:Families: spec; design\n:Forbid: \\b(RFC|ADR)-\\d{4}\\b\n:Message: A maintained document names a mechanism, not the record that decided it.\n";

fn opts(mode: Option<EditCheck>) -> LintOptions {
    LintOptions {
        edit_check: mode,
        link_check: None,
        modules: ModuleRun::Consented(None),
        paths: Vec::new(),
    }
}

fn of<'a>(f: &'a [palette::lint::Finding], rule: &str) -> Vec<&'a palette::lint::Finding> {
    f.iter().filter(|x| x.rule == rule).collect()
}

#[test]
fn a_valid_checks_document_lints_clean_where_the_layout_does_not_name_it() {
    let p = Proj::valid();
    p.write(CHECKS, &checks(":Edit check: both\n", S001, ""));
    assert!(p.lint().is_empty(), "{}", show(&p.lint()));
}

#[test]
fn a_forbid_rule_applies_in_check_the_lint_tool_and_the_write_gate() {
    let p = Proj::valid();
    p.write(CHECKS, &checks("", S001, ""));
    p.replace(
        SPEC,
        "The thing has one operation.",
        "The thing has one operation (RFC-0001).",
    );
    let f = p.lint();
    let s = of(&f, "S001");
    assert_eq!(s.len(), 1, "{}", show(&f));
    assert_eq!(s[0].severity, Severity::Error);
    assert_eq!(s[0].file, SPEC);
    assert!(s[0].message.contains("(`RFC-0001`)"));
    let v: Value =
        serde_json::from_str(&tools::lint(&p.ctx, params(&p, json!({}))).expect("lint tool"))
            .expect("json");
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["rule"] == "S001" && x["file"] == SPEC)
    );
    // A write that touches the document is refused, as for palette's own errors.
    let before = p.snapshot();
    let err = summarize(
        &p.ctx,
        params(
            &p,
            json!({"node": "docs/spec/thing.rst#Contract", "summary": "One."}),
        ),
    )
    .expect_err("gate");
    assert_eq!(err.code, ErrCode::InvariantViolation);
    assert!(err.message.contains("S001"), "{}", err.message);
    assert_eq!(p.snapshot(), before);
}

#[test]
fn a_forbid_rule_reads_each_block_of_prose_with_its_lines_joined() {
    let p = Proj::valid();
    let rule = "S002 No owner as the reason\n~~~~~~~~~~~~~~~~~~~~~~~~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: the (?:owner|maintainer) decided\n:Message: Name the grounds.\n";
    p.write(CHECKS, &checks("", rule, ""));
    let body = "The thing has one operation, which the owner\n\
                decided alone. Then the owner decided again.\n\
                \n\
                Both: the owner decided and the maintainer decided.\n\
                \n\
                - The first item ends with the owner\n\
                - decided opens the second item.\n\
                \n\
                :One: the owner\n\
                :Two: decided here.\n\
                \n\
                The paragraph before the block ends with the owner::\n\
                \n\
                \x20 decided in a literal block, and the owner decided.\n";
    p.replace(SPEC, "The thing has one operation.\n", body);
    let text = std::fs::read_to_string(p.path(SPEC)).expect("spec");
    let line = |s: &str| {
        text.lines()
            .position(|l| l.contains(s))
            .map(|i| i + 1)
            .unwrap_or_else(|| panic!("no line holds {s:?}"))
    };
    let f = p.lint();
    let mut got: Vec<usize> = of(&f, "S002").iter().map(|x| x.line).collect();
    got.sort_unstable();
    // The phrase split by the paragraph's line break is reported at the line where it
    // starts, the next one in the same paragraph at its own line, and two different
    // matches on one line each. Nothing spans two list items, two fields, or a paragraph and the
    // literal block after it, and the literal block is not prose.
    let mut want = vec![
        line("which the owner"),
        line("Then the owner decided again."),
        line("Both: the owner"),
        line("Both: the owner"),
    ];
    want.sort_unstable();
    assert_eq!(got, want, "{}", show(&f));
    let mut matched: Vec<&str> = of(&f, "S002").iter().map(|x| x.message.as_str()).collect();
    matched.sort_unstable();
    assert_eq!(
        matched,
        [
            "Name the grounds. (`the maintainer decided`)",
            "Name the grounds. (`the owner decided`)",
            "Name the grounds. (`the owner decided`)",
            "Name the grounds. (`the owner decided`)",
        ],
        "{}",
        show(&f)
    );
}

#[test]
fn a_require_rule_reports_a_missing_or_other_value() {
    let p = Proj::valid();
    let rule = "S002 Designs name an owner\n~~~~~~~~~~~~~~~~~~~~~~~~~~\n\n:Severity: warning\n:Families: design\n:Require: Owner\n:Values: kernel; userland\n:Message: A design names its owning team.\n";
    p.write(CHECKS, &checks("", rule, ""));
    let f = p.lint();
    let s = of(&f, "S002");
    assert_eq!(s.len(), 1, "{}", show(&f));
    assert_eq!(s[0].severity, Severity::Warning);
    assert!(s[0].message.contains("no `:Owner:`"));
    p.replace(
        "docs/design/overview.rst",
        ":Date: 2026-01-10\n",
        ":Date: 2026-01-10\n:Owner: tools\n",
    );
    let f = p.lint();
    assert!(
        of(&f, "S002")[0]
            .message
            .contains("allowed: kernel, userland")
    );
    p.replace(
        "docs/design/overview.rst",
        ":Owner: tools",
        ":Owner: kernel",
    );
    assert!(of(&p.lint(), "S002").is_empty());
}

#[test]
fn p022_reports_each_invalid_declaration() {
    for (rules, settings, needle) in [
        (
            "S1 x\n~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: (unclosed\n:Message: m\n",
            "",
            "does not compile",
        ),
        (
            "P100 x\n~~~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: x\n:Message: m\n",
            "",
            "begins with `P`",
        ),
        (
            "S1 x\n~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: x\n:Message: m\n\nS1 y\n~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: y\n:Message: m\n",
            "",
            "declared twice",
        ),
        (
            "S1 x\n~~~~\n\n:Severity: error\n:Families: specs\n:Forbid: x\n:Message: m\n",
            "",
            "not a family",
        ),
        (
            "S1 x\n~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: x\n:Require: Owner\n:Message: m\n",
            "",
            "exactly one of Forbid and Require",
        ),
        ("", ":Edit check: sometimes\n", "the modes are"),
    ] {
        let p = Proj::valid();
        p.write(CHECKS, &checks(settings, rules, ""));
        let f = p.lint();
        let bad = of(&f, "P022");
        assert!(
            bad.iter()
                .any(|x| x.message.contains(needle) && x.severity == Severity::Error),
            "{needle}: {}",
            show(&f)
        );
    }
}

#[test]
fn the_checks_document_is_never_internal() {
    let p = Proj::valid();
    p.replace(
        "_palette/layout.rst",
        ":checker: none",
        ":checks: internal\n:checker: none",
    );
    let f = p.lint();
    assert!(
        has(
            &f,
            "P012",
            "_palette/layout.rst",
            "committed with the project"
        ),
        "{}",
        show(&f)
    );
}

#[test]
fn p018_marks_text_that_calls_itself_unimplemented() {
    let p = Proj::valid();
    p.replace(
        SPEC,
        "The thing has one operation.",
        "Accepted and not yet\nimplemented. The thing has one operation.",
    );
    let f = p.rule("P018");
    assert_eq!(f.len(), 1, "{}", show(&f));
    assert_eq!(f[0].severity, Severity::Warning);
    assert_eq!(f[0].file, SPEC);
    // Quoting the marker in literal markup is not marking the text.
    p.replace(
        SPEC,
        "The compatibility of the thing.",
        "The compatibility of the thing; ``not yet implemented`` is never written.",
    );
    assert_eq!(p.rule("P018").len(), 1);
    // In a changeset's text it is an error, and the edit tool refuses to write it.
    let before = p.snapshot();
    let err = records::changeset_edit(
        &p.ctx,
        params(&p, json!({"record": "RFC-0003", "action": "add", "kind": "insert_after", "document": "spec/thing.rst", "target": "Compatibility", "body": "Gamma\n^^^^^\n\nNot yet implemented: the gamma rules."})),
    )
    .expect_err("marker");
    assert_eq!(err.code, ErrCode::InvariantViolation);
    assert!(err.message.contains("P018"), "{}", err.message);
    assert_eq!(p.snapshot(), before);
    p.replace(
        CS,
        "The beta rules apply to every operation.",
        "The beta rules apply to every operation, not yet implemented.",
    );
    let f = p.rule("P018");
    assert!(
        f.iter()
            .any(|x| x.file == CS && x.severity == Severity::Error),
        "{}",
        show(&f)
    );
}

#[test]
fn p019_reports_a_partly_implemented_record_without_a_changeset() {
    let p = Proj::valid();
    p.replace(
        "docs/rfc/rfc-0001-alpha.rst",
        ":Implementation: complete — the alpha contract",
        ":Implementation: partial — the alpha contract",
    );
    p.replace(
        "docs/rfc/rfc-0001-alpha.rst",
        ":Changes: none",
        ":Changes: spec/thing.rst (Compatibility)",
    );
    let f = p.rule("P019");
    assert_eq!(f.len(), 1, "{}", show(&f));
    assert!(f[0].message.contains("RFC-0001") && f[0].message.contains("spec/thing.rst"));
    // A document a changeset may not edit asks for no changeset.
    p.replace(
        "docs/rfc/rfc-0001-alpha.rst",
        ":Changes: spec/thing.rst (Compatibility)",
        ":Changes: none",
    );
    assert!(p.rule("P019").is_empty());
}

#[test]
fn p020_reports_the_changeset_of_a_withdrawn_record() {
    let p = Proj::valid();
    p.replace(
        "docs/rfc/rfc-0002-beta.rst",
        ":Status: Accepted",
        ":Status: Withdrawn",
    );
    let f = p.rule("P020");
    assert_eq!(f.len(), 1, "{}", show(&f));
    assert_eq!(f[0].file, CS);
}

/// Removes the fixture edit's base, as an edit written before bases existed has none.
fn without_base(p: &Proj) {
    p.mutate(CS, |s| {
        let start = s.find(":Base: ").expect("base");
        let end = start + s[start..].find("\n\n").expect("end") + 2;
        format!("{}{}", &s[..start], &s[end..])
    });
}

#[test]
fn each_edit_check_mode_reports_what_it_names() {
    let p = Proj::valid();
    let count = |p: &Proj, m: Option<EditCheck>| of(&p.lint_with(&opts(m)), "P021").len();
    // With a matching base: only the sentence comparison reports the rewrite.
    assert_eq!(count(&p, None), 0);
    assert_eq!(count(&p, Some(EditCheck::Base)), 0);
    assert_eq!(count(&p, Some(EditCheck::Sentences)), 1);
    assert_eq!(count(&p, Some(EditCheck::Off)), 0);
    // Without a base: both (the default) and sentences report the dropped sentence.
    without_base(&p);
    let f = p.lint_with(&opts(None));
    let w = of(&f, "P021");
    assert_eq!(w.len(), 1, "{}", show(&f));
    assert!(w[0].message.contains("“The thing has one operation.”"));
    assert_eq!(w[0].severity, Severity::Warning);
    assert_eq!(count(&p, Some(EditCheck::Base)), 0);
    assert_eq!(count(&p, Some(EditCheck::Sentences)), 1);
    assert_eq!(count(&p, Some(EditCheck::Off)), 0);
    // A checks document without the setting keeps both; `base` reports neither edit.
    p.write(CHECKS, &checks("", "", ""));
    assert_eq!(count(&p, None), 1);
    p.write(CHECKS, &checks(":Edit check: base\n", "", ""));
    assert_eq!(count(&p, None), 0);
    // The lint tool's parameter overrides the setting for one call.
    let v: Value = serde_json::from_str(
        &tools::lint(&p.ctx, params(&p, json!({"edit_check": "sentences"}))).expect("lint"),
    )
    .expect("json");
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["rule"] == "P021")
    );
    let err = tools::lint(&p.ctx, params(&p, json!({"edit_check": "always"}))).expect_err("mode");
    assert_eq!(err.code, ErrCode::InvalidParams);
}

#[test]
fn a_base_reports_an_edit_whose_target_changed_after_it_was_written() {
    let p = Proj::valid();
    p.replace(
        SPEC,
        "The thing has one operation.",
        "The thing has one operation, open.",
    );
    for m in [None, Some(EditCheck::Base)] {
        let f = p.lint_with(&opts(m));
        let w = of(&f, "P021");
        assert_eq!(w.len(), 1, "{}", show(&f));
        assert!(w[0].message.contains("changed after the edit was written"));
        assert!(
            w[0].message
                .contains("“The thing has one operation, open.”")
        );
    }
}

fn digest_of_section(text: &str, title: &str) -> String {
    let doc = Doc::parse(Source::from_text(text));
    let idx = doc
        .headings
        .iter()
        .position(|h| h.title == title)
        .expect("section");
    base_of(&section_digest(&doc, idx))
}

fn edit(p: &Proj, action: &str, kind: &str, target: &str, body: &str) -> ToolResult {
    records::changeset_edit(
        &p.ctx,
        params(
            p,
            json!({"record": "RFC-0003", "action": action, "kind": kind, "document": "spec/thing.rst", "target": target, "body": body}),
        ),
    )
}

#[test]
fn the_edit_tool_records_the_base_of_what_the_edit_replaces() {
    let p = Proj::valid();
    let body = "Compatibility\n^^^^^^^^^^^^^\n\nThe thing stays compatible.";
    edit(&p, "add", "replace", "Compatibility", body).expect("edit");
    let cs = p.read("docs/changeset/rfc-0003.rst");
    let want = digest_of_section(&p.read(SPEC), "Compatibility");
    assert!(cs.contains(&format!("Replace: Compatibility\n~~~~~~~~~~~~~~~~~~~~~~\n\n:Base: {want}\n\nCompatibility\n^^^^^^^^^^^^^\n")), "{cs}");
    // The base agrees with the check: no P021, and staging never shows the field.
    assert!(p.rule("P021").is_empty(), "{}", show(&p.rule("P021")));
    assert!(!p.read("docs/staging/spec/thing.rst").contains(":Base:"));
    // An insert removes nothing and records no base.
    edit(
        &p,
        "add",
        "insert_after",
        "Conformance",
        "Notes\n^^^^^\n\nA note.",
    )
    .expect("insert");
    let cs = p.read("docs/changeset/rfc-0003.rst");
    assert_eq!(cs.matches(":Base:").count(), 1);
    // The target changes: P021 reports the edit; rewriting it records the base anew.
    p.replace(
        SPEC,
        "The compatibility of the thing.",
        "The compatibility of the thing, kept.",
    );
    assert_eq!(p.rule("P021").len(), 1, "{}", show(&p.rule("P021")));
    edit(&p, "replace", "replace", "Compatibility", body).expect("rewrite");
    let now = digest_of_section(&p.read(SPEC), "Compatibility");
    assert_ne!(now, want);
    assert!(
        p.read("docs/changeset/rfc-0003.rst")
            .contains(&format!(":Base: {now}"))
    );
    assert!(p.rule("P021").is_empty());
}

#[test]
fn an_edit_sees_its_dependencies_and_its_own_earlier_edits() {
    // RFC-0003 depends on RFC-0002, whose edits replace and extend Contract; an edit of
    // Contract by RFC-0003 records the base of Contract as those edits leave it.
    let p = Proj::valid();
    edit(
        &p,
        "add",
        "replace_body",
        "Contract",
        "Contract\n^^^^^^^^\n\nThe thing has three operations.",
    )
    .expect("edit");
    let staged = p.read("docs/staging/spec/thing.rst");
    let want = digest_of_section(&staged, "Contract");
    assert!(
        p.read("docs/changeset/rfc-0003.rst")
            .contains(&format!(":Base: {want}"))
    );
    assert!(p.rule("P021").is_empty(), "{}", show(&p.rule("P021")));
}

#[test]
fn promotion_refuses_an_edit_whose_target_changed() {
    let p = Proj::valid();
    p.replace(
        SPEC,
        "The thing has one operation.",
        "The thing has one operation, open.",
    );
    let before = p.snapshot();
    let err = records::changeset_promote(
        &p.ctx,
        params(&p, json!({"record": "RFC-0002", "implementation": "complete", "implementers": "S", "verification": "static", "verification_note": "n"})),
    )
    .expect_err("stale base");
    assert_eq!(err.code, ErrCode::InvariantViolation);
    assert!(
        err.message.contains("changed after the edit was written"),
        "{}",
        err.message
    );
    assert_eq!(p.snapshot(), before);
}
