//! The tool functions behind the MCP handlers: read tools return text, write tools
//! return a [`WriteResult`]. Kept free of the MCP types so tests call them directly.
//!
//! Owns input checks common to read tools (project resolution, path filters) and
//! rendering. The write tools themselves are in `ops`.
//! Entry points: [`lint`], [`status`], [`layout`], [`template`], [`search`],
//! [`related`], [`read`], and the text renderers the command line uses.

use std::path::PathBuf;

use crate::docs::Snapshot;
use crate::errors::{PalError, Res};
use crate::graph::{EdgeKind, Graph, NodeKind, SearchQuery};
use crate::layout::Family;
use crate::lint::{self, Analysis};
use crate::ops::Ctx;
use crate::params::{
    LayoutParams, LintParams, ReadParams, RelatedParams, SearchParams, StatusParams, TemplateParams,
};
use crate::records::RecId;
use crate::schema::template_text;
use crate::vfs::DiskSource;

fn load(ctx: &Ctx, project: &str) -> Res<Snapshot> {
    let root = ctx.roots.resolve_project(project)?;
    Snapshot::load(&DiskSource, &root)
}

/// The edit check mode a caller gave, or `invalid_params`.
pub fn edit_check_param(raw: Option<&str>) -> Res<Option<crate::checks::EditCheck>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(m) => crate::checks::EditCheck::parse(m).map(Some).ok_or_else(|| {
            PalError::invalid(format!(
                "`edit_check` is both, base, sentences or off, not `{m}`"
            ))
        }),
    }
}

/// The link check mode a caller gave, or `invalid_params`.
pub fn link_check_param(raw: Option<&str>) -> Res<Option<crate::checks::LinkCheck>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(m) => crate::checks::LinkCheck::parse(m).map(Some).ok_or_else(|| {
            PalError::invalid(format!("`link_check` is all or documents, not `{m}`"))
        }),
    }
}

/// `palette_lint`.
pub fn lint(ctx: &Ctx, p: LintParams) -> Res<String> {
    let mode = edit_check_param(p.edit_check.as_deref())?;
    let links = link_check_param(p.link_check.as_deref())?;
    let snap = load(ctx, &p.project)?;
    let an = Analysis::build(&snap);
    let paths: Vec<String> = p.paths.clone().unwrap_or_default();
    let opts = ctx.lint_options(
        mode,
        links,
        paths.iter().map(|s| s.trim().to_string()).collect(),
    );
    let mut findings = lint::run_with(&DiskSource, &snap, &an, &opts);
    if let Some(paths) = p.paths.filter(|v| !v.is_empty()) {
        let mut list: Vec<PathBuf> = Vec::new();
        for raw in paths {
            let path = PathBuf::from(raw.trim());
            if path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(PalError::invalid(format!(
                    "path `{raw}` contains `..`; give a project-relative path"
                )));
            }
            list.push(path);
        }
        findings = lint::filter_paths(findings, &snap.root, &list);
    }
    Ok(lint::to_json(&findings))
}

/// `palette_status`.
pub fn status(ctx: &Ctx, p: StatusParams) -> Res<String> {
    let snap = load(ctx, &p.project)?;
    let an = Analysis::build(&snap);
    let findings = lint::run_with(
        &DiskSource,
        &snap,
        &an,
        &ctx.lint_options(None, None, Vec::new()),
    );
    let record = match p.record.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => Some(RecId::parse(r).ok_or_else(|| {
            PalError::invalid(format!("`{r}` is not a record identifier (`RFC-0001`)"))
        })?),
        None => None,
    };
    if let Some(id) = record
        && an.records.get(id).is_none()
    {
        return Err(PalError::not_found(format!("{id} does not exist")));
    }
    Ok(crate::status::summary(&snap, &an, &findings, record))
}

/// `palette_layout`.
pub fn layout(ctx: &Ctx, p: LayoutParams) -> Res<String> {
    let snap = load(ctx, &p.project)?;
    let loc = &snap.loc;
    let mut families = serde_json::Map::new();
    for fam in Family::ALL {
        let path = match fam {
            Family::Backlog
            | Family::State
            | Family::Principles
            | Family::Glossary
            | Family::Contributing
            | Family::Checks => loc.file_of(fam),
            Family::Phase => loc.phase_root().join("phase-<N>").join("phase.rst"),
            Family::Deliverable => loc
                .deliverable_root()
                .join("phase-<N>")
                .join("deliverables")
                .join("deliverable-<N>-<slug>.rst"),
            other => loc.dir_of(other),
        };
        families.insert(
            fam.key().to_string(),
            serde_json::json!({
                "placement": loc.placement(fam).text(),
                "path": path.display().to_string(),
            }),
        );
    }
    let problems: Vec<String> = snap
        .layout
        .problems
        .iter()
        .map(|p| format!("line {}: {}", p.line + 1, p.message))
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "project": snap.root.display().to_string(),
        "families": families,
        "checker": snap.layout.checker.as_ref().map(|c| c.0.clone()),
        "problems": problems,
    }))
    .map_err(|e| PalError::invalid(e.to_string()))
}

