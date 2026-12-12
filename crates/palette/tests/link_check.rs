//! P004 in each link check mode, with the setting, its overrides and the write gate
//! (RFC-0007).

mod common;

use common::*;
use palette::checks::LinkCheck;
use palette::errors::ErrCode;
use palette::lint::{Finding, LintOptions, ModuleRun};
use palette::ops::records;
use palette::tools;
use serde_json::{Value, json};

const CHECKS: &str = "docs/checks.rst";
const DESIGN: &str = "docs/design/overview.rst";
const SOURCE: &str = "link target `../../src/missing.rs` does not exist";

fn checks(settings: &str) -> String {
    format!(
        "Checks — Sample\n===============\n\n:Status: Maintained\n:Date: 2026-12-01\n\nFamilies\n--------\n\nNone.\n\nSettings\n--------\n\n{settings}\nRules\n-----\n\nNone.\n\nModules\n-------\n\nNone.\n\nLicense\n-------\n\nNone.\n"
    )
}

fn opts(mode: Option<LinkCheck>) -> LintOptions {
    LintOptions {
        edit_check: None,
        link_check: mode,
        modules: ModuleRun::Consented(None),
        paths: Vec::new(),
    }
}

/// A link of each kind P004 reads, in the design document: into the source, to a
/// missing record, to a missing anchor, into `_palette/` and out of the file system.
fn with_links() -> Proj {
    let p = Proj::valid();
    let up = "../".repeat(64);
    p.replace(
        DESIGN,
        "The specification is in `the thing spec <../spec/thing.rst>`_.",
        &format!(
            "The specification is in `the thing spec <../spec/thing.rst>`_. The source\nis `the source <../../src/missing.rs>`_, the record `a record\n<../rfc/rfc-0009-missing.rst>`_, the section `a section\n<../spec/thing.rst#no-such-section>`_, the backlog `the backlog\n<../../_palette/backlog.rst>`_ and the outside `the outside <{up}x.rst>`_."
        ),
    );
    p
}

fn p004(f: &[Finding]) -> Vec<String> {
    f.iter()
        .filter(|x| x.rule == "P004")
        .map(|x| x.message.clone())
        .collect()
}

/// Every P004 finding but the one about the source file, in both modes.
fn assert_kept(m: &[String]) {
    for needle in [
        "link target `../rfc/rfc-0009-missing.rst` does not exist",
        "link anchor `#no-such-section` does not exist",
        "must not link into `_palette/`",
        "leaves the file system root",
    ] {
        assert!(m.iter().any(|x| x.contains(needle)), "{needle}: {m:?}");
    }
}

#[test]
fn all_reports_every_missing_target_and_is_the_default() {
    let p = with_links();
    for mode in [None, Some(LinkCheck::All)] {
        let m = p004(&p.lint_with(&opts(mode)));
        assert!(m.iter().any(|x| x.contains(SOURCE)), "{m:?}");
        assert_kept(&m);
        assert_eq!(m.len(), 5, "{m:?}");
    }
}

#[test]
fn documents_leaves_only_a_target_outside_the_documents_unreported() {
    let p = with_links();
    let m = p004(&p.lint_with(&opts(Some(LinkCheck::Documents))));
    assert!(!m.iter().any(|x| x.contains(SOURCE)), "{m:?}");
    assert_kept(&m);
    assert_eq!(m.len(), 4, "{m:?}");
}

#[test]
fn the_setting_selects_the_mode_and_an_override_wins() {
    let p = with_links();
    p.write(CHECKS, &checks(":Link check: documents\n"));
    let m = p004(&p.lint());
    assert!(!m.iter().any(|x| x.contains(SOURCE)), "{m:?}");
    assert_kept(&m);
    let m = p004(&p.lint_with(&opts(Some(LinkCheck::All))));
    assert!(m.iter().any(|x| x.contains(SOURCE)), "{m:?}");
    p.write(CHECKS, &checks(":Link check: all\n"));
    assert!(p004(&p.lint()).iter().any(|x| x.contains(SOURCE)));
    let m = p004(&p.lint_with(&opts(Some(LinkCheck::Documents))));
    assert!(!m.iter().any(|x| x.contains(SOURCE)), "{m:?}");
}

#[test]
fn an_unknown_setting_is_p022() {
    let p = Proj::valid();
    p.write(CHECKS, &checks(":Link check: everything\n"));
    let f = p.lint();
    assert!(
        has(&f, "P022", CHECKS, "`:Link check:` is `everything`"),
        "{}",
        show(&f)
    );
}

#[test]
fn the_lint_tool_takes_the_mode_and_refuses_an_unknown_one() {
    let p = with_links();
    let messages = |mode: &str| -> Vec<String> {
        let v: Value = serde_json::from_str(
            &tools::lint(&p.ctx, params(&p, json!({"link_check": mode}))).expect("lint"),
        )
        .expect("json");
        v["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .filter(|x| x["rule"] == "P004")
            .map(|x| x["message"].as_str().unwrap_or("").to_string())
            .collect()
    };
    assert!(!messages("documents").iter().any(|x| x.contains(SOURCE)));
    assert!(messages("all").iter().any(|x| x.contains(SOURCE)));
    let err = tools::lint(&p.ctx, params(&p, json!({"link_check": "some"}))).expect_err("mode");
    assert_eq!(err.code, ErrCode::InvalidParams);
}

fn create(p: &Proj) -> Result<palette::ops::WriteResult, palette::errors::PalError> {
    records::record_create(
        &p.ctx,
        params(
            p,
            json!({
                "kind": "rfc", "title": "Epsilon", "authors": "A", "areas": "thing",
                "description": "D.",
                "sections": {"Summary": "The source is `the source <../../src/missing.rs>`_."}
            }),
        ),
    )
}

#[test]
fn a_write_tool_gate_follows_the_setting() {
    let p = Proj::valid();
    let err = create(&p).expect_err("gate");
    assert_eq!(err.code, ErrCode::InvariantViolation, "{}", err.message);
    assert!(err.message.contains("missing.rs"), "{}", err.message);
    p.write(CHECKS, &checks(":Link check: documents\n"));
    create(&p).expect("create under documents");
}
