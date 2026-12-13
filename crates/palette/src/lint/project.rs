//! The project's own rules: P022 (an invalid checks document), the declarative rules
//! it declares, and its executable modules with P023 (a module failed) and P024 (a
//! module did not run).
//!
//! A module receives the graph of the snapshot under check, with the text of every
//! document the snapshot holds differently from the disk, so inside a write tool it
//! checks the would-be result.

use serde_json::{Value, json};

use super::{Cx, Finding, ModuleRun, Severity};
use crate::checks::{Module, RuleTest};
use crate::graph::Graph;
use crate::modules;

pub(super) fn check(cx: &Cx, out: &mut Vec<Finding>) {
    let ch = &cx.checks;
    let Some(rel) = ch.rel.clone() else { return };
    for (line, msg) in &ch.problems {
        out.push(Finding::at("P022", Severity::Error, &rel, *line, msg));
    }
    committed_families(cx, &rel, out);
    declarative(cx, out);
    run_modules(cx, &rel, out);
}

/// P027: with a layout, the checks document's `Families` section and `layout.rst` place
/// the committed families alike, so a checkout without `_palette/` checks what the
/// author's tools check.
fn committed_families(cx: &Cx, rel: &str, out: &mut Vec<Finding>) {
    use crate::layout::{Family, Placement};
    let ch = &cx.checks;
    if cx.snap.inferred || ch.families.is_empty() {
        return;
    }
    for (fam, path, line) in &ch.families {
        let placed = cx.snap.layout.placement(*fam);
        if placed != Placement::Path(path.clone()) {
            out.push(Finding::at(
                "P027",
                Severity::Error,
                rel,
                *line,
                format!(
                    "the checks document places `{}` at `{path}` and layout.rst at `{}`; a checkout without _palette/ would check the other place, so make them agree",
                    fam.key(),
                    placed.text()
                ),
            ));
        }
    }
    for fam in Family::ALL {
        if matches!(fam, Family::Checks) || ch.families.iter().any(|(f, _, _)| *f == fam) {
            continue;
        }
        if let Placement::Path(p) = cx.snap.layout.placement(fam)
            && cx.snap.layout.placements.contains_key(&fam)
        {
            out.push(Finding::at(
                "P027",
                Severity::Warning,
                rel,
                ch.families_line.unwrap_or(0),
                format!(
                    "layout.rst places `{}` at `{p}`, which the Families section leaves out, so a checkout without _palette/ does not check it",
                    fam.key()
                ),
            ));
        }
    }
}

/// The lines `lines` of `doc`, each with its leading and trailing whitespace removed,
/// joined by one space, with the offset in the joined text where each line begins: a
/// forbid pattern reads a block of prose this way, so a phrase a line break splits
/// matches as it would on one line.
fn joined(doc: &crate::rst::Doc, lines: std::ops::Range<usize>) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(lines.len());
    for i in lines {
        if !starts.is_empty() {
            text.push(' ');
        }
        starts.push(text.len());
        text.push_str(doc.src.text(i).trim());
    }
    (text, starts)
}

