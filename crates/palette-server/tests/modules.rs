//! A project's executable modules: the protocol, consent, failures, the write gate, and
//! the commands that grant and withdraw consent. The module is a small program the
//! tests build with `rustc` from `tests/data/module.rs`.

#[path = "../../palette/tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use common::*;
use palette::checks::Checks;
use palette::docs::Snapshot;
use palette::errors::ErrCode;
use palette::lint::{Finding, LintOptions, ModuleRun, Severity};
use palette::modules;
use palette::ops::summarize::summarize;
use palette::tools;
use palette::vfs::DiskSource;
use serde_json::{Value, json};

/// The module program, built once per test run.
fn module_program() -> &'static Path {
    static BUILT: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    let (_, path) = BUILT.get_or_init(|| {
        let dir = tempfile::tempdir().expect("build dir");
        let out = dir
            .path()
            .join(format!("module{}", std::env::consts::EXE_SUFFIX));
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/module.rs");
        let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
        let status = Command::new(rustc)
            .args(["--edition", "2024", "-O", "-o"])
            .arg(&out)
            .arg(&src)
            .status()
            .expect("run rustc");
        assert!(status.success(), "the module fixture did not build");
        (dir, out)
    });
    path
}

const PROGRAM: &str = "bin/module";

fn program_rel() -> String {
    format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX)
}

fn checks_doc(timeout: &str, missing: &str) -> String {
    format!(
        "Checks — Sample\n===============\n\n:Status: Maintained\n:Date: 2026-12-01\n\nFamilies\n--------\n\nNone.\n\nSettings\n--------\n\nNone.\n\nRules\n-----\n\nS001 Specs name no record\n~~~~~~~~~~~~~~~~~~~~~~~~~\n\n:Severity: error\n:Families: spec\n:Forbid: \\bRFC-\\d{{4}}\\b\n:Message: No record numbers.\n\nModules\n-------\n\nfixture\n~~~~~~~\n\n:Program: {}\n:Source: module-src\n:Rules: S1\n:Timeout: {timeout}\n{missing}\nLicense\n-------\n\nNone.\n",
        program_rel()
    )
}

/// A project with the module declared, its sources and its program in place.
fn project() -> Proj {
    let p = Proj::valid();
    p.write("docs/checks.rst", &checks_doc("5 s", ""));
    p.write("module-src/main.rs", "fn main() {}\n");
    install(&p);
    p
}

fn install(p: &Proj) {
    let to = p.path(&program_rel());
    std::fs::create_dir_all(to.parent().expect("bin")).expect("mkdir");
    std::fs::copy(module_program(), &to).expect("copy program");
}

fn consent(p: &Proj) -> &Path {
    p.ctx.consent.as_deref().expect("consent path")
}

fn allow(p: &Proj) {
    let snap = Snapshot::load(&DiskSource, &p.root).expect("load");
    let m = Checks::read(&snap)
        .modules
        .into_iter()
        .find(|m| m.name == "fixture")
        .expect("module");
    modules::allow(consent(p), &p.root, &m, "fixture").expect("allow");
}

fn lint(p: &Proj, run: ModuleRun) -> Vec<Finding> {
    p.lint_with(&LintOptions {
        edit_check: None,
        link_check: None,
        modules: run,
        paths: Vec::new(),
    })
}

fn consented(p: &Proj) -> Vec<Finding> {
    lint(p, ModuleRun::Consented(Some(consent(p).to_path_buf())))
}

fn rule<'a>(f: &'a [Finding], id: &str) -> Vec<&'a Finding> {
    f.iter().filter(|x| x.rule == id).collect()
}

#[test]
fn a_module_runs_only_while_the_users_consent_matches() {
    let p = project();
    let f = consented(&p);
    assert!(rule(&f, "S101").is_empty());
    let n = rule(&f, "P024");
    assert_eq!(n.len(), 1, "{}", show(&f));
    assert!(n[0].message.contains("has not allowed it"));
    assert!(n[0].message.contains("palette allow"));
    allow(&p);
    let f = consented(&p);
    let s = rule(&f, "S101");
    assert_eq!(s.len(), 1, "{}", show(&f));
    assert_eq!(s[0].severity, Severity::Warning);
    assert_eq!(s[0].file, "docs/spec/thing.rst");
    // The module read the protocol and the graph, and saw no other environment.
    assert!(s[0].message.contains("protocol true"), "{}", s[0].message);
    assert!(s[0].message.contains("secret false"), "{}", s[0].message);
    assert!(!s[0].message.contains("sections 0"), "{}", s[0].message);
    // Rebuilding the program from unchanged sources keeps the consent.
    std::fs::remove_file(p.path(&program_rel())).expect("remove");
    install(&p);
    assert_eq!(rule(&consented(&p), "S101").len(), 1);
    // A changed source file ends it, and so does a changed declaration.
    p.write("module-src/main.rs", "fn main() { println!(); }\n");
    let f = consented(&p);
    assert!(rule(&f, "S101").is_empty());
    assert!(rule(&f, "P024")[0].message.contains("changed since"));
    allow(&p);
    assert_eq!(rule(&consented(&p), "S101").len(), 1);
    p.write("docs/checks.rst", &checks_doc("6 s", ""));
    assert!(rule(&consented(&p), "S101").is_empty());
    allow(&p);
    assert_eq!(rule(&consented(&p), "S101").len(), 1);
    // Revoking ends it; without a consent file nothing runs.
    assert!(modules::revoke(consent(&p), &p.root, "fixture").expect("revoke"));
    assert!(rule(&consented(&p), "S101").is_empty());
    assert!(rule(&lint(&p, ModuleRun::Consented(None)), "S101").is_empty());
}

