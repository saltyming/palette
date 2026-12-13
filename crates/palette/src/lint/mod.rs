//! The lint engine: palette's rules P001 to P026 and the project's own rules over a
//! project snapshot.
//!
//! Owns the [`Finding`] type, the derived analysis shared by the rules (records,
//! changesets, staging plan, record document states), the options a run takes (the
//! edit check mode, which modules run) and the ordering of results. Each rule group
//! lives in its own submodule; the heuristic patterns are in `patterns`. Does not
//! write files.
//! Entry points: [`run`], [`run_with`], [`Analysis::build`], [`filter_paths`].

mod changes;
mod directive;
mod license;
mod links;
pub mod patterns;
mod project;
mod relations;
mod staging;
mod stray;
mod structure;
mod summaries;
mod syntax;
mod work;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::changeset::{self, Changeset, RecordState, StagingPlan};
use crate::checks::{Checks, EditCheck, LinkCheck};
use crate::docs::{DocFile, Snapshot};
use crate::records::{Dependencies, RecId, Records};
use crate::vfs::FileSource;

/// `error` or `warning`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Must be fixed; blocks write tools.
    Error,
    /// Worth fixing; never blocks.
    Warning,
}

impl Severity {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// One lint finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Rule id: `P001` to `P026` for palette's own rules, or a project rule's id.
    pub rule: String,
    /// Severity.
    pub severity: Severity,
    /// Project-relative file with `/` separators.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// What is wrong and how to fix it.
    pub message: String,
}

impl Finding {
    pub(crate) fn error(
        rule: &str,
        f: &DocFile,
        line0: usize,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            rule: rule.to_string(),
            severity: Severity::Error,
            file: f.rel.clone(),
            line: line0 + 1,
            message: message.into(),
        }
    }

    pub(crate) fn warning(
        rule: &str,
        f: &DocFile,
        line0: usize,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            severity: Severity::Warning,
            ..Finding::error(rule, f, line0, message)
        }
    }

    pub(crate) fn at(
        rule: &str,
        severity: Severity,
        rel: &str,
        line0: usize,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            rule: rule.to_string(),
            severity,
            file: rel.to_string(),
            line: line0 + 1,
            message: message.into(),
        }
    }
}

/// Facts derived from a snapshot that several rules and the write tools share.
pub struct Analysis {
    /// Records with their relations.
    pub records: Records,
    /// Changesets by record.
    pub sets: BTreeMap<RecId, Changeset>,
    /// The staging plan.
    pub plan: StagingPlan,
    /// The document state each record's edits see, by record.
    pub states: BTreeMap<RecId, RecordState>,
}

impl Analysis {
    /// Derives records, changesets, the staging plan and each record's document state
    /// from `snap`.
    pub fn build(snap: &Snapshot) -> Analysis {
        Self::selected(snap, changeset::plan::States::All)
    }

    pub(crate) fn selected(snap: &Snapshot, requested: changeset::plan::States) -> Self {
        let records = Records::build(snap);
        let sets = changeset::collect(snap);
        let (plan, shared) = changeset::plan::analyze(
            snap,
            &records,
            &sets,
            &Dependencies::new(&records),
            requested,
        );
        let states = changeset::owned(shared);
        Analysis {
            records,
            sets,
            plan,
            states,
        }
    }

    /// Derives records, changesets and the staging plan, without each record's document
    /// state: what the graph needs, at a fraction of the cost. The lint needs
    /// [`Analysis::build`].
    pub fn build_for_graph(snap: &Snapshot) -> Analysis {
        Self::selected(snap, changeset::plan::States::None)
    }
}

pub(crate) struct Cx<'a> {
    pub src: &'a dyn FileSource,
    pub snap: &'a Snapshot,
    pub an: &'a Analysis,
    pub opts: &'a LintOptions,
    pub checks: Checks,
    pub deps: Dependencies<'a>,
}

/// Which of the project's executable modules a run starts.
#[derive(Clone, Debug)]
pub enum ModuleRun {
    /// Those the consent file at this path allows as they are now; none without a path.
    Consented(Option<PathBuf>),
    /// Every declared module (`palette check --run-modules`): a project's own build
    /// and CI, where running the project's code is the act already under way.
    All,
}

/// How a lint run is made.
#[derive(Clone, Debug)]
pub struct LintOptions {
    /// The edit check mode, over the checks document's setting.
    pub edit_check: Option<EditCheck>,
    /// The link check mode, over the checks document's setting.
    pub link_check: Option<LinkCheck>,
    /// Which modules run.
    pub modules: ModuleRun,
    /// The project-relative paths being checked, passed to modules; empty for all.
    pub paths: Vec<String>,
}