fn declarative(cx: &Cx, out: &mut Vec<Finding>) {
    for rule in &cx.checks.rules {
        for f in &cx.snap.files {
            let Some(fam) = f.role.family() else { continue };
            if !rule.families.contains(&fam) {
                continue;
            }
            let Some(doc) = &f.doc else { continue };
            match &rule.test {
                RuleTest::Forbid(re) => {
                    for block in doc.prose_blocks() {
                        let (text, starts) = joined(doc, block.clone());
                        for m in re.find_iter(&text) {
                            let at = starts.partition_point(|&s| s <= m.start()) - 1;
                            out.push(Finding::at(
                                &rule.id,
                                rule.severity,
                                &f.rel,
                                block.start + at,
                                format!("{} (`{}`)", rule.message, m.as_str()),
                            ));
                        }
                    }
                }
                RuleTest::Require { field, values } => {
                    let header = doc.header_fields();
                    match header.iter().find(|x| x.name == *field) {
                        None => out.push(Finding::at(
                            &rule.id,
                            rule.severity,
                            &f.rel,
                            doc.title().map(|t| t.line).unwrap_or(0),
                            format!("{} (no `:{field}:` field)", rule.message),
                        )),
                        Some(x) => {
                            if let Some(vs) = values
                                && !vs.iter().any(|v| v == x.value.trim())
                            {
                                out.push(Finding::at(
                                    &rule.id,
                                    rule.severity,
                                    &f.rel,
                                    x.start,
                                    format!(
                                        "{} (`:{field}:` is `{}`; allowed: {})",
                                        rule.message,
                                        x.value.trim(),
                                        vs.join(", ")
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The documents the snapshot holds differently from the disk: in a write tool's lint
/// gate, the ones the write changes.
fn changed_documents(cx: &Cx) -> Vec<Value> {
    let mut out = Vec::new();
    for f in &cx.snap.files {
        let Some(doc) = &f.doc else { continue };
        let now = doc.src.to_bytes();
        let on_disk = std::fs::read(&f.path).ok();
        if on_disk.as_deref() != Some(now.as_slice()) {
            out.push(json!({ "path": f.rel, "text": doc.src.to_text() }));
        }
    }
    out
}

/// The module protocol's input.
fn input(cx: &Cx) -> String {
    let g = Graph::build(cx.snap, cx.an);
    let nodes: Vec<Value> = g
        .nodes
        .iter()
        .map(|n| {
            json!({
                "id": n.id,
                "kind": n.kind.key(),
                "title": n.title,
                "file": g.texts[n.text_of].rel,
                "line": n.start + 1,
                "end": n.end,
                "family": n.family,
                "status": n.status,
                "digest": n.digest,
                "summary": n.summary.as_ref().map(|s| json!({
                    "text": s.text, "base": s.base, "stale": s.stale,
                })),
            })
        })
        .collect();
    let edges: Vec<Value> = g
        .edges
        .iter()
        .map(|e| {
            json!({
                "from": g.nodes[e.from].id,
                "to": g.nodes[e.to].id,
                "kind": e.kind.key(),
                "note": e.note,
            })
        })
        .collect();
    json!({
        "protocol": modules::PROTOCOL,
        "palette": env!("CARGO_PKG_VERSION"),
        "root": cx.snap.root.to_string_lossy(),
        "graph": { "nodes": nodes, "edges": edges },
        "documents": changed_documents(cx),
        "paths": cx.opts.paths,
    })
    .to_string()
}

fn not_run(rel: &str, m: &Module, why: String, out: &mut Vec<Finding>) {
    out.push(Finding::at(
        "P024",
        Severity::Warning,
        rel,
        m.line,
        format!("module `{}` was not run: {why}", m.name),
    ));
}

fn run_modules(cx: &Cx, rel: &str, out: &mut Vec<Finding>) {
    let root = &cx.snap.root;
    let mut input_text: Option<String> = None;
    for m in &cx.checks.modules {
        if let ModuleRun::Consented(path) = &cx.opts.modules
            && let Err(why) = modules::consent_for(path.as_deref(), root, m)
        {
            not_run(rel, m, why, out);
            continue;
        }
        let program = m.program.split('/').fold(root.clone(), |a, c| a.join(c));
        if !program.is_file() {
            let what = m
                .missing
                .clone()
                .unwrap_or_else(|| "build or restore it, then check again".to_string());
            not_run(
                rel,
                m,
                format!("its program `{}` is missing; {what}", m.program),
                out,
            );
            continue;
        }
        let text = input_text.get_or_insert_with(|| input(cx));
        let outcome = modules::run(m, root, &program, text);
        for f in outcome.findings {
            out.push(Finding {
                rule: f.rule,
                severity: f.severity,
                file: f.file,
                line: f.line,
                message: f.message,
            });
        }
        for why in outcome.failures {
            out.push(Finding::at(
                "P023",
                Severity::Error,
                rel,
                m.line,
                format!("module `{}` failed: {why}", m.name),
            ));
        }
    }
}