#[test]
fn run_modules_runs_every_module_without_consent() {
    let p = project();
    let f = lint(&p, ModuleRun::All);
    assert_eq!(rule(&f, "S101").len(), 1, "{}", show(&f));
    assert!(rule(&f, "P024").is_empty());
}

#[test]
fn a_failing_module_is_p023_and_drops_no_other_finding() {
    for (mode, timeout, needle) in [
        ("fail", "5 s", "exited with"),
        ("garbage", "5 s", "not one JSON object"),
        ("undeclared", "5 s", "rule `T1`"),
        ("sleep", "1 s", "longer than its timeout of 1 s"),
    ] {
        let p = project();
        p.write("docs/checks.rst", &checks_doc(timeout, ""));
        p.write("module-mode", mode);
        p.replace(
            "docs/spec/thing.rst",
            "one operation.",
            "one operation (RFC-0001).",
        );
        let f = lint(&p, ModuleRun::All);
        let fail = rule(&f, "P023");
        assert_eq!(fail.len(), 1, "{mode}: {}", show(&f));
        assert_eq!(fail[0].severity, Severity::Error);
        assert_eq!(fail[0].file, "docs/checks.rst");
        assert!(
            fail[0].message.contains(needle),
            "{mode}: {}",
            fail[0].message
        );
        assert_eq!(
            rule(&f, "S001").len(),
            1,
            "{mode}: the declarative rule still reports"
        );
        if mode == "undeclared" {
            assert_eq!(rule(&f, "S103").len(), 1, "the declared finding stays");
            assert!(rule(&f, "T1").is_empty());
        }
    }
}

#[test]
fn a_missing_program_is_reported_with_its_missing_text() {
    let p = project();
    p.write(
        "docs/checks.rst",
        &checks_doc("5 s", ":Missing: Build it with ``make module``.\n"),
    );
    std::fs::remove_file(p.path(&program_rel())).expect("remove");
    let f = lint(&p, ModuleRun::All);
    let n = rule(&f, "P024");
    assert_eq!(n.len(), 1, "{}", show(&f));
    assert!(
        n[0].message
            .contains("is missing; Build it with ``make module``.")
    );
}

#[test]
fn inside_a_write_tool_a_module_checks_the_would_be_text() {
    let p = project();
    allow(&p);
    let before = p.snapshot();
    // The summary reaches the disk only if the gate passes; the module sees it first.
    let err = summarize(
        &p.ctx,
        params(
            &p,
            json!({"node": "docs/spec/thing.rst#Contract", "summary": "MODULE-STOP"}),
        ),
    )
    .expect_err("the module stops it");
    assert_eq!(err.code, ErrCode::InvariantViolation);
    assert!(err.message.contains("S102"), "{}", err.message);
    assert_eq!(p.snapshot(), before);
    summarize(
        &p.ctx,
        params(
            &p,
            json!({"node": "docs/spec/thing.rst#Contract", "summary": "One operation."}),
        ),
    )
    .expect("an ordinary summary passes");
}

#[test]
fn the_lint_tool_and_palette_check_report_a_modules_findings() {
    let p = project();
    allow(&p);
    let v: Value =
        serde_json::from_str(&tools::lint(&p.ctx, params(&p, json!({}))).expect("lint tool"))
            .expect("json");
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["rule"] == "S101")
    );
    // The command line, with its own consent file under a configuration folder.
    let config = tempfile::tempdir().expect("config");
    let bin = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_palette"))
            .args(args)
            .env("XDG_CONFIG_HOME", config.path())
            .env("APPDATA", config.path())
            .env("HOME", config.path())
            .env("PALETTE_TEST_SECRET", "1")
            .output()
            .expect("run")
    };
    let root = p.arg();
    let out = bin(&["check", &root]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("warning P024") && !text.contains("S101"),
        "{text}"
    );
    let out = bin(&["check", &root, "--run-modules"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("warning S101") && text.contains("secret false"),
        "{text}"
    );
    let out = bin(&["allow", &root, "fixture"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(":Program: bin/module") && text.contains("sources digest: "),
        "{text}"
    );
    let text = String::from_utf8_lossy(&bin(&["check", &root]).stdout).to_string();
    assert!(text.contains("warning S101"), "{text}");
    let out = bin(&["revoke", &root, "fixture"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("revoked"));
    let text = String::from_utf8_lossy(&bin(&["check", &root]).stdout).to_string();
    assert!(text.contains("warning P024"), "{text}");
    assert_eq!(bin(&["allow", &root, "nothing"]).status.code(), Some(1));
    assert_eq!(bin(&["allow", &root]).status.code(), Some(2));
    assert_eq!(
        bin(&["check", &root, "--edit-check", "never"])
            .status
            .code(),
        Some(2)
    );
}
