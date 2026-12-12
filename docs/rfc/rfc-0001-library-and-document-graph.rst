RFC-0001: A library under the server, and a graph of a project's documents to search
====================================================================================================

:Status: Accepted
:Implementation: complete — the crate split, the graph, the read tools and
  their commands, summaries and rule P026
:Verification: runtime — 2026-12-12; cargo test, clippy and fmt on macOS, and
  search, related and read run on SaltyOS's documents, the Linux and Windows CI
  run has not been made
:Areas: crates; graph; read tools; summaries; command line
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T06:39Z)
:Date: 2026-12-12
:Revised: none
:Depends: none
:Supersedes: none
:Related: none
:Changes: spec/palette-server.rst (Scope and authority; Definitions and model;
  Read tools; Write tools; Lint rules; Command line); README.md (the library
  and server crates and the graph)
:Description: palette becomes a library a project's build can link, the library
  builds a graph of a project's documents and their relations, read tools
  search it and return what bears on a node, and summaries the agent writes
  into the documents are reported stale when their text changes.

Summary
-------

palette is split into a library with no MCP dependency and the server above it,
so a project's own build can use the same code the server runs. The library
builds a graph of a project's documents: the documents, their sections, the
records, the changeset edits, the work items and state entries, the glossary
terms, and the relations between them. Read tools search that graph, return
what bears on a node, and read a node's text as maintained or as staged.
Summaries are written by the agent, not by palette: a section carries one as
its ``:Summary:`` field with the digest of the text it summarizes, and the lint
reports it stale when that text changes. palette computes no summary and uses
no language model or embedding.

Problem and context
-------------------

An agent that works on a project's documents finds the contract by reading
files and searching their text. palette already parses the relations that
matter, a record's dependencies and supersessions, the sections it changes, the
section each changeset edit targets, the links between documents, but offers no
way to ask for them: its read tools are the lint, the status, the layout and
the templates. On a project of hundreds of records, finding which records and
changesets bear on one section, or which staged sentences a record contradicts,
takes a search of thousands of lines, and an agent that skips it works from the
code or from one section and misses the rest. Long documents also have to be
read whole to find the part that matters.

Evidence
--------

- palette 26.10.2, ``crates/palette`` at commit ``389c5c6``: the read tools are
  the lint, status, layout and template tools
  (``docs/spec/palette-server.rst``, Read tools, :345-369); relations are
  already built for the lint: records and their relations (``src/records.rs``),
  changesets and their targets (``src/changeset.rs``, ``collect`` and
  ``plan``), headings, links, anchors and a section's leading fields
  (``src/rst.rs:56``, ``:524``, ``:607``, ``:517``). The house style admits two
  directives, ``list-table`` and ``code-block`` (``src/directives.rs:1-2``); a
  section's leading fields are already read as settings
  (``src/records.rs:227-238``).
- ``rmcp`` is used by ``src/server.rs:7-16`` and ``src/main.rs:15`` only;
  ``tokio`` by ``src/server.rs:58``, ``src/handshake.rs:14`` (a module of the
  binary) and ``src/main.rs``; ``schemars`` by ``src/params.rs:10`` only, for
  the MCP tool input types, which ``src/ops/backlog.rs:16``,
  ``src/ops/init.rs:17``, ``src/ops/records.rs:17``, ``src/ops/state.rs:14``
  and ``src/tools.rs:15`` take.
- SaltyOS (saltyming.dev:saltyarn/saltyos/saltyos, revision ``196242fb03``),
  2026-12-12: 235 records and 68 changesets. An agent writing changesets there
  changed only the sections each record's ``Changes`` named and left staging
  contradicting itself (``docs/staging/design/fluxd.rst``, Personality daemons,
  against the edited Daemon replacement), and established which records and
  changesets touched a section by searching the tree with helpers.

Goals and non-goals
-------------------

Goals: a library crate and a server crate; a graph built from the snapshot
palette already reads; read tools to search it, to follow its relations and to
read a node's maintained or staged text, on the server and the command line;
summaries in the documents, written through a write tool and checked for
staleness.

Non-goals: summaries computed by palette; embeddings, a language model or any
network access; ranking by meaning rather than by words; a persistent index
kept between calls.

Requirements and invariants
---------------------------

1. The library MUST build with no ``rmcp``, ``tokio`` or ``schemars``
   dependency, and the server MUST call the library for every read, lint and
   write it performs.
2. The graph MUST be built from the snapshot the lint reads, so in a write
   tool's lint gate it reflects the would-be result, not the disk.
3. Every node MUST have an identifier stable while its source text keeps it: a
   document by its path, a section by its document and heading path, a record,
   item or state entry by its identifier, a changeset edit by its record, kind,
   document and target, a term by its name.
4. Search MUST work from the words of the query alone, with no model and no
   network, and MUST give each result's identifier, kind, title, location and
   summary with its stale flag.
