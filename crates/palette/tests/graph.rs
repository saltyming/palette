//! The graph of a project's documents, the read tools over it, summaries and P026.

mod common;

use common::*;
use palette::docs::Snapshot;
use palette::errors::ErrCode;
use palette::graph::{EdgeKind, Graph, NodeKind, SearchQuery};
use palette::lint::{Analysis, Severity};
use palette::ops::summarize::summarize;
use palette::tools;
use palette::vfs::{DiskSource, Overlay};
use serde_json::{Value, json};

fn graph(p: &Proj) -> Graph {
    let snap = Snapshot::load(&DiskSource, &p.root).expect("load");
    let an = Analysis::build(&snap);
    Graph::build(&snap, &an)
}

fn node(g: &Graph, id: &str) -> usize {
    g.find(id)
        .unwrap_or_else(|| panic!("no node `{id}`; nodes: {:?}", ids(g)))
}

fn ids(g: &Graph) -> Vec<&str> {
    g.nodes.iter().map(|n| n.id.as_str()).collect()
}

fn edge(g: &Graph, from: &str, to: &str, kind: EdgeKind) -> bool {
    let (f, t) = (node(g, from), node(g, to));
    g.outgoing(f).any(|e| e.to == t && e.kind == kind)
}

const CONTRACT: &str = "docs/spec/thing.rst#Contract";
const STAGED_CONTRACT: &str = "docs/staging/spec/thing.rst#Contract";
const STAGED_RULES: &str = "docs/staging/spec/thing.rst#Contract / Rules";
const REPLACE: &str = "RFC-0002 Replace: spec/thing.rst#Contract";
const INSERT: &str = "RFC-0002 Insert into: spec/thing.rst#Contract";

#[test]
fn the_graph_holds_each_kind_of_node() {
    let p = Proj::valid();
    let g = graph(&p);
    for (id, kind) in [
        ("RFC-0002", NodeKind::Record),
        ("ADR-0001", NodeKind::Record),
        ("docs/spec/thing.rst", NodeKind::Document),
        (CONTRACT, NodeKind::Section),
        ("docs/rfc/rfc-0002-beta.rst#Summary", NodeKind::Section),
        (REPLACE, NodeKind::Edit),
        (INSERT, NodeKind::Edit),
        ("B-2", NodeKind::Item),
        ("Q-1", NodeKind::Entry),
        ("X-1", NodeKind::Entry),
        ("term:thing", NodeKind::Term),
        ("docs/staging/spec/thing.rst", NodeKind::Document),
        (STAGED_RULES, NodeKind::Section),
    ] {
        assert_eq!(g.nodes[node(&g, id)].kind, kind, "{id}");
    }
    let rec = &g.nodes[node(&g, "RFC-0002")];
    assert_eq!(rec.title, "Beta rules");
    assert_eq!(rec.status.as_deref(), Some("Accepted"));
    assert_eq!(
        rec.summary.as_ref().map(|s| s.text.as_str()),
        Some("Beta rules apply to every operation of the thing.")
    );
    assert_eq!(g.nodes[node(&g, "B-2")].status.as_deref(), Some("approved"));
    assert_eq!(g.nodes[node(&g, CONTRACT)].family.as_deref(), Some("spec"));
    // Indexes and the layout are generated or settings, not content.
    assert!(g.find("docs/rfc/index.rst").is_none());
}

