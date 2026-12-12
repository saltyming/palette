//! The graph of a project's documents, and the section digest and summary fields.
//!
//! Owns the nodes (documents, sections, records, changeset edits, backlog items, state
//! entries, glossary terms), the edges between them, the word index search ranks by,
//! and the digest that every comparison of a section's text uses (summaries, P021).
//! The graph is built from a snapshot and its analysis on each call and kept nowhere,
//! so inside a write tool it is the graph of the would-be result. Staging nodes come
//! from the staging plan, not from the staging files on disk. Does not write files.
//! Entry points: [`Graph::build`], [`section_digest`], [`document_digest`],
//! [`summary_of_section`], [`summary_of_document`].

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::changeset::{EditKind, resolve_section};
use crate::docs::{Role, Snapshot};
use crate::layout::{Family, Target};
use crate::lint::Analysis;
use crate::records::Records;
use crate::rst::{Doc, Kind, indent_of, is_external, make_id, split_anchor};
use crate::text::Source;
use crate::util::{join_lexical, re, rel_slash};

/// The field that holds a summary.
pub const SUMMARY_FIELD: &str = "Summary";
/// The field that holds the digest prefix of the text a summary was written for.
pub const SUMMARY_BASE_FIELD: &str = "Summary-base";
/// How many hexadecimal digits of a digest a `Summary-base` holds.
pub const BASE_LEN: usize = 12;

/// What a node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeKind {
    /// A document that is not a record.
    Document,
    /// A section of a document or record.
    Section,
    /// An RFC or ADR.
    Record,
    /// One edit of a changeset.
    Edit,
    /// A backlog item.
    Item,
    /// A state entry (decision, question or discrepancy).
    Entry,
    /// A glossary term.
    Term,
}

impl NodeKind {
    /// Every kind, in the order results list them.
    pub const ALL: [NodeKind; 7] = [
        NodeKind::Record,
        NodeKind::Document,
        NodeKind::Section,
        NodeKind::Edit,
        NodeKind::Item,
        NodeKind::Entry,
        NodeKind::Term,
    ];

    /// The wire name.
    pub fn key(self) -> &'static str {
        match self {
            NodeKind::Document => "document",
            NodeKind::Section => "section",
            NodeKind::Record => "record",
            NodeKind::Edit => "edit",
            NodeKind::Item => "item",
            NodeKind::Entry => "entry",
            NodeKind::Term => "term",
        }
    }

    /// The kind with wire name `s`.
    pub fn from_key(s: &str) -> Option<NodeKind> {
        NodeKind::ALL.into_iter().find(|k| k.key() == s)
    }
}

/// How two nodes relate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EdgeKind {
    /// A document or section holds a section; a document holds an item, entry, term or
    /// edit.
    Contains,
    /// A record's `Depends`, or a backlog item's.
    Depends,
    /// A record's `Supersedes`, whole or in part (the note says which part).
    Supersedes,
    /// A record's `Related`.
    Related,
    /// A record's `Amends`.
    Amends,
    /// An ADR's `Within`, to a record or a document section.
    Within,
    /// A record changes a section (or document) its `Changes` names.
    Changes,
    /// A record owns a changeset edit.
    Edits,
    /// A changeset edit targets a section (or, for `Create:`, a document).
    Targets,
    /// A hyperlink to a document or section.
    Links,
    /// Text names a record, item or state entry by its identifier.
    Cites,
    /// A section defines a glossary term (the term's `Defined:` link).
    Defines,
    /// Text names a glossary term.
    Uses,
    /// A staging section or document comes from a maintained one.
    StagedFrom,
}

impl EdgeKind {
    /// Every kind.
    pub const ALL: [EdgeKind; 14] = [
        EdgeKind::Contains,
        EdgeKind::Depends,
        EdgeKind::Supersedes,
        EdgeKind::Related,
        EdgeKind::Amends,
        EdgeKind::Within,
        EdgeKind::Changes,
        EdgeKind::Edits,
        EdgeKind::Targets,
        EdgeKind::Links,
        EdgeKind::Cites,
        EdgeKind::Defines,
        EdgeKind::Uses,
        EdgeKind::StagedFrom,
    ];

    /// The wire name.
    pub fn key(self) -> &'static str {
        match self {
            EdgeKind::Contains => "contains",
            EdgeKind::Depends => "depends",
            EdgeKind::Supersedes => "supersedes",
            EdgeKind::Related => "related",
            EdgeKind::Amends => "amends",
            EdgeKind::Within => "within",
            EdgeKind::Changes => "changes",
            EdgeKind::Edits => "edits",
            EdgeKind::Targets => "targets",
            EdgeKind::Links => "links",
            EdgeKind::Cites => "cites",
            EdgeKind::Defines => "defines",
            EdgeKind::Uses => "uses",
            EdgeKind::StagedFrom => "staged-from",
        }
    }

    /// The kind with wire name `s`.
    pub fn from_key(s: &str) -> Option<EdgeKind> {
        EdgeKind::ALL.into_iter().find(|k| k.key() == s)
    }
}

/// A summary written into a document or section, or a record's `Summary` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The summary text, its lines joined by single spaces.
    pub text: String,
    /// The `Summary-base` as written; `None` for a record's summary.
    pub base: Option<String>,
    /// Whether the base differs from the current digest of the text it summarizes.
    pub stale: bool,
}

/// One node.
#[derive(Clone, Debug)]
pub struct Node {
    /// Identifier, stable while the source text keeps it.
    pub id: String,
    /// Kind.
    pub kind: NodeKind,
    /// Title: the heading, the record or item title, the term, the edit heading.
    pub title: String,
    /// Index into [`Graph::texts`].
    pub text_of: usize,
    /// First line (0-based) in its text.
    pub start: usize,
    /// Exclusive end line.
    pub end: usize,
    /// The family of its file (`rfc`, `design`, `staging`, ...); `None` for a document
    /// outside every family that a changeset edits.
    pub family: Option<String>,
    /// The record's, item's or document's status.
    pub status: Option<String>,
    /// The node's own text for search: a section's body before its first subsection
    /// without its summary fields, an item's body, a term's definition.
    pub text: String,
    /// The SHA-256 of the node's text (hexadecimal), for documents and sections.
    pub digest: Option<String>,
    /// The summary, when it has one.
    pub summary: Option<Summary>,
}