5. A summary MUST be text the caller supplied; palette MUST NOT write one it
   did not receive.
6. A summary MUST carry the digest of the text it summarizes, and the lint MUST
   report it stale when the digest no longer matches.
7. The read tools MUST NOT write; the summarize tool MUST run as a write tool
   behind the lint gate.

Design
------

**Crates.** ``crates/palette`` becomes the library ``palette`` with everything
but the MCP layer: documents, layout, records, changesets, staging generation,
the graph, lint, reflow, write operations, the read tools and the command-line
functions. Its tool input types stay in the library and derive ``JsonSchema``
only under a ``schema`` feature. ``crates/palette-server`` holds ``main.rs``,
``server.rs`` and ``handshake.rs``, enables ``schema``, and builds the
``palette`` binary; the binary's name and its existing commands do not change.

**The graph.** Nodes are documents, sections (with their heading path, level,
line range and text), records, changeset edits, backlog items, state entries
and glossary terms. Edges are: a document or section contains a section; a
record depends on, supersedes (whole or in part) or relates to a record; a
record changes a section its ``Changes`` names; a changeset edit belongs to its
record and targets a section; a section links to a document or section; a
section cites an identifier it names (a record, an item, a state entry); a term
is defined in the glossary and used in a section that names it; a staging
section comes from a maintained section. A section's digest is the SHA-256 of
its text with its whitespace collapsed and its summary fields left out; the
same digest serves every comparison palette makes of a section's text.

**Read tools.** Each is an MCP tool and a command:

- ``palette_search`` and ``palette search <project> <query>``: nodes ranked by
  the query's words in their titles (weighted three), summaries (two) and text
  (one), each word weighted by how few nodes hold it; filters by kind, family
  and status; a limit.
- ``palette_related`` and ``palette related <project> <node>``: a node's edges
  of the kinds asked for, to the depth asked for, with each neighbour's title
  and summary.
- ``palette_read`` and ``palette read <project> <node>``: a node's text as
  maintained, as staged, or both.

The commands print text, or JSON with ``--json``.

**Summaries.** A section's summary is a field list at the start of its body::

  Fault transport
  ~~~~~~~~~~~~~~~

  :Summary: A fault is an object its handler holds; resolving it resumes,
    passes on or ends the thread, and its release raises the access again.
  :Summary-base: 3f2a9c1e0b7d

``Summary-base`` is the first twelve hexadecimal digits of the section's digest
when the summary was written. A document's summary is the same field list after
its title. A record's ``Summary`` section is its summary, with no base, since
an accepted record's body does not change. The write tool ``palette_summarize``
takes a node and the summary text and writes both fields; it is the only way
palette writes a summary. Search and related results carry each summary with a
stale flag.

**Rule P026.** A summary whose ``Summary-base`` differs from its section's
current digest is a warning naming the section; a ``Summary-base`` without a
``Summary`` is an error.

Impact and compatibility
------------------------

The binary's name, its existing commands and the existing MCP tools do not
change; the server gains four tools, three read and one write, which keeps the
descriptor's contract number. Summaries are visible in the rendered documents
as a field list, which is meant: a reader gets them too. The graph is built
from the snapshot on each call, so a large project pays its construction per
call; nothing is cached between calls.

Implementation and transition
-----------------------------

The crate split lands first and changes no behaviour; every existing test
passes above it. The graph, the read tools and their commands come next, then
summaries, the summarize tool and P026. The maintained specification's changes
land with the last step. The executable modules of a later record receive this
graph as their input.

Verification strategy
---------------------

Host tests on the library: the graph of a fixture project holds the expected
nodes and edges of each kind; the graph built inside a write tool reflects the
would-be result; search ranks a section whose title holds the query above one
whose text does, and filters by kind and family; related returns a record's
changed sections and their edits to depth two; read returns a section as
maintained and as staged; the summarize tool writes both fields and nothing
else, P026 is silent after it and reports a warning once the section's text
changes. The library's dependency tree shows no ``rmcp``, ``tokio`` or
``schemars``. CI runs the suite on Linux, macOS and Windows, and
``palette check`` passes on this repository.

Alternatives and costs
----------------------

- Embeddings for search: a model dependency and an index to keep in step, for
  ranking by meaning an agent can supply itself by asking with other words.
- Summaries computed by palette: palette has no model, and one in the server
  would be a large dependency and a source of unreviewed text.
- Summaries in a side file: they would drift from the text without the
  document's review, and a reader of the document would not see them.
- A persistent index: faster for repeated queries, but it must be invalidated
  on every change, including changes made outside palette; building from the
  snapshot cannot be stale.

Open questions
--------------

None.

References
----------

- ``docs/spec/palette-server.rst``: Definitions and model (:17), Read tools
  (:345), Write tools (:370), Lint rules (:202), Command line (:505).
- SaltyOS revision ``196242fb03``: ``docs/staging/design/fluxd.rst``.