/// `palette_template`.
pub fn template(p: TemplateParams) -> Res<String> {
    let name = p.family.trim().to_ascii_lowercase();
    if name == "staging" {
        return Err(PalError::invalid(
            "staging documents are generated from the documents changesets edit and have no template; use `design` or `spec`",
        ));
    }
    template_text(&name).map(str::to_string).ok_or_else(|| {
        PalError::invalid(format!(
            "unknown template `{name}`; available: backlog, phase, deliverable, state, rfc, adr, changeset, design, spec, principles, glossary, layout, house-style, rubrics"
        ))
    })
}

fn graph(ctx: &Ctx, project: &str) -> Res<Graph> {
    let snap = load(ctx, project)?;
    let an = Analysis::build_for_graph(&snap);
    Ok(Graph::build(&snap, &an))
}

/// The JSON a node is listed with: identifier, kind, title, location, family, status
/// and summary with its stale flag.
pub fn node_json(g: &Graph, n: usize) -> serde_json::Value {
    let node = &g.nodes[n];
    serde_json::json!({
        "id": node.id,
        "kind": node.kind.key(),
        "title": node.title,
        "file": g.texts[node.text_of].rel,
        "line": node.start + 1,
        "family": node.family,
        "status": node.status,
        "summary": node.summary.as_ref().map(|s| serde_json::json!({
            "text": s.text,
            "stale": s.stale,
        })),
    })
}

fn list(raw: Option<Vec<String>>) -> Vec<String> {
    raw.unwrap_or_default()
        .into_iter()
        .flat_map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// `palette_search` as a JSON value.
pub fn search_value(ctx: &Ctx, p: SearchParams) -> Res<serde_json::Value> {
    if p.query.trim().is_empty() {
        return Err(PalError::invalid(
            "`query` is empty; give the words to look for",
        ));
    }
    let mut kinds = Vec::new();
    for k in list(p.kinds) {
        kinds.push(NodeKind::from_key(&k).ok_or_else(|| {
            PalError::invalid(format!(
                "unknown kind `{k}`; use document, section, record, edit, item, entry or term"
            ))
        })?);
    }
    let families = list(p.families);
    for f in &families {
        if Family::from_key(f).is_none() {
            return Err(PalError::invalid(format!("unknown family `{f}`")));
        }
    }
    let limit = p.limit.unwrap_or(20);
    if limit == 0 || limit > 200 {
        return Err(PalError::invalid("`limit` is between 1 and 200"));
    }
    let g = graph(ctx, &p.project)?;
    let hits = g.search(&SearchQuery {
        query: p.query.clone(),
        kinds,
        families,
        statuses: list(p.statuses),
        limit,
    });
    let results: Vec<serde_json::Value> = hits
        .iter()
        .map(|(n, score)| {
            let mut v = node_json(&g, *n);
            v["score"] = serde_json::json!((score * 100.0).round() / 100.0);
            v
        })
        .collect();
    Ok(serde_json::json!({ "query": p.query, "results": results }))
}

/// `palette_search`.
pub fn search(ctx: &Ctx, p: SearchParams) -> Res<String> {
    search_value(ctx, p).map(|v| pretty(&v))
}

/// `palette_related` as a JSON value.
pub fn related_value(ctx: &Ctx, p: RelatedParams) -> Res<serde_json::Value> {
    let mut kinds = Vec::new();
    for k in list(p.edges) {
        kinds.push(EdgeKind::from_key(&k).ok_or_else(|| {
            PalError::invalid(format!(
                "unknown edge kind `{k}`; use contains, depends, supersedes, related, amends, within, changes, edits, targets, links, cites, defines, uses or staged-from"
            ))
        })?);
    }
    let depth = p.depth.unwrap_or(1);
    if depth == 0 || depth > 5 {
        return Err(PalError::invalid("`depth` is between 1 and 5"));
    }
    let g = graph(ctx, &p.project)?;
    let start = g.lookup(&p.node).map_err(PalError::not_found)?;
    let related: Vec<serde_json::Value> = g
        .related(start, &kinds, depth)
        .into_iter()
        .map(|r| {
            let mut v = node_json(&g, r.node);
            v["edge"] = serde_json::json!(r.kind.key());
            v["direction"] = serde_json::json!(if r.outgoing { "out" } else { "in" });
            v["from"] = serde_json::json!(g.nodes[r.via].id);
            v["depth"] = serde_json::json!(r.depth);
            if let Some(n) = r.note {
                v["note"] = serde_json::json!(n);
            }
            v
        })
        .collect();
    Ok(serde_json::json!({ "node": node_json(&g, start), "related": related }))
}

/// `palette_related`.
pub fn related(ctx: &Ctx, p: RelatedParams) -> Res<String> {
    related_value(ctx, p).map(|v| pretty(&v))
}

/// `palette_read` as a JSON value.
pub fn read_value(ctx: &Ctx, p: ReadParams) -> Res<serde_json::Value> {
    let view = p.view.as_deref().map(str::trim).unwrap_or("both");
    let (want_m, want_s) = match view {
        "maintained" => (true, false),
        "staged" => (false, true),
        "both" => (true, true),
        other => {
            return Err(PalError::invalid(format!(
                "`as` is maintained, staged or both, not `{other}`"
            )));
        }
    };
    let g = graph(ctx, &p.project)?;
    let n = g.lookup(&p.node).map_err(PalError::not_found)?;
    let kind = g.nodes[n].kind;
    let (maintained, staged, note): (Option<String>, Option<String>, Option<&str>) =
        if !matches!(kind, NodeKind::Document | NodeKind::Section) {
            (
                Some(g.node_text(n)),
                None,
                Some("staging holds only the maintained documents; this node is read as written"),
            )
        } else if g.is_staged(n) {
            let m = g.maintained_of(n).map(|m| g.node_text(m));
            let note = m
                .is_none()
                .then_some("created by an accepted changeset; not in the maintained documents");
            (m, Some(g.node_text(n)), note)
        } else {
            let m = Some(g.node_text(n));
            match g.staged_of(n) {
                Some(s) => (m, Some(g.node_text(s)), None),
                None if g.has_mirror(n) => (
                    m,
                    None,
                    Some("not in staging: an accepted changeset deletes or renames it"),
                ),
                None => {
                    let same = m.clone();
                    (
                        m,
                        same,
                        Some("no accepted changeset edits this document; staging reads the same"),
                    )
                }
            }
        };
    let mut v = node_json(&g, n);
    if want_m {
        v["maintained"] = serde_json::json!(maintained);
    }
    if want_s {
        v["staged"] = serde_json::json!(staged);
    }
    if let Some(note) = note {
        v["note"] = serde_json::json!(note);
    }
    Ok(v)
}

/// `palette_read`.
pub fn read(ctx: &Ctx, p: ReadParams) -> Res<String> {
    read_value(ctx, p).map(|v| pretty(&v))
}

fn pretty(v: &serde_json::Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".to_string())
}

fn node_line(v: &serde_json::Value) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut tags = vec![s("kind")];
    if let Some(f) = v["family"].as_str() {
        tags.push(f.to_string());
    }
    if let Some(st) = v["status"].as_str() {
        tags.push(st.to_string());
    }
    let mut out = format!(
        "{}  [{}]  {}:{}\n  {}\n",
        s("id"),
        tags.join(", "),
        s("file"),
        v["line"],
        s("title")
    );
    if let Some(sum) = v["summary"].as_object() {
        let stale = if sum["stale"].as_bool() == Some(true) {
            " (stale)"
        } else {
            ""
        };
        out.push_str(&format!(
            "  summary{stale}: {}\n",
            sum["text"].as_str().unwrap_or("")
        ));
    }
    out
}