#[test]
fn the_graph_holds_each_kind_of_edge() {
    let p = Proj::valid();
    // A partial supersession, to see its note on the edge.
    p.replace(
        "docs/rfc/rfc-0003-gamma.rst",
        ":Supersedes: none",
        ":Supersedes: RFC-0001 (in part: the alpha names)",
    );
    let g = graph(&p);
    for (from, to, kind) in [
        ("docs/spec/thing.rst", CONTRACT, EdgeKind::Contains),
        (STAGED_CONTRACT, STAGED_RULES, EdgeKind::Contains),
        ("docs/glossary.rst#Terms", "term:thing", EdgeKind::Contains),
        ("RFC-0002", "RFC-0001", EdgeKind::Depends),
        ("B-2", "B-1", EdgeKind::Depends),
        ("RFC-0003", "RFC-0001", EdgeKind::Supersedes),
        ("ADR-0001", "RFC-0001", EdgeKind::Within),
        ("RFC-0002", CONTRACT, EdgeKind::Changes),
        // A section only an accepted edit creates is found in staging.
        ("RFC-0002", STAGED_RULES, EdgeKind::Changes),
        ("RFC-0002", REPLACE, EdgeKind::Edits),
        (REPLACE, CONTRACT, EdgeKind::Targets),
        (INSERT, CONTRACT, EdgeKind::Targets),
        (
            "docs/design/overview.rst#Interfaces and dependencies",
            "docs/spec/thing.rst",
            EdgeKind::Links,
        ),
        ("term:thing", CONTRACT, EdgeKind::Links),
        (CONTRACT, "term:thing", EdgeKind::Defines),
        (CONTRACT, "term:thing", EdgeKind::Uses),
        ("Q-1", "B-2", EdgeKind::Cites),
        (STAGED_CONTRACT, CONTRACT, EdgeKind::StagedFrom),
        (
            "docs/staging/spec/thing.rst",
            "docs/spec/thing.rst",
            EdgeKind::StagedFrom,
        ),
    ] {
        assert!(edge(&g, from, to, kind), "{from} -{}-> {to}", kind.key());
    }
    let sup = g
        .outgoing(node(&g, "RFC-0003"))
        .find(|e| e.kind == EdgeKind::Supersedes)
        .expect("supersedes");
    assert_eq!(sup.note.as_deref(), Some("in part: the alpha names"));
}

#[test]
fn the_graph_of_a_pending_write_is_the_would_be_result() {
    // A write tool's lint gate loads the project through an overlay of its pending
    // changes; the graph built from that snapshot shows the new text, not the disk.
    let p = Proj::valid();
    let disk = DiskSource;
    let mut ov = Overlay::new(&disk);
    let spec = p.read("docs/spec/thing.rst").replace(
        "Compatibility\n-------------\n",
        "Versioning\n----------\n\nThe thing has one version.\n\nCompatibility\n-------------\n",
    );
    ov.write(&p.path("docs/spec/thing.rst"), spec.into_bytes())
        .expect("overlay");
    let snap = Snapshot::load(&ov, &p.root).expect("load");
    let an = Analysis::build(&snap);
    let g = Graph::build(&snap, &an);
    assert!(g.find("docs/spec/thing.rst#Versioning").is_some());
    assert!(graph(&p).find("docs/spec/thing.rst#Versioning").is_none());
}

#[test]
fn search_ranks_a_title_above_text_and_filters() {
    let p = Proj::valid();
    let g = graph(&p);
    let q = |query: &str, kinds: Vec<NodeKind>, families: Vec<&str>| SearchQuery {
        query: query.to_string(),
        kinds,
        families: families.into_iter().map(String::from).collect(),
        statuses: Vec::new(),
        limit: 50,
    };
    // `Compatibility` is the title of one spec section and a word in no other's.
    let hits = g.search(&q("compatibility", vec![], vec!["spec"]));
    assert_eq!(
        g.nodes[hits[0].0].id,
        "docs/spec/thing.rst#Compatibility",
        "{:?}",
        hits.iter().map(|h| &g.nodes[h.0].id).collect::<Vec<_>>()
    );
    // A title match outranks a match in the text only.
    let hits = g.search(&q("contract", vec![NodeKind::Section], vec![]));
    let pos = |id: &str| hits.iter().position(|h| g.nodes[h.0].id == id);
    let titled = pos(CONTRACT).expect("title hit");
    for (i, (n, _)) in hits.iter().enumerate() {
        if !g.nodes[*n].title.to_lowercase().contains("contract") {
            assert!(titled < i, "{} ranks above the title hit", g.nodes[*n].id);
        }
    }
    // Filters by kind and family.
    let hits = g.search(&q("thing", vec![NodeKind::Item], vec![]));
    assert!(!hits.is_empty());
    assert!(hits.iter().all(|h| g.nodes[h.0].kind == NodeKind::Item));
    let hits = g.search(&q("thing", vec![], vec!["glossary"]));
    assert!(
        hits.iter()
            .all(|h| g.nodes[h.0].family.as_deref() == Some("glossary"))
    );
    // A staging section whose text equals the maintained one is not listed twice.
    let hits = g.search(&q("compatibility", vec![], vec![]));
    assert!(
        hits.iter()
            .all(|h| g.nodes[h.0].id != "docs/staging/spec/thing.rst#Compatibility")
    );
    // The tool says what is wrong with a filter.
    let err = tools::search(&p.ctx, params(&p, json!({"query": "x", "kinds": ["page"]})))
        .expect_err("unknown kind");
    assert_eq!(err.code, ErrCode::InvalidParams);
}