/// One edge.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    /// Source node index.
    pub from: usize,
    /// Target node index.
    pub to: usize,
    /// Kind.
    pub kind: EdgeKind,
    /// What the relation says (a `Depends` parenthetical, a section a `Changes` entry
    /// names that exists nowhere).
    pub note: Option<String>,
}

/// The lines of one document the graph was built from.
#[derive(Clone, Debug)]
pub struct GraphText {
    /// Project-relative path with `/` separators.
    pub rel: String,
    /// The lines.
    pub src: Source,
    /// Whether this is a staging document from the staging plan.
    pub staged: bool,
}

/// The graph of a project's documents.
pub struct Graph {
    /// Nodes in build order.
    pub nodes: Vec<Node>,
    /// Edges, sorted and without duplicates.
    pub edges: Vec<Edge>,
    /// The documents the nodes' lines come from.
    pub texts: Vec<GraphText>,
    by_id: BTreeMap<String, usize>,
    out_edges: Vec<Vec<usize>>,
    in_edges: Vec<Vec<usize>>,
    words: Vec<NodeWords>,
    df: BTreeMap<String, usize>,
}

/// The words of a node's fields, for search.
#[derive(Default)]
struct NodeWords {
    title: BTreeSet<String>,
    summary: BTreeSet<String>,
    text: BTreeSet<String>,
}

static CITE_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:(?:RFC|ADR)-\d{4}|[BDQX]-\d+)\b"));
static ITEM_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^(B-\d+)\s+(.*)$"));
static ENTRY_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^-\s+([DQX]-\d+)\s+(.*)$"));
static LITERAL_RE: LazyLock<Regex> = LazyLock::new(|| re(r"``([^`]+)``"));