/// The command line's text for a search result.
pub fn search_text(v: &serde_json::Value) -> String {
    let results = v["results"].as_array().cloned().unwrap_or_default();
    if results.is_empty() {
        return "no node holds these words\n".to_string();
    }
    results.iter().map(node_line).collect::<Vec<_>>().join("\n")
}

/// The command line's text for a related result.
pub fn related_text(v: &serde_json::Value) -> String {
    let mut out = node_line(&v["node"]);
    let related = v["related"].as_array().cloned().unwrap_or_default();
    if related.is_empty() {
        out.push_str("\nno related node\n");
    }
    for r in related {
        let arrow = if r["direction"] == "out" { "->" } else { "<-" };
        let note = r["note"]
            .as_str()
            .map(|n| format!(" ({n})"))
            .unwrap_or_default();
        out.push_str(&format!(
            "\n{arrow} {}{note} from {} (depth {})\n",
            r["edge"].as_str().unwrap_or(""),
            r["from"].as_str().unwrap_or(""),
            r["depth"]
        ));
        out.push_str(&node_line(&r));
    }
    out
}

/// The command line's text for a read result.
pub fn read_text(v: &serde_json::Value) -> String {
    let mut out = node_line(v);
    if let Some(n) = v["note"].as_str() {
        out.push_str(&format!("  note: {n}\n"));
    }
    for (key, label) in [("maintained", "maintained"), ("staged", "staged")] {
        if v.get(key).is_none() {
            continue;
        }
        out.push_str(&format!("\n--- {label} ---\n"));
        match v[key].as_str() {
            Some(t) => {
                out.push_str(t);
                out.push('\n');
            }
            None => out.push_str("(none)\n"),
        }
    }
    out
}