impl Default for LintOptions {
    /// The setting's edit and link check modes, and no module run: each declared
    /// module is reported as not run.
    fn default() -> LintOptions {
        LintOptions {
            edit_check: None,
            link_check: None,
            modules: ModuleRun::Consented(None),
            paths: Vec::new(),
        }
    }
}

/// Runs every rule with the default options; errors come first, then by file and line.
pub fn run(src: &dyn FileSource, snap: &Snapshot, an: &Analysis) -> Vec<Finding> {
    run_with(src, snap, an, &LintOptions::default())
}

/// Runs every rule, palette's and the project's; errors come first, then by file and
/// line.
pub fn run_with(
    src: &dyn FileSource,
    snap: &Snapshot,
    an: &Analysis,
    opts: &LintOptions,
) -> Vec<Finding> {
    run_rules(
        src,
        snap,
        an,
        opts,
        &an.states,
        Dependencies::new(&an.records),
    )
}

pub(super) type States<S> = BTreeMap<RecId, changeset::DocumentState<S>>;

/// The command and MCP handlers need only the graph inputs once lint finishes.
/// Keep shared document versions for the duration of the checks.
pub(crate) fn analyze(
    src: &dyn FileSource,
    snap: &Snapshot,
    opts: &LintOptions,
) -> (Analysis, Vec<Finding>) {
    let mut an = Analysis {
        records: Records::build(snap),
        sets: changeset::collect(snap),
        plan: StagingPlan::default(),
        states: BTreeMap::new(),
    };
    let deps = Dependencies::new(&an.records);
    let (plan, states) = changeset::plan::analyze(
        snap,
        &an.records,
        &an.sets,
        &deps,
        changeset::plan::States::All,
    );
    an.plan = plan;
    let findings = run_rules(src, snap, &an, opts, &states, deps);
    (an, findings)
}

fn run_rules<S: std::borrow::Borrow<crate::text::Source>>(
    src: &dyn FileSource,
    snap: &Snapshot,
    an: &Analysis,
    opts: &LintOptions,
    states: &States<S>,
    deps: Dependencies<'_>,
) -> Vec<Finding> {
    let cx = Cx {
        deps,
        src,
        snap,
        an,
        opts,
        checks: Checks::read(snap),
    };
    let mut out = Vec::new();
    syntax::check(&cx, &mut out);
    directive::check(&cx, &mut out);
    structure::check(&cx, &mut out);
    links::check(&cx, states, &mut out);
    relations::check(&cx, states, &mut out);
    changes::check(&cx, states, &mut out);
    work::check(&cx, &mut out);
    stray::check(&cx, &mut out);
    summaries::check(&cx, &mut out);
    staging::check(&cx, states, &mut out);
    license::check(&cx, &mut out);
    project::check(&cx, &mut out);
    out.sort_by(|a, b| {
        (a.severity, &a.file, a.line, &a.rule, &a.message)
            .cmp(&(b.severity, &b.file, b.line, &b.rule, &b.message))
    });
    out.dedup();
    out
}

/// Keeps the findings whose file is one of `paths`, or lies inside one of them when a
/// path is a folder. Paths are project-relative (`/`) or absolute.
pub fn filter_paths(findings: Vec<Finding>, root: &Path, paths: &[PathBuf]) -> Vec<Finding> {
    let wanted: Vec<String> = paths
        .iter()
        .map(|p| {
            let rel = p.strip_prefix(root).unwrap_or(p);
            rel.components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect();
    findings
        .into_iter()
        .filter(|f| {
            wanted
                .iter()
                .any(|w| w.is_empty() || f.file == *w || f.file.starts_with(&format!("{w}/")))
        })
        .collect()
}

/// Renders findings as one JSON object per line inside a JSON document.
pub fn to_json(findings: &[Finding]) -> String {
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    let warnings = findings.len() - errors;
    let mut out = format!("{{\"errors\": {errors}, \"warnings\": {warnings}, \"findings\": [");
    for (i, f) in findings.iter().enumerate() {
        out.push_str(if i == 0 { "\n  " } else { ",\n  " });
        out.push_str(
            &serde_json::json!({
                "rule": f.rule,
                "severity": f.severity.as_str(),
                "file": f.file,
                "line": f.line,
                "message": f.message,
            })
            .to_string(),
        );
    }
    out.push_str(if findings.is_empty() { "]}" } else { "\n]}" });
    out
}

/// Renders findings for the command line: `file:line: severity Pnnn message`.
pub fn to_text(findings: &[Finding]) -> String {
    let mut out = String::new();
    for f in findings {
        out.push_str(&format!(
            "{}:{}: {} {} {}\n",
            f.file,
            f.line,
            f.severity.as_str(),
            f.rule,
            f.message
        ));
    }
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    out.push_str(&format!(
        "{errors} error(s), {} warning(s)\n",
        findings.len() - errors
    ));
    out
}