/// The SHA-256 of `lines` of `src` that no range in `skip` covers, with every run of
/// whitespace read as one space; hexadecimal.
fn digest_of(src: &Source, lines: Range<usize>, skip: &[Range<usize>]) -> String {
    let mut text = String::new();
    for i in lines {
        if skip.iter().any(|r| r.contains(&i)) {
            continue;
        }
        text.push_str(src.text(i));
        text.push('\n');
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut h = Sha256::new();
    h.update(collapsed.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The field list that opens the body of heading `idx`: the fields from its first
/// non-blank body line on, as long as they follow one another.
pub fn leading_fields(doc: &Doc, idx: usize) -> Vec<crate::rst::Field> {
    let h = &doc.headings[idx];
    let mut i = h.body_start;
    while i < h.body_end && doc.kinds[i] == Kind::Blank {
        i += 1;
    }
    let mut out = Vec::new();
    for f in doc.fields(i, h.body_end) {
        if f.start != i {
            break;
        }
        i = f.end;
        out.push(f);
    }
    out
}

fn is_summary_field(name: &str) -> bool {
    name == SUMMARY_FIELD || name == SUMMARY_BASE_FIELD
}

/// The line ranges of every summary field in `doc`: in its header and at the start of
/// each section's body.
pub fn summary_ranges(doc: &Doc) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = doc
        .header_fields()
        .into_iter()
        .filter(|f| is_summary_field(&f.name))
        .map(|f| f.start..f.end)
        .collect();
    for idx in 0..doc.headings.len() {
        if doc.headings[idx].level < 2 {
            continue;
        }
        out.extend(
            leading_fields(doc, idx)
                .into_iter()
                .filter(|f| is_summary_field(&f.name))
                .map(|f| f.start..f.end),
        );
    }
    out
}

/// The digest of section `idx` of `doc`: its heading, body and subsections, with
/// every summary field left out and whitespace collapsed.
pub fn section_digest(doc: &Doc, idx: usize) -> String {
    section_digest_skipping(doc, idx, &summary_ranges(doc))
}

/// [`section_digest`] with the document's [`summary_ranges`] already computed.
pub fn section_digest_skipping(doc: &Doc, idx: usize, skip: &[Range<usize>]) -> String {
    let h = &doc.headings[idx];
    digest_of(&doc.src, h.start..h.end, skip)
}

/// The digest of the whole of `doc`, summary fields left out.
pub fn document_digest(doc: &Doc) -> String {
    digest_of(&doc.src, 0..doc.src.len(), &summary_ranges(doc))
}

/// The first [`BASE_LEN`] digits of `digest`.
pub fn base_of(digest: &str) -> String {
    digest.chars().take(BASE_LEN).collect()
}

fn summary_from(fields: &[crate::rst::Field], digest: &str) -> Option<Summary> {
    let text = fields.iter().find(|f| f.name == SUMMARY_FIELD);
    let base = fields.iter().find(|f| f.name == SUMMARY_BASE_FIELD);
    if text.is_none() && base.is_none() {
        return None;
    }
    let base = base.map(|f| f.value.trim().to_string());
    let stale = base.as_deref() != Some(base_of(digest).as_str());
    Some(Summary {
        text: text.map(|f| f.value.trim().to_string()).unwrap_or_default(),
        base,
        stale,
    })
}

/// The summary written at the start of section `idx`, with whether it is stale.
pub fn summary_of_section(doc: &Doc, idx: usize) -> Option<Summary> {
    summary_from(&leading_fields(doc, idx), &section_digest(doc, idx))
}

/// The summary written in the header of `doc`, with whether it is stale.
pub fn summary_of_document(doc: &Doc) -> Option<Summary> {
    summary_from(&doc.header_fields(), &document_digest(doc))
}

/// Lowercase words: runs of letters, digits and `_`.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The heading path of section `idx`: its ancestors below the title and its own
/// title, joined with ` / `.
pub fn heading_path(doc: &Doc, idx: usize) -> String {
    let mut parts = doc.ancestors(idx);
    parts.push(doc.headings[idx].title.clone());
    parts.join(" / ")
}

fn family_key(role: Role) -> Option<String> {
    let fam = match role {
        Role::Backlog => Family::Backlog,
        Role::State => Family::State,
        Role::Phase(_) => Family::Phase,
        Role::Deliverable(_) => Family::Deliverable,
        Role::Rfc => Family::Rfc,
        Role::Adr => Family::Adr,
        Role::Changeset => Family::Changeset,
        Role::Design => Family::Design,
        Role::Spec => Family::Spec,
        Role::Principles => Family::Principles,
        Role::Glossary => Family::Glossary,
        Role::Contributing => Family::Contributing,
        Role::Checks => Family::Checks,
        Role::Staging(_) => Family::Staging,
        Role::Layout | Role::Index(_) => return None,
    };
    Some(fam.key().to_string())
}

/// A builder that holds the per-document facts edges are resolved against.
struct Builder<'a> {
    snap: &'a Snapshot,
    g: Graph,
    /// Per text: `(start, end, node)` of every node inside it, for the line lookup.
    spans: Vec<Vec<(usize, usize, usize)>>,
    /// Per text: its document node.
    doc_node: Vec<usize>,
    /// Per text: its parsed document.
    docs: Vec<Doc>,
    /// Text index by project-relative path.
    text_by_rel: BTreeMap<String, usize>,
    /// Glossary terms: node and the names that refer to it.
    terms: Vec<(usize, Vec<String>)>,
    /// Backlog item dependencies: item node, the identifiers it depends on.
    item_depends: Vec<(usize, Vec<String>)>,
}

impl Graph {
    /// Builds the graph of `snap` with the records, changesets and staging plan of `an`.
    pub fn build(snap: &Snapshot, an: &Analysis) -> Graph {
        let mut b = Builder {
            snap,
            g: Graph {
                nodes: Vec::new(),
                edges: Vec::new(),
                texts: Vec::new(),
                by_id: BTreeMap::new(),
                out_edges: Vec::new(),
                in_edges: Vec::new(),
                words: Vec::new(),
                df: BTreeMap::new(),
            },
            spans: Vec::new(),
            doc_node: Vec::new(),
            docs: Vec::new(),
            text_by_rel: BTreeMap::new(),
            terms: Vec::new(),
            item_depends: Vec::new(),
        };
        b.files(an);
        b.referenced(an);
        b.staging(an);
        b.relations(an);
        b.changesets(an);
        b.links(an);
        b.cites_and_terms();
        b.finish()
    }

    /// The node with identifier `id`.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.by_id.get(id.trim()).copied()
    }

    /// The node whose identifier is `id`, or the one whose identifier `id` names
    /// without its document path when that is unique (`Lint rules` for
    /// `docs/spec/x.rst#Contract / Lint rules`), case-insensitively for a record id.
    pub fn lookup(&self, id: &str) -> Result<usize, String> {
        let id = id.trim();
        if let Some(n) = self.find(id) {
            return Ok(n);
        }
        if let Some(n) = self.find(&id.to_ascii_uppercase()) {
            return Ok(n);
        }
        let found: Vec<usize> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.kind == NodeKind::Section
                    && n.id
                        .split_once('#')
                        .is_some_and(|(_, path)| path == id || path.ends_with(&format!(" / {id}")))
            })
            .map(|(i, _)| i)
            .collect();
        match found.len() {
            0 => Err(format!(
                "no node `{id}`; give a record (`RFC-0001`), an item (`B-1`), a state entry (`D-1`), a document path, `<path>#<section path>`, or search for it with palette_search"
            )),
            1 => Ok(found[0]),
            _ => Err(format!(
                "`{id}` names {} sections; give one as `<path>#<section path>`: {}",
                found.len(),
                found
                    .iter()
                    .take(5)
                    .map(|i| self.nodes[*i].id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// The text lines of node `n` as its source holds them.
    pub fn node_text(&self, n: usize) -> String {
        let node = &self.nodes[n];
        let src = &self.texts[node.text_of].src;
        (node.start..node.end.min(src.len()))
            .map(|i| src.text(i))
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    }

    /// Whether node `n` comes from the staging plan.
    pub fn is_staged(&self, n: usize) -> bool {
        self.texts[self.nodes[n].text_of].staged
    }

    /// Outgoing edges of `n`.
    pub fn outgoing(&self, n: usize) -> impl Iterator<Item = &Edge> {
        self.out_edges[n].iter().map(|e| &self.edges[*e])
    }

    /// Incoming edges of `n`.
    pub fn incoming(&self, n: usize) -> impl Iterator<Item = &Edge> {
        self.in_edges[n].iter().map(|e| &self.edges[*e])
    }

    /// The staging node that comes from maintained node `n`, if any.
    pub fn staged_of(&self, n: usize) -> Option<usize> {
        self.incoming(n)
            .find(|e| e.kind == EdgeKind::StagedFrom)
            .map(|e| e.from)
    }

    /// The maintained node staging node `n` comes from, if any.
    pub fn maintained_of(&self, n: usize) -> Option<usize> {
        self.outgoing(n)
            .find(|e| e.kind == EdgeKind::StagedFrom)
            .map(|e| e.to)
    }

    /// Whether the document holding node `n` has a staging mirror.
    pub fn has_mirror(&self, n: usize) -> bool {
        let t = self.nodes[n].text_of;
        let doc = self.nodes.iter().position(|x| {
            x.text_of == t && matches!(x.kind, NodeKind::Document | NodeKind::Record)
        });
        doc.is_some_and(|d| self.staged_of(d).is_some())
    }

    /// Nodes ranked by the words of `q`.
    pub fn search(&self, q: &SearchQuery) -> Vec<(usize, f64)> {
        let qwords: BTreeSet<String> = words(&q.query).into_iter().collect();
        let total = self.nodes.len().max(1) as f64;
        let mut hits: Vec<(usize, f64)> = Vec::new();
        for (i, node) in self.nodes.iter().enumerate() {
            if !q.kinds.is_empty() && !q.kinds.contains(&node.kind) {
                continue;
            }
            if !q.families.is_empty()
                && !node
                    .family
                    .as_ref()
                    .is_some_and(|f| q.families.iter().any(|w| w == f))
            {
                continue;
            }
            if !q.statuses.is_empty()
                && !node
                    .status
                    .as_ref()
                    .is_some_and(|s| q.statuses.iter().any(|w| s.eq_ignore_ascii_case(w)))
            {
                continue;
            }
            // A staging node whose text is the maintained text is the same hit twice.
            if self.is_staged(i)
                && let Some(m) = self.maintained_of(i)
                && self.nodes[m].digest.is_some()
                && self.nodes[m].digest == node.digest
            {
                continue;
            }
            let w = &self.words[i];
            let mut score = 0.0;
            for word in &qwords {
                let df = self.df.get(word).copied().unwrap_or(0);
                if df == 0 {
                    continue;
                }
                let idf = (1.0 + total / df as f64).ln();
                let mut weight = 0.0;
                if w.title.contains(word) {
                    weight += 3.0;
                }
                if w.summary.contains(word) {
                    weight += 2.0;
                }
                if w.text.contains(word) {
                    weight += 1.0;
                }
                score += idf * weight;
            }
            if score > 0.0 {
                hits.push((i, score));
            }
        }
        hits.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| self.nodes[a.0].id.cmp(&self.nodes[b.0].id))
        });
        hits.truncate(q.limit);
        hits
    }

    /// The nodes reachable from `start` over edges of `kinds` (every kind when empty),
    /// in either direction, up to `depth` edges away; each with the edge it was first
    /// reached by and its distance.
    pub fn related(&self, start: usize, kinds: &[EdgeKind], depth: usize) -> Vec<Reached> {
        let mut seen: BTreeSet<usize> = BTreeSet::from([start]);
        let mut queue: VecDeque<(usize, usize)> = VecDeque::from([(start, 0)]);
        let mut out = Vec::new();
        while let Some((n, d)) = queue.pop_front() {
            if d >= depth {
                continue;
            }
            let mut step = |e: &Edge, outgoing: bool| {
                if !kinds.is_empty() && !kinds.contains(&e.kind) {
                    return;
                }
                let other = if outgoing { e.to } else { e.from };
                if seen.insert(other) {
                    out.push(Reached {
                        node: other,
                        via: n,
                        kind: e.kind,
                        outgoing,
                        note: e.note.clone(),
                        depth: d + 1,
                    });
                    queue.push_back((other, d + 1));
                }
            };
            for e in self.outgoing(n) {
                step(e, true);
            }
            for e in self.incoming(n) {
                step(e, false);
            }
        }
        out
    }
}