#[test]
fn related_returns_changed_sections_and_their_edits_to_depth_two() {
    let p = Proj::valid();
    let out = tools::related(
        &p.ctx,
        params(
            &p,
            json!({"node": "RFC-0002", "edges": ["changes", "targets"], "depth": 2}),
        ),
    )
    .expect("related");
    let v: Value = serde_json::from_str(&out).expect("json");
    let rel: Vec<(String, String, u64)> = v["related"]
        .as_array()
        .expect("array")
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap_or("").to_string(),
                r["edge"].as_str().unwrap_or("").to_string(),
                r["depth"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    for want in [
        (CONTRACT, "changes", 1),
        (STAGED_RULES, "changes", 1),
        (REPLACE, "targets", 2),
        (INSERT, "targets", 2),
    ] {
        assert!(
            rel.iter()
                .any(|r| r.0 == want.0 && r.1 == want.1 && r.2 == want.2),
            "{want:?} not in {rel:?}"
        );
    }
    let err = tools::related(&p.ctx, params(&p, json!({"node": "RFC-0099"}))).expect_err("unknown");
    assert_eq!(err.code, ErrCode::NotFound);
    // A section path alone names a section when it is unique.
    let out = tools::related(&p.ctx, params(&p, json!({"node": "Compatibility"})));
    assert!(out.is_err(), "two documents have a Compatibility section");
}

#[test]
fn read_returns_a_section_as_maintained_and_as_staged() {
    let p = Proj::valid();
    let v: Value = serde_json::from_str(
        &tools::read(&p.ctx, params(&p, json!({"node": CONTRACT}))).expect("read"),
    )
    .expect("json");
    assert!(v["maintained"].as_str().unwrap().contains("one operation"));
    let staged = v["staged"].as_str().unwrap();
    assert!(staged.contains("two operations"));
    assert!(staged.contains("The beta rules apply"));
    // A section only staging has.
    let v: Value = serde_json::from_str(
        &tools::read(&p.ctx, params(&p, json!({"node": STAGED_RULES}))).expect("read"),
    )
    .expect("json");
    assert!(v["maintained"].is_null());
    assert!(v["note"].as_str().unwrap().contains("created"));
    // A document no changeset edits reads the same in both views.
    let v: Value = serde_json::from_str(
        &tools::read(
            &p.ctx,
            params(
                &p,
                json!({"node": "docs/design/overview.rst#Architecture", "as": "staged"}),
            ),
        )
        .expect("read"),
    )
    .expect("json");
    assert!(v.get("maintained").is_none());
    assert!(v["staged"].as_str().unwrap().contains("The architecture"));
    let err = tools::read(&p.ctx, params(&p, json!({"node": CONTRACT, "as": "draft"})))
        .expect_err("bad view");
    assert_eq!(err.code, ErrCode::InvalidParams);
}

fn summarize_call(p: &Proj, node: &str, text: &str) -> ToolResult {
    summarize(&p.ctx, params(p, json!({"node": node, "summary": text})))
}

fn p026(p: &Proj) -> Vec<palette::lint::Finding> {
    p.lint().into_iter().filter(|f| f.rule == "P026").collect()
}

#[test]
fn a_summary_is_written_with_its_base_and_reported_once_stale() {
    let p = Proj::valid();
    let before = p.read("docs/spec/thing.rst");
    let r = summarize_call(&p, CONTRACT, "The thing's one operation.").expect("summarize");
    assert_eq!(
        r.files,
        vec![("docs/spec/thing.rst".to_string(), "modified")]
    );
    let after = p.read("docs/spec/thing.rst");
    let added: Vec<&str> = after
        .lines()
        .filter(|l| !before.lines().any(|b| b == *l))
        .collect();
    assert_eq!(added.len(), 2, "{added:?}");
    assert_eq!(added[0], ":Summary: The thing's one operation.");
    assert!(added[1].starts_with(":Summary-base: "));
    assert_eq!(added[1].len(), ":Summary-base: ".len() + 12);
    assert!(after.contains("Contract\n--------\n\n:Summary: "));
    assert!(p026(&p).is_empty(), "{}", show(&p026(&p)));
    let g = graph(&p);
    let s = g.nodes[node(&g, CONTRACT)]
        .summary
        .clone()
        .expect("summary");
    assert!(!s.stale);
    // The summary is searchable.
    let hits = g.search(&SearchQuery {
        query: "operation".into(),
        kinds: vec![NodeKind::Section],
        families: vec!["spec".into()],
        statuses: vec![],
        limit: 5,
    });
    assert_eq!(g.nodes[hits[0].0].id, CONTRACT);
    // Changing the text makes it stale; whitespace alone does not.
    p.replace(
        "docs/spec/thing.rst",
        "The thing has one operation.",
        "The  thing has one\noperation.",
    );
    assert!(p026(&p).is_empty(), "{}", show(&p026(&p)));
    p.replace(
        "docs/spec/thing.rst",
        "one\noperation.\n",
        "one\noperation, open.\n",
    );
    let f = p026(&p);
    assert_eq!(f.len(), 1, "{}", show(&f));
    assert_eq!(f[0].severity, Severity::Warning);
    assert!(f[0].message.contains("stale"));
    // Rewriting replaces the summary in place.
    summarize_call(&p, CONTRACT, "The thing opens.").expect("rewrite");
    let text = p.read("docs/spec/thing.rst");
    assert_eq!(text.matches(":Summary:").count(), 1);
    assert!(text.contains(":Summary: The thing opens."));
    assert!(p026(&p).is_empty());
}

#[test]
fn a_document_summary_goes_after_its_header_fields() {
    let p = Proj::valid();
    summarize_call(&p, "docs/design/overview.rst", "The sample's design.").expect("summarize");
    let text = p.read("docs/design/overview.rst");
    assert!(
        text.contains(":Date: 2026-01-10\n:Summary: The sample's design.\n:Summary-base: "),
        "{text}"
    );
    assert!(p.errors().is_empty(), "{}", show(&p.errors()));
    assert!(p026(&p).is_empty());
    let g = graph(&p);
    assert!(
        g.nodes[node(&g, "docs/design/overview.rst")]
            .summary
            .is_some()
    );
}

#[test]
fn a_long_summary_is_wrapped_as_a_field() {
    let p = Proj::valid();
    let long = "The thing has exactly one operation, which every caller reaches through the same entry point, and nothing else of the thing is visible.";
    summarize_call(&p, CONTRACT, long).expect("summarize");
    let text = p.read("docs/spec/thing.rst");
    assert!(text.lines().all(|l| l.chars().count() <= 79));
    let g = graph(&p);
    assert_eq!(
        g.nodes[node(&g, CONTRACT)].summary.as_ref().unwrap().text,
        long
    );
}

#[test]
fn summaries_go_only_into_maintained_documents() {
    let p = Proj::valid();
    let before = p.snapshot();
    for n in [
        "RFC-0002",
        "docs/rfc/rfc-0002-beta.rst#Summary",
        STAGED_CONTRACT,
        "B-1",
        REPLACE,
    ] {
        let err = summarize_call(&p, n, "x").expect_err(n);
        assert_eq!(err.code, ErrCode::InvalidParams, "{n}: {}", err.message);
    }
    assert_eq!(
        summarize_call(&p, "nowhere.rst", "x")
            .expect_err("unknown")
            .code,
        ErrCode::NotFound
    );
    assert_eq!(
        summarize_call(&p, CONTRACT, "  ").expect_err("empty").code,
        ErrCode::InvalidParams
    );
    assert_eq!(p.snapshot(), before);
}

#[test]
fn a_base_without_a_summary_is_an_error() {
    let p = Proj::valid();
    p.replace(
        "docs/spec/thing.rst",
        "Contract\n--------\n\n",
        "Contract\n--------\n\n:Summary-base: 0123456789ab\n\n",
    );
    let f = p026(&p);
    assert_eq!(f.len(), 1, "{}", show(&f));
    assert_eq!(f[0].severity, Severity::Error);
    p.replace(
        "docs/spec/thing.rst",
        ":Summary-base: 0123456789ab\n",
        ":Summary: About it.\n",
    );
    let f = p026(&p);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].severity, Severity::Warning);
}