/// What [`Graph::search`] looks for.
#[derive(Clone, Debug, Default)]
pub struct SearchQuery {
    /// The question or words.
    pub query: String,
    /// Kinds to keep; every kind when empty.
    pub kinds: Vec<NodeKind>,
    /// Families to keep (`design`, `rfc`, `staging`, ...); every family when empty.
    pub families: Vec<String>,
    /// Statuses to keep, case-insensitively; every status when empty.
    pub statuses: Vec<String>,
    /// How many results to return.
    pub limit: usize,
}

/// A node [`Graph::related`] reached.
#[derive(Clone, Debug)]
pub struct Reached {
    /// The node.
    pub node: usize,
    /// The node it was reached from.
    pub via: usize,
    /// The edge's kind.
    pub kind: EdgeKind,
    /// Whether the edge points from `via` to `node`.
    pub outgoing: bool,
    /// The edge's note.
    pub note: Option<String>,
    /// How many edges away from the start.
    pub depth: usize,
}

impl Builder<'_> {
    fn add_text(&mut self, rel: String, doc: Doc, staged: bool) -> usize {
        let t = self.g.texts.len();
        self.text_by_rel.insert(rel.clone(), t);
        self.g.texts.push(GraphText {
            rel,
            src: doc.src.clone(),
            staged,
        });
        self.docs.push(doc);
        self.spans.push(Vec::new());
        self.doc_node.push(usize::MAX);
        t
    }

    fn add_node(&mut self, node: Node) -> usize {
        let mut node = node;
        if self.g.by_id.contains_key(&node.id) {
            node.id = format!("{}@{}", node.id, node.start + 1);
        }
        let i = self.g.nodes.len();
        self.g.by_id.insert(node.id.clone(), i);
        self.spans[node.text_of].push((node.start, node.end, i));
        self.g.nodes.push(node);
        i
    }

    fn edge(&mut self, from: usize, to: usize, kind: EdgeKind, note: Option<String>) {
        if from != to {
            self.g.edges.push(Edge {
                from,
                to,
                kind,
                note,
            });
        }
    }

    /// The smallest node of text `t` whose lines hold line `line`, else the document.
    fn node_at(&self, t: usize, line: usize) -> usize {
        self.spans[t]
            .iter()
            .filter(|(s, e, _)| (*s..*e).contains(&line))
            .min_by_key(|(s, e, _)| e - s)
            .map(|(_, _, n)| *n)
            .unwrap_or(self.doc_node[t])
    }

    /// Adds the document node of text `t` and a node for each of its sections.
    fn document(
        &mut self,
        t: usize,
        id: String,
        kind: NodeKind,
        family: Option<String>,
        status: Option<String>,
        sections: bool,
    ) -> usize {
        let doc = self.docs[t].clone();
        let title = doc
            .title()
            .map(|h| h.title.clone())
            .unwrap_or_else(|| self.g.texts[t].rel.clone());
        let skip = summary_ranges(&doc);
        let preamble = doc
            .title()
            .map(|h| text_without(&doc, h.body_start..h.body_end, &skip))
            .unwrap_or_default();
        let digest = document_digest(&doc);
        let summary = if kind == NodeKind::Document {
            summary_from(&doc.header_fields(), &digest)
        } else {
            None
        };
        let n = self.add_node(Node {
            id,
            kind,
            title,
            text_of: t,
            start: 0,
            end: doc.src.len(),
            family: family.clone(),
            status: status.clone(),
            text: preamble,
            digest: Some(digest),
            summary,
        });
        self.doc_node[t] = n;
        if sections {
            self.sections(t, n, &family, &status, kind == NodeKind::Record);
        }
        n
    }

    /// Adds a node for each section of text `t` below document node `doc_n`.
    fn sections(
        &mut self,
        t: usize,
        doc_n: usize,
        family: &Option<String>,
        status: &Option<String>,
        record: bool,
    ) {
        let doc = self.docs[t].clone();
        let rel = self.g.texts[t].rel.clone();
        let skip = summary_ranges(&doc);
        let mut by_heading: BTreeMap<usize, usize> = BTreeMap::new();
        for (idx, h) in doc.headings.iter().enumerate() {
            if h.level < 2 {
                continue;
            }
            let digest = section_digest_skipping(&doc, idx, &skip);
            let summary = if record {
                None
            } else {
                summary_from(&leading_fields(&doc, idx), &digest)
            };
            let n = self.add_node(Node {
                id: format!("{rel}#{}", heading_path(&doc, idx)),
                kind: NodeKind::Section,
                title: h.title.clone(),
                text_of: t,
                start: h.start,
                end: h.end,
                family: family.clone(),
                status: status.clone(),
                text: text_without(&doc, h.body_start..h.body_end, &skip),
                digest: Some(digest),
                summary,
            });
            by_heading.insert(idx, n);
            let parent = (0..idx)
                .rev()
                .find(|p| {
                    let ph = &doc.headings[*p];
                    ph.level >= 2 && ph.start < h.start && h.start < ph.end && ph.level < h.level
                })
                .and_then(|p| by_heading.get(&p).copied())
                .unwrap_or(doc_n);
            self.edge(parent, n, EdgeKind::Contains, None);
        }
    }

    fn files(&mut self, an: &Analysis) {
        let snap = self.snap;
        for f in &snap.files {
            let Some(doc) = f.doc.clone() else { continue };
            let family = family_key(f.role);
            match f.role {
                Role::Layout | Role::Index(_) | Role::Staging(_) => {}
                Role::Rfc | Role::Adr => {
                    let Some(rec) = an
                        .records
                        .list
                        .iter()
                        .find(|r| snap.files[r.file].path == f.path)
                    else {
                        continue;
                    };
                    let Some(id) = Records::id_of(rec) else {
                        continue;
                    };
                    let t = self.add_text(f.rel.clone(), doc, false);
                    let n = self.document(
                        t,
                        id.to_string(),
                        NodeKind::Record,
                        family,
                        rec.status.clone(),
                        true,
                    );
                    let d = &self.docs[t];
                    let node = &mut self.g.nodes[n];
                    node.title = rec.title.clone();
                    node.text = rec
                        .field("Description")
                        .map(|fl| fl.value.clone())
                        .unwrap_or_default();
                    node.summary =
                        d.headings_at(2)
                            .find(|(_, h)| h.title == "Summary")
                            .map(|(_, h)| Summary {
                                text: d
                                    .prose_between(h.body_start, h.body_end)
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" "),
                                base: None,
                                stale: false,
                            });
                }
                Role::Changeset => {
                    let t = self.add_text(f.rel.clone(), doc, false);
                    self.document(t, f.rel.clone(), NodeKind::Document, family, None, false);
                }
                Role::Backlog => {
                    let t = self.add_text(f.rel.clone(), doc, false);
                    let d = self.document(
                        t,
                        f.rel.clone(),
                        NodeKind::Document,
                        family.clone(),
                        None,
                        false,
                    );
                    self.items(t, d, &family);
                }
                Role::State => {
                    let t = self.add_text(f.rel.clone(), doc, false);
                    let d = self.document(
                        t,
                        f.rel.clone(),
                        NodeKind::Document,
                        family.clone(),
                        None,
                        false,
                    );
                    self.entries(t, d, &family);
                }
                _ => {
                    let status = doc
                        .header_fields()
                        .into_iter()
                        .find(|fl| fl.name == "Status")
                        .map(|fl| fl.value);
                    let t = self.add_text(f.rel.clone(), doc, false);
                    self.document(
                        t,
                        f.rel.clone(),
                        NodeKind::Document,
                        family.clone(),
                        status,
                        true,
                    );
                    if f.role == Role::Glossary {
                        self.glossary_terms(t, &family);
                    }
                }
            }
        }
    }

    /// Documents outside every family that an accepted changeset edits.
    fn referenced(&mut self, an: &Analysis) {
        let snap = self.snap;
        for staged in an.plan.docs.values() {
            if !matches!(staged.target, Target::Document(_)) {
                continue;
            }
            let path = snap.loc.target_file(&staged.target);
            let rel = rel_slash(&snap.root, &path);
            if self.text_by_rel.contains_key(&rel) {
                continue;
            }
            let Some(src) = snap.target_source(&staged.target) else {
                continue;
            };
            let t = self.add_text(rel.clone(), Doc::parse(src), false);
            self.document(t, rel, NodeKind::Document, None, None, true);
        }
    }

    /// The staging documents of the plan, each section tied to the maintained section
    /// of the same heading path.
    fn staging(&mut self, an: &Analysis) {
        let snap = self.snap;
        for staged in an.plan.docs.values() {
            let mirror = rel_slash(&snap.root, &snap.loc.mirror_file(&staged.target));
            let maintained = rel_slash(&snap.root, &snap.loc.target_file(&staged.target));
            let doc = Doc::parse(staged.source.clone());
            let t = self.add_text(mirror.clone(), doc, true);
            let fam = Some(Family::Staging.key().to_string());
            let d = self.document(t, mirror.clone(), NodeKind::Document, fam, None, true);
            let Some(&mt) = self.text_by_rel.get(&maintained) else {
                continue;
            };
            let md = self.doc_node[mt];
            self.edge(d, md, EdgeKind::StagedFrom, None);
            let prefix = format!("{mirror}#");
            let staged_sections: Vec<(usize, String)> = self
                .g
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.text_of == t && n.kind == NodeKind::Section)
                .filter_map(|(i, n)| Some((i, n.id.strip_prefix(&prefix)?.to_string())))
                .collect();
            for (n, path) in staged_sections {
                if let Some(m) = self.g.find(&format!("{maintained}#{path}")) {
                    self.edge(n, m, EdgeKind::StagedFrom, None);
                }
            }
        }
    }

    fn items(&mut self, t: usize, doc_n: usize, family: &Option<String>) {
        let doc = self.docs[t].clone();
        for (idx, h) in doc.headings.iter().enumerate() {
            let Some(c) = ITEM_RE.captures(&h.title) else {
                continue;
            };
            let fields = doc.body_fields(idx);
            let status = fields
                .iter()
                .find(|f| f.name == "Status")
                .map(|f| f.value.clone());
            let depends: Vec<String> = fields
                .iter()
                .find(|f| f.name == "Depends")
                .map(|f| {
                    f.value
                        .split([',', ';', ' '])
                        .map(str::trim)
                        .filter(|s| s.starts_with("B-"))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let skip: Vec<Range<usize>> = fields.iter().map(|f| f.start..f.end).collect();
            let n = self.add_node(Node {
                id: c[1].to_string(),
                kind: NodeKind::Item,
                title: c[2].trim().to_string(),
                text_of: t,
                start: h.start,
                end: h.end,
                family: family.clone(),
                status,
                text: text_without(&doc, h.body_start..h.end, &skip),
                digest: None,
                summary: None,
            });
            self.edge(doc_n, n, EdgeKind::Contains, None);
            self.item_depends.push((n, depends));
        }
    }

    fn entries(&mut self, t: usize, doc_n: usize, family: &Option<String>) {
        let doc = self.docs[t].clone();
        let mut i = 0;
        while i < doc.src.len() {
            let line = doc.src.text(i);
            let Some(c) = ENTRY_RE.captures(line) else {
                i += 1;
                continue;
            };
            let mut end = i + 1;
            while end < doc.src.len()
                && !doc.src.text(end).trim().is_empty()
                && indent_of(doc.src.text(end)) > 0
            {
                end += 1;
            }
            let text = (i..end)
                .map(|l| doc.src.text(l).trim())
                .collect::<Vec<_>>()
                .join(" ");
            let text = text.trim_start_matches('-').trim().to_string();
            let title: String = c[2].chars().take(100).collect();
            let n = self.add_node(Node {
                id: c[1].to_string(),
                kind: NodeKind::Entry,
                title,
                text_of: t,
                start: i,
                end,
                family: family.clone(),
                status: None,
                text,
                digest: None,
                summary: None,
            });
            self.edge(doc_n, n, EdgeKind::Contains, None);
            i = end;
        }
    }

    /// Terms of the glossary: a line at the left margin inside a section, followed by
    /// its indented definition.
    fn glossary_terms(&mut self, t: usize, family: &Option<String>) {
        let doc = self.docs[t].clone();
        for (idx, h) in doc.headings.iter().enumerate() {
            if h.level < 2 {
                continue;
            }
            let mut i = h.body_start;
            while i < h.body_end {
                let line = doc.src.text(i);
                let next_indented = i + 1 < h.body_end
                    && indent_of(doc.src.text(i + 1)) > 0
                    && !doc.src.text(i + 1).trim().is_empty();
                if doc.kinds[i] != Kind::Text
                    || indent_of(line) > 0
                    || line.trim().is_empty()
                    || line.starts_with(':')
                    || !next_indented
                {
                    i += 1;
                    continue;
                }
                let mut end = i + 1;
                while end < h.body_end
                    && (indent_of(doc.src.text(end)) > 0 || doc.src.text(end).trim().is_empty())
                {
                    end += 1;
                }
                while end > i + 1 && doc.src.text(end - 1).trim().is_empty() {
                    end -= 1;
                }
                let term = line.trim().to_string();
                let names: Vec<String> = {
                    let lits: Vec<String> = LITERAL_RE
                        .captures_iter(&term)
                        .map(|c| c[1].trim().to_string())
                        .collect();
                    if lits.is_empty() {
                        vec![term.clone()]
                    } else {
                        lits
                    }
                };
                let title = term.replace("``", "");
                let definition = (i + 1..end)
                    .map(|l| doc.src.text(l).trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                let n = self.add_node(Node {
                    id: format!("term:{title}"),
                    kind: NodeKind::Term,
                    title,
                    text_of: t,
                    start: i,
                    end,
                    family: family.clone(),
                    status: None,
                    text: definition,
                    digest: None,
                    summary: None,
                });
                let parent = self
                    .g
                    .find(&format!(
                        "{}#{}",
                        self.g.texts[t].rel,
                        heading_path(&doc, idx)
                    ))
                    .unwrap_or(self.doc_node[t]);
                self.edge(parent, n, EdgeKind::Contains, None);
                self.terms.push((n, names));
                i = end;
            }
        }
    }

    /// The node of the document a target spelling names, maintained first.
    fn target_doc(&self, spelling: &str) -> Option<(usize, Option<usize>)> {
        let snap = self.snap;
        let t = snap.target(spelling).ok()?;
        let maintained = rel_slash(&snap.root, &snap.loc.target_file(&t));
        let mirror = rel_slash(&snap.root, &snap.loc.mirror_file(&t));
        let mt = self.text_by_rel.get(&maintained).copied();
        let st = self.text_by_rel.get(&mirror).copied();
        match (mt, st) {
            (Some(m), s) => Some((m, s)),
            (None, Some(s)) => Some((s, None)),
            (None, None) => None,
        }
    }

    /// The node of section `title` in text `t`, else in text `alt`.
    fn section_node(&self, t: usize, alt: Option<usize>, title: &str) -> Option<usize> {
        for text in std::iter::once(t).chain(alt) {
            let doc = &self.docs[text];
            if let Ok(idx) = resolve_section(doc, title) {
                let id = format!("{}#{}", self.g.texts[text].rel, heading_path(doc, idx));
                if let Some(n) = self.g.find(&id) {
                    return Some(n);
                }
            }
        }
        None
    }

    fn relations(&mut self, an: &Analysis) {
        for r in &an.records.list {
            let Some(from) = Records::id_of(r).and_then(|id| self.g.find(&id.to_string())) else {
                continue;
            };
            let rels = [
                (&r.depends, EdgeKind::Depends),
                (&r.supersedes, EdgeKind::Supersedes),
                (&r.related, EdgeKind::Related),
                (&r.amends, EdgeKind::Amends),
                (&r.within, EdgeKind::Within),
            ];
            for (list, kind) in rels {
                for e in list {
                    if let Some(to) = self.g.find(&e.id.to_string()) {
                        let note = match (&e.note, e.partial) {
                            (Some(n), true) => Some(format!("in part: {n}")),
                            (n, _) => n.clone(),
                        };
                        self.edge(from, to, kind, note);
                    }
                }
            }
            for (list, kind) in [
                (&r.changes, EdgeKind::Changes),
                (&r.within_docs, EdgeKind::Within),
            ] {
                for d in list {
                    let Some((t, alt)) = self.target_doc(&d.doc) else {
                        continue;
                    };
                    if d.sections.is_empty() {
                        let to = self.doc_node[t];
                        self.edge(from, to, kind, None);
                        continue;
                    }
                    for s in &d.sections {
                        match self.section_node(t, alt, s) {
                            Some(to) => self.edge(from, to, kind, None),
                            None => {
                                let to = self.doc_node[t];
                                self.edge(from, to, kind, Some(s.clone()));
                            }
                        }
                    }
                }
            }
        }
        for (n, deps) in std::mem::take(&mut self.item_depends) {
            for d in deps {
                if let Some(to) = self.g.find(&d) {
                    self.edge(n, to, EdgeKind::Depends, None);
                }
            }
        }
    }

    fn changesets(&mut self, an: &Analysis) {
        let snap = self.snap;
        for (id, cs) in &an.sets {
            let rel = snap.files[cs.file].rel.clone();
            let Some(&t) = self.text_by_rel.get(&rel) else {
                continue;
            };
            let cs_doc = self.docs[t].clone();
            let status = an.records.get(*id).and_then(|r| r.status.clone());
            let record = self.g.find(&id.to_string());
            let cs_node = self.doc_node[t];
            for de in &cs.docs {
                for e in &de.edits {
                    let h = &cs_doc.headings[e.heading];
                    let node_id = if e.kind == EditKind::Create {
                        format!("{id} {}: {}", e.kind.verb(), de.doc)
                    } else {
                        format!("{id} {}: {}#{}", e.kind.verb(), de.doc, e.target)
                    };
                    let n = self.add_node(Node {
                        id: node_id,
                        kind: NodeKind::Edit,
                        title: format!("{}: {}", e.kind.verb(), e.target),
                        text_of: t,
                        start: h.start,
                        end: e.end,
                        family: Some(Family::Changeset.key().to_string()),
                        status: status.clone(),
                        text: text_without(&cs_doc, h.body_start..e.end, &[]),
                        digest: None,
                        summary: None,
                    });
                    self.edge(cs_node, n, EdgeKind::Contains, None);
                    if let Some(r) = record {
                        self.edge(r, n, EdgeKind::Edits, None);
                    }
                    let Some((dt, alt)) = self.target_doc(&de.doc) else {
                        continue;
                    };
                    let to = if e.kind == EditKind::Create {
                        Some(alt.map(|s| self.doc_node[s]).unwrap_or(self.doc_node[dt]))
                    } else {
                        self.section_node(dt, alt, &e.target)
                    };
                    if let Some(to) = to {
                        self.edge(n, to, EdgeKind::Targets, None);
                    }
                }
            }
        }
    }

    /// Hyperlinks between documents, from the node that holds the link to the section
    /// its anchor names, else to the document.
    fn links(&mut self, an: &Analysis) {
        let snap = self.snap;
        for t in 0..self.g.texts.len() {
            if self.g.texts[t].staged {
                continue;
            }
            let rel = self.g.texts[t].rel.clone();
            let file = rel.split('/').fold(snap.root.clone(), |a, c| a.join(c));
            let changeset = an.sets.values().find(|cs| snap.files[cs.file].rel == rel);
            for link in self.docs[t].links() {
                if is_external(&link.target) {
                    continue;
                }
                let from = self.node_at(t, link.line);
                // A link in an edit body is read from the edit's target document.
                let base_file = changeset
                    .and_then(|cs| cs.body_target(&self.docs[t], link.line))
                    .map(|tg| snap.loc.target_file(tg))
                    .unwrap_or_else(|| file.clone());
                let (path, anchor) = split_anchor(&link.target);
                let target_rel = if path.is_empty() {
                    rel_slash(&snap.root, &base_file)
                } else {
                    let dir = base_file.parent().unwrap_or(Path::new(""));
                    match join_lexical(dir, path) {
                        Some(p) => rel_slash(&snap.root, &p),
                        None => continue,
                    }
                };
                let Some(&tt) = self.text_by_rel.get(&target_rel) else {
                    continue;
                };
                let to = anchor
                    .and_then(|a| {
                        let d = &self.docs[tt];
                        let idx = d
                            .headings
                            .iter()
                            .position(|h| h.level >= 2 && make_id(&h.title) == a)?;
                        self.g
                            .find(&format!("{target_rel}#{}", heading_path(d, idx)))
                    })
                    .unwrap_or(self.doc_node[tt]);
                self.edge(from, to, EdgeKind::Links, None);
            }
        }
    }

    fn cites_and_terms(&mut self) {
        // Term definitions: the section a term's `Defined:` link names defines it.
        let mut defined: BTreeMap<usize, usize> = BTreeMap::new();
        for e in &self.g.edges {
            if e.kind == EdgeKind::Links && self.g.nodes[e.from].kind == NodeKind::Term {
                defined.entry(e.from).or_insert(e.to);
            }
        }
        for (term, section) in defined {
            self.edge(section, term, EdgeKind::Defines, None);
        }
        // Citations by identifier, from every node's own text.
        let mut cites = Vec::new();
        for (i, n) in self.g.nodes.iter().enumerate() {
            if matches!(n.kind, NodeKind::Document) && n.family.as_deref() == Some("staging") {
                continue;
            }
            if self.g.texts[n.text_of].staged {
                continue;
            }
            let mut seen = BTreeSet::new();
            for m in CITE_RE.find_iter(&n.text) {
                if seen.insert(m.as_str().to_string())
                    && let Some(to) = self.g.find(m.as_str())
                {
                    cites.push((i, to));
                }
            }
        }
        for (from, to) in cites {
            self.edge(from, to, EdgeKind::Cites, None);
        }
        // Term uses: every maintained node whose text holds a term's name as words.
        let mut postings: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut joined: Vec<String> = Vec::with_capacity(self.g.nodes.len());
        for (i, n) in self.g.nodes.iter().enumerate() {
            let ws = words(&n.text);
            if !self.g.texts[n.text_of].staged && n.kind != NodeKind::Term {
                for w in ws.iter().collect::<BTreeSet<_>>() {
                    postings.entry(w.clone()).or_default().push(i);
                }
            }
            // Padded so a phrase matches whole words only.
            joined.push(format!(" {} ", ws.join(" ")));
        }
        let mut uses = Vec::new();
        for (term, names) in &self.terms {
            for name in names {
                let ws = words(name);
                let Some(first) = ws.first() else { continue };
                let Some(cands) = postings.get(first) else {
                    continue;
                };
                let phrase = format!(" {} ", ws.join(" "));
                for &c in cands {
                    if ws.len() == 1 || joined[c].contains(&phrase) {
                        uses.push((c, *term));
                    }
                }
            }
        }
        for (from, to) in uses {
            self.edge(from, to, EdgeKind::Uses, None);
        }
    }

    fn finish(mut self) -> Graph {
        let mut g = std::mem::replace(
            &mut self.g,
            Graph {
                nodes: Vec::new(),
                edges: Vec::new(),
                texts: Vec::new(),
                by_id: BTreeMap::new(),
                out_edges: Vec::new(),
                in_edges: Vec::new(),
                words: Vec::new(),
                df: BTreeMap::new(),
            },
        );
        g.edges.sort();
        g.edges
            .dedup_by(|a, b| a.from == b.from && a.to == b.to && a.kind == b.kind);
        g.out_edges = vec![Vec::new(); g.nodes.len()];
        g.in_edges = vec![Vec::new(); g.nodes.len()];
        for (i, e) in g.edges.iter().enumerate() {
            g.out_edges[e.from].push(i);
            g.in_edges[e.to].push(i);
        }
        for n in &g.nodes {
            let w = NodeWords {
                title: words(&n.title).into_iter().collect(),
                summary: n
                    .summary
                    .as_ref()
                    .map(|s| words(&s.text).into_iter().collect())
                    .unwrap_or_default(),
                text: words(&n.text).into_iter().collect(),
            };
            let all: BTreeSet<&String> = w.title.iter().chain(&w.summary).chain(&w.text).collect();
            for word in all {
                *g.df.entry(word.clone()).or_insert(0) += 1;
            }
            g.words.push(w);
        }
        g
    }
}

/// The non-blank lines of `range` outside `skip`, trimmed and joined with newlines.
fn text_without(doc: &Doc, range: Range<usize>, skip: &[Range<usize>]) -> String {
    let mut out = Vec::new();
    for i in range.start..range.end.min(doc.src.len()) {
        if skip.iter().any(|r| r.contains(&i)) || doc.kinds[i] == Kind::Blank {
            continue;
        }
        out.push(doc.src.text(i).trim());
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(s: &str) -> Doc {
        Doc::parse(Source::from_text(s))
    }

    #[test]
    fn the_digest_ignores_whitespace_and_summary_fields() {
        let a = doc("Title\n=====\n\nOne\n---\n\nSome   text\nhere.\n");
        let b = doc(
            "Title\n=====\n\nOne\n---\n\n:Summary: About one.\n:Summary-base: 0123456789ab\n\nSome text here.\n",
        );
        let ia = a.headings.iter().position(|h| h.title == "One").unwrap();
        let ib = b.headings.iter().position(|h| h.title == "One").unwrap();
        assert_eq!(section_digest(&a, ia), section_digest(&b, ib));
        let c = doc("Title\n=====\n\nOne\n---\n\nOther text.\n");
        assert_ne!(section_digest(&a, ia), section_digest(&c, 1));
    }

    #[test]
    fn a_summary_is_stale_once_its_section_changes() {
        let plain = doc("Title\n=====\n\nOne\n---\n\nSome text.\n");
        let base = base_of(&section_digest(&plain, 1));
        let fresh = doc(&format!(
            "Title\n=====\n\nOne\n---\n\n:Summary: About one.\n:Summary-base: {base}\n\nSome text.\n"
        ));
        let s = summary_of_section(&fresh, 1).unwrap();
        assert_eq!(s.text, "About one.");
        assert!(!s.stale);
        let changed = doc(&format!(
            "Title\n=====\n\nOne\n---\n\n:Summary: About one.\n:Summary-base: {base}\n\nSome other text.\n"
        ));
        assert!(summary_of_section(&changed, 1).unwrap().stale);
    }

    #[test]
    fn a_subsection_summary_does_not_change_its_parent_digest() {
        let a = doc("Title\n=====\n\nOne\n---\n\nText.\n\nTwo\n~~~\n\nMore.\n");
        let b = doc(
            "Title\n=====\n\nOne\n---\n\nText.\n\nTwo\n~~~\n\n:Summary: x\n:Summary-base: y\n\nMore.\n",
        );
        assert_eq!(section_digest(&a, 1), section_digest(&b, 1));
    }

    #[test]
    fn words_are_lowercase_runs_of_letters_digits_and_underscores() {
        assert_eq!(
            words("Fault-transport of KN_OBJ (RFC-0001)."),
            vec!["fault", "transport", "of", "kn_obj", "rfc", "0001"]
        );
    }
}
