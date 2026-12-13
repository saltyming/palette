palette server
==============

:Status: Contract
:Date: 2026-09-30

Scope and authority
-------------------

The palette server is an MCP server (stdio) and a command-line checker built
from this repository's two crates: the library ``palette``
(``crates/palette``), which holds every read, lint and write and depends on no
MCP, asynchronous runtime or JSON-schema crate, so a project's own build can
link it; and ``palette-server`` (``crates/palette-server``), which builds the
binary ``palette`` and calls the library for every read, lint and write it
performs. The library's tool input types derive their JSON schema only under
its ``schema`` feature, which the server enables. The server reads, checks and
writes the palette documents of one project at a time. The document templates
in ``templates/`` are authoritative for document structure; the library embeds
them at build time and derives its structural checks from them. A project adds
rules of its own in its checks document: declarative rules the library applies,
and executable modules it runs only with the user's consent; both apply alike
in the server's lint, in every write tool's lint gate and in ``palette check``.

Definitions and model
---------------------

Project
~~~~~~~

A folder containing ``_palette/layout.rst``, or, for the check and generate
commands and the lint tool, any folder whose documents identify their families
(see Families and locations). Every tool takes the project's absolute path as
``project``. The path is canonicalized and accepted only inside the server's
project root or one of its extra roots:

- project root: ``SLATE_PROJECT_DIR``, else ``AGENT_KIT_PROJECT_DIR``, else
  ``CLAUDE_PROJECT_DIR``, else the working directory when it is plausibly a
  project (not the filesystem root, not the home folder itself, not under a
  harness home or the Slate state home), exactly as dispatch resolves it;
- extra roots: ``PALETTE_EXTRA_ROOTS``, an OS path list.

With neither, every tool fails with ``no_project_root`` and says how to set the
roots.

Families and locations
~~~~~~~~~~~~~~~~~~~~~~

``layout.rst`` places each family (backlog, phase, deliverable, state, rfc,
adr, changeset, staging, design, spec, principles, glossary, contributing)
``internal`` or at a path relative to the project. ``internal`` resolves to:

- ``_palette/backlog.rst``, ``_palette/state.rst``;
- ``_palette/phase-<N>/phase.rst`` and
  ``_palette/phase-<N>/deliverables/deliverable-<N>-<slug>.rst``;
- ``_palette/<family>/`` for the record and maintained families.

A project path is used as given: ``<path>/rfc-0001-<slug>.rst``,
``<path>/adr-0001-<slug>.rst``, ``<path>/rfc-0001.rst`` (changeset),
``<path>/<topic>.rst`` (design, spec), and a single file for principles,
glossary and contributing. Every file name is lowercase ASCII kebab-case. Each
record and changeset folder has a generated ``index.rst``.

The staging folder holds the mirrors: ``<staging>/design/<topic>.rst`` and
``<staging>/spec/<topic>.rst`` for design and spec documents,
``<staging>/<family>.rst`` for principles, glossary and contributing, and
``<staging>/<path relative to the document root>`` for any other document a
changeset edits. Every ``.rst`` under the staging folder is a staging document.
The document root is the folder that holds the staging folder; a project whose
staging is internal has ``_palette/`` as its document root. A staging placement
that contains another family's placement, or a family placed inside the staging
folder, is an error (P012).

Without a layout, the checks document is looked for at ``docs/checks.rst``,
else found by its title in a walk of the tree. When its ``Families`` section
lists families, each listed family is placed where it is listed, the checks
document where it was found, and every other family is internal; no other
document is classified, and nothing else is walked. A staging placement that
contains another listed family, or a listed family inside the staging folder,
is refused as in ``layout.rst`` (P012).

Otherwise the families are inferred from the documents: every ``.rst`` file
outside ``_palette/``, ``.git``, ``target``, ``node_modules``, ``fixtures``,
hidden folders and any folder that holds its own ``.git`` (a file, as in a
submodule, or a folder, as in a clone), which is another project's, is
classified by its title and ``:Status:`` field (``RFC-NNNN:``, ``ADR-NNNN:``,
``Changeset:``, ``Glossary —``, ``Principles —``, ``Backlog —``, ``State —``,
``Phase N —`` in a ``phase-N`` folder, ``Deliverable N:`` in a ``deliverables``
folder, ``:Status: Contract`` for a specification, ``:Status: Maintained`` with
a title ending in ``design`` for a design document); a document whose title
carries a template placeholder is skipped. The staging family is the folder
named ``staging`` that holds a ``design`` or ``spec`` subfolder or lies beside
an inferred record, design or spec folder; its contents are staging documents
and are never classified. Each family is placed where its documents were found;
a family found in two places keeps the first and reports the second (P012); a
family with no documents is internal. This is how a checkout without
``_palette/`` is checked.

The checks document
^^^^^^^^^^^^^^^^^^^

A fourteenth family, ``checks``, is one document, ``Checks — <Project>``, that
declares a project's own rules. It is committed with the project:
``layout.rst`` may place it at a project path, and without a ``checks`` line it
is ``docs/checks.rst``; ``internal`` is refused (P012) and a missing line is
not reported. Without a layout it is found at ``docs/checks.rst``, else by its
title. It is no changeset target. A project without the document declares
nothing.

Its sections, in order:

- ``Families``: one field per family placed at a project path, named by the
  family's key, its value the project path as ``layout.rst`` writes it
  (``:rfc: docs/rfc``); internal families and the checks document itself are
  not listed. A checkout without ``_palette/`` reads exactly these places;
- ``Settings``: ``:Edit check:``, the mode rule P021 runs in, and
  ``:Link check:``, the mode rule P004 runs in, each optional;
- ``Rules``: one subsection per declarative rule, titled by its id and name.
  Its fields are ``Severity`` (``error`` or ``warning``), ``Families`` (the
  family keys it reads), ``Forbid`` (a regular expression no block of prose of
  those documents may match, read with its lines joined by single spaces) or
  ``Require`` (a header field every such document carries, with ``Values``
  optionally listing the values it may take), never both, and ``Message``. An
  id is letters, digits and ``-``, starting with a letter other than ``P``,
  which palette's own rules keep;
- ``Modules``: one subsection per executable module, titled by its name. Its
  fields are ``Program`` (a project-relative path), ``Source`` (the
  project-relative files and folders the program is built from, or the program
  itself when it is a committed script), ``Rules`` (the ids, or prefixes of the
  ids, the module may report: a reported id is allowed when it starts with an
  entry), ``Timeout`` (seconds, 1 to 600, default 30) and ``Missing`` (what to
  tell the user when the program is not there), both optional;
- ``License``: the license header its documents carry (see License headers).

A section with nothing in it states ``None.``. A list field takes entries
separated by ``;`` or ``,``.

Templates as schema
~~~~~~~~~~~~~~~~~~~

For each family the server reads its template and derives:

- the title pattern: literal text, with ``<NNNN>`` a four-digit number and any
  other ``<...>`` free text;
- the required header fields, in order, and each field's allowed values: a
  value written ``a | b | c`` allows exactly those tokens; ``<...>`` allows
  free text; a value followed by `` — <...>`` requires the token and then free
  text; a field whose value may repeat (``Depends``, ``Supersedes``,
  ``Related``, ``Changes``, ``Revised``, and ``Amends`` where present) takes
  entries separated by ``;`` or continuation lines, and ``<x>; <x>`` in a
  template means one or more;
- when every alternative before `` — <...>`` is a plain token, the suffix
  belongs to each of them; when an alternative carries a placeholder, a suffix
  belongs to that alternative alone and a plain token such as ``none`` stands
  bare; alternatives may also follow the dash (``<link> — active | closed``);
- ``<YYYY-MM-DD>`` is checked as an ISO date and ``<YYYY-MM-DDTHH:MMZ>`` as an
  ISO date and 24-hour time in UTC with the ``Z`` suffix; any other ``<...>``
  is free text;
- a field name containing ``<N>`` (``:phase-<N>:``) stands for zero or more
  fields of that shape;
- the required sections at the second level, in order. A document may add
  subsections under them; a required section with no content states ``None.``

A field a template shows may be optional for its family: absent, or in its
place with its allowed values. The optional fields are the contributing
document's ``Acceptance`` and the checks document's ``Edit check``, ``Forbid``,
``Require``, ``Values``, ``Timeout``, ``Missing``, ``Expression``, ``Families``
and ``Indexes``.

Records and relations
~~~~~~~~~~~~~~~~~~~~~

- A record's number is the one in its file name and title; they agree.
- A record links, in its header or body, only to older records: of its own
  kind, a lower number; of the other kind, an earlier or equal ``Date``. A
  cycle is rejected in every case.
- ``Depends`` lists direct uses; the parenthetical says what is used.
- ``Supersedes`` is stored only on the newer record. A whole entry
  ``RFC-<N> (<what is replaced>)`` replaces the record, whose status is then
  ``Superseded``; a partial entry ``RFC-<N> (in part: <what is replaced>)``
  replaces the part named and neither sets nor forbids the older record's
  status. A record is ``Superseded`` exactly when at least one whole entry
  names it.
- ``Amends`` is a relation of older records: ``RFC-<N> (<what changed>)`` or
  ``ADR-<N> (<what changed>)``, one or more entries, placed after ``Related``,
  under the same age rule as every other relation. An RFC may amend an RFC or
  an ADR; an ADR may amend only an ADR, since an ADR decides within an RFC's
  contract and cannot change it. No template lists the field and no tool writes
  it. The contributing document bounds it: its ``Records`` section states
  ``:Amends: none`` or ``:Amends: until <YYYY-MM-DD>``, and a record may carry
  ``Amends`` only when its ``Date`` is on or before that date; ``none``, a
  missing section or no contributing document admits no record. Being a
  document, the cutoff is checked the same way with and without a layout.
- ``Accepted`` is ``none``, ``<who>`` or ``<who> (<YYYY-MM-DDTHH:MMZ>)``: the
  person who accepted the record and when, in UTC. The contributing document's
  ``Records`` section may state ``:Acceptance: who-and-time`` or
  ``:Acceptance: who`` after ``Amends``; the field is optional. With
  ``who-and-time`` the form without the parenthetical is an error; with ``who``
  it is not reported; without the field, a missing section or no contributing
  document it is a warning. The setting is read the same way with and without a
  layout. The server writes the full form on acceptance whatever the setting.
- ``Implementation`` is one of ``not-started``, ``in-progress`` (work under
  way), ``partial`` (a part implemented, no work under way), ``complete``,
  ``abandoned``, ``unassessed`` (an inherited claim that has not been
  re-verified) or ``not-applicable``, followed by `` — <scope>``. Only
  ``complete`` is complete: a record whose changeset still holds edits cannot
  be ``complete`` (P007), and promote sets it only when every edit has landed.
- Incoming links, the dependency closure, "superseded by" (with the part when
  the supersession is partial) and "amended by" are computed.

Changesets and staging
~~~~~~~~~~~~~~~~~~~~~~

A changeset holds one record's edits to maintained documents. A target is
written as a ``Changes`` entry is: ``design/<topic>.rst`` or
``spec/<topic>.rst``; ``principles.rst``, ``glossary.rst`` or
``contributing.rst``; or the project-relative path of another ``.rst`` file
under the document root that lies outside every family folder, the staging
folder and ``_palette/``, spelled as its path components are spelled on disk. A
family document is a target wherever its family is placed, internal included. A
``.md`` document, a record, an index, a changeset, a staging document, a work
document, a document outside the document root, a family document written by
its real path, and a document whose mirror would land in the ``design`` or
``spec`` mirror folder or equal a single-file mirror are refused, each with the
rule it fails. One resolution of a target, its maintained file and its mirror
serves the parser, the tools, staging and promotion, so a refused target is
never applied.

The edits are ``Replace:``, ``Replace body:``, ``Insert after:``,
``Insert into:`` and ``Delete:`` against an existing section (named by its
title, prefixed by parent titles and " / " when not unique), and ``Create:``
for a new design or spec document. ``Replace:`` replaces the section together
with its subsections; the body restates the subsections that stay.
``Replace body:`` replaces the section's heading and body up to its first
subsection, or to its end when it has none, and leaves the subsections in
place; its body is one heading at the section's level, which may rename the
section, followed by text with no further heading, and a body of the heading
alone is accepted. A later edit names a renamed section by its new title.
``Delete:`` removes the section with its subsections.

Staging is each maintained document with the edits of every accepted record's
changeset applied in dependency order. Changesets of draft and proposed records
are checked, not applied. Staging is only ever generated: a staging document no
changeset produces is reported (P008) and removed by the next generation. A
document that belongs to no family is read when an edit names it and is not a
palette document: no document rule applies to it or to its mirror, and only its
edits (P007) and the links in them (P004) are checked. A ``Changes`` entry
keeps its meaning whether or not a changeset edits the document it names.

The text of an edit reads as the maintained document will read, so a link in an
edit body is relative to the edit's target document (for ``Create:``, the new
document's path), not to the changeset file, and it holds unchanged in staging
and after promotion. Such a link may point at a document or a section that the
same record's edits, or the changesets of the record's ``Depends`` closure,
create. Text outside an edit body is read from the changeset file's own
location.

Edit bases
^^^^^^^^^^

An edit that removes text of its target, ``Replace:``, ``Replace body:`` or
``Delete:``, records the target as it saw it when it was written: a ``:Base:``
field, alone, before the edit's text, holding the first twelve hexadecimal
digits of the target section's digest. An edit sees its target with the
record's dependency closure applied, then the record's own earlier edits of the
same document applied in order, as staging applies them. The field is part of
the edit, not of its text: staging and promotion leave it out.
``palette_changeset_edit`` writes it whenever it writes such an edit, anew on
each rewrite; an edit written before bases existed has none, and is checked by
the sentences it drops (P021).

License headers
^^^^^^^^^^^^^^^

The checks document's ``License`` section sets the header a project's documents
carry: ``:Expression:``, an SPDX license expression (license identifiers with
an optional trailing ``+``, ``LicenseRef-`` and ``DocumentRef-...:LicenseRef-``
references, ``WITH`` an exception, ``AND``, ``OR`` and parentheses, the
operators in upper case); ``:Families:``, the families whose documents carry
it, every family placed at a project path when absent; and ``:Indexes:``,
``yes`` or ``no`` (the default). Without ``Expression`` no header is written or
checked. The header is the first line,
``.. SPDX-License-Identifier: <expression>``, followed by a blank line. An
internal family never carries it.

A document a write tool creates in a family that carries the header starts with
it: a record, a changeset, a document a ``Create:`` edit makes when it is
promoted, a phase or deliverable placed at a project path. Every other write
changes only the lines it concerns, so a header stays as it is. A staging
document carries the header of the document it mirrors, and one an accepted
``Create:`` edit makes carries the header its document will start with once
promoted; an index carries it only with ``:Indexes: yes``.

Graph and summaries
~~~~~~~~~~~~~~~~~~~

The library builds a graph of a project's documents on each call, from the same
snapshot the lint reads, so inside a write tool it is the graph of the would-be
result; nothing is kept between calls. Each node has an identifier that is
stable while its source text keeps it:

- a document, by its project-relative path; a record, by its identifier
  (``RFC-0001``), standing for its file;
- a section, by its document's path, ``#`` and its heading path: the titles
  below the document title, outermost first, each separated by a slash with a
  space on either side (``docs/spec/x.rst#Contract / Lint rules``);
- a changeset edit, by its record, verb, document and target
  (``RFC-0002 Replace: spec/x.rst#Contract``, or
  ``RFC-0002 Create: spec/y.rst``);
- a backlog item (``B-1``) and a state entry (``D-1``, ``Q-1``, ``X-1``), by
  their identifiers;
- a glossary term, by ``term:`` and its term line without literal markup.

Indexes and the layout are not nodes. Staging nodes come from the staging plan,
every accepted changeset applied as it resolves now, at the mirror paths, not
from the staging files on disk; a document outside every family that an
accepted changeset edits is a node too. Two sections with one heading path in
one document are told apart by ``@`` and the line of the second.

Edges:

- ``contains``: a document or section holds a section; a document holds an
  item, entry or edit; a section holds a term;
- ``depends``, ``supersedes`` (noted ``in part:`` and the part for a partial
  entry), ``related``, ``amends`` and ``within``: a record's header entries;
  ``depends`` also from a backlog item's ``Depends``;
- ``changes``: a record to each section its ``Changes`` names, found in the
  maintained document, else in staging, else the document itself with the
  section's name as the note; ``within`` likewise for an ADR's documents;
- ``edits``: a record to each edit of its changeset;
- ``targets``: an edit to its target section, maintained first, or for
  ``Create:`` the staged document;
- ``links``: a hyperlink, from the node whose lines hold it to the section its
  anchor names, else the document; a link in an edit body is read from the
  edit's target document;
- ``cites``: a node's own text names a record, item or state entry by its
  identifier;
- ``defines``: the section a term's ``Defined:`` link names, to the term;
- ``uses``: a node's own text holds a term's name as whole words,
  case-insensitively, where a term line that has literals names each literal
  and any other term line names itself;
- ``staged-from``: a staging document or section to the maintained one with the
  same document and heading path.

A node's own text is its body before its first subsection without its summary
fields (a section), its body between the title and the first section (a
document), its ``Description`` (a record), its body after its fields (an item),
its lines (an entry or an edit) or its definition (a term).

A section's digest is the SHA-256, in hexadecimal, of its lines from its
heading to the end of its last subsection, with every summary field among them
left out and every run of whitespace read as one space; a document's digest is
the same over the whole document. Every comparison the library makes of a
section's text uses this digest.

A summary is two fields: ``:Summary:`` with the text, then ``:Summary-base:``
with the first twelve hexadecimal digits of the digest of what it summarizes
when it was written. A section's summary opens its body; a document's follows
its header fields. A record's summary is its ``Summary`` section, with no base.
The library writes a summary only through ``palette_summarize``, with text the
caller gives; it computes none and uses no language model or embedding.

Contract
--------

Lint rules
~~~~~~~~~~

Each finding has a rule id, a severity (``error`` or ``warning``), a file, a
line and a message.

``P001`` RST subset (error)
  A table, a line block (a line opening with ``|`` followed by a space or
  nothing, which is also how a pipe-table row without its separator reads), a
  directive other than a comment, an overlined title, an underline shorter than
  its title, a heading level out of the house-style order, a substitution, a
  footnote or a citation. ``.. list-table::`` and ``.. code-block::`` are not
  reported in RFC, ADR, changeset, staging, design, spec, principles, glossary
  and contributing documents; ``P017`` checks them there. The mirror of a
  document outside the families is not checked by either.

``P002`` Structure (error)
  A missing, extra or out-of-order required section; a missing or out-of-order
  required field; a value outside the field's allowed values. The optional
  fields are ``Amends`` on a record (absent or in its place after ``Related``)
  and ``Acceptance`` in the contributing document's ``Records`` section (absent
  or in its place after ``Amends``); a field the template places in a section,
  found in the header or another section, is reported.

``P003`` Identity (error)
  File name, number and title disagree; a file name that is not lowercase
  kebab-case; a duplicate number.

``P004`` Links (error)
  A link whose target file or anchor does not exist; a link from a project path
  into ``_palette/``. Links in table cells are checked like any other; a link
  whose text and target wrap over lines within one block is one link; a link in
  a changeset's edit body is read from the edit's target document, whatever
  family or none it belongs to, against the documents as the record's edits and
  its ``Depends`` closure leave them.

``P005`` Relations
  A link to a record created later (error); a relation cycle (error); a
  ``Depends`` entry reachable through another listed entry whose parenthetical
  does not state a direct use (warning); the same target in ``Depends`` and
  ``Related`` (warning); a record named in a whole ``Supersedes`` entry whose
  status is not ``Superseded``, or a record whose status is ``Superseded``
  while no newer record names it in a whole ``Supersedes`` entry (error);
  ``Amends`` on a record whose ``Date`` is later than the contributing
  document's cutoff, or when that document admits none (error).

``P006`` Changes (error)
  A ``Changes`` entry names a document the record changes, in one of three
  forms. ``design/<topic>.rst`` or ``spec/<topic>.rst`` with its sections, or
  ``created``: an error when the document or a section neither exists, nor is
  created by the record's own changeset, nor exists once the changesets of the
  record's ``Depends`` closure are applied; ``created`` needs the record's own
  changeset to create it. ``principles.rst``, ``glossary.rst`` or
  ``contributing.rst`` with its sections: an error when the family's document
  is not on disk, when a section neither exists, nor is added by the record's
  own changeset, nor exists once the changesets of the record's ``Depends``
  closure are applied, or when the entry says ``created`` (only design and spec
  documents are created by a changeset). Any other project document, as a
  project-relative path to a ``.md`` or ``.rst`` file with what changes in the
  parenthetical: an error when the file does not exist, the path is absolute,
  has ``..`` or a backslash, lies inside ``_palette/``, names a source file,
  names a record or another palette document, or names a family document by its
  real path instead of its logical name. The parenthetical of such an entry is
  free text; whether a changeset may edit the document is decided when a
  changeset names it, not here.

``P007`` Changesets (error)
  A target a changeset may not edit (the rule the target fails is named); an
  edit that does not resolve against its target with only its record's
  dependency closure applied; a ``Replace body:`` whose body has no heading, a
  heading at another level, or more than one heading; a ``Create:`` of a
  document outside design and spec; two changesets editing one section with no
  dependency between them; a changeset with no record; a record whose
  ``Implementation`` is ``complete`` while its changeset still has edits.

``P008`` Generated files (error)
  A staging document or an index that differs from what the server would
  generate; a staging document no changeset produces, anywhere under the
  staging folder.

``P009`` Status placement (error)
  A ``Status`` field, a checkbox (``[ ]`` or ``[x]``) or a done/pending marker
  in a phase, deliverable or state document.

``P010`` Development stages (warning)
  In backlog, phase, deliverable or state: a dated result or progress sentence
  (a date followed by ``started``, ``landed``, ``completed``, ``results``,
  ``dispatched`` or ``merged``), a run or dispatch identifier, or a
  model-routing instruction (a model name with a count, a lane or a batch).

``P011`` Budgets (warning)
  state over 300 lines; a state entry over 3 lines; a phase or deliverable file
  over 120 lines; a backlog item body over 4 lines.

``P012`` Layout (error)
  A family missing from ``layout.rst``, an unknown family, a path outside the
  project, or a project path inside ``_palette/``; a staging placement that
  contains another family's placement, or a family placed inside the staging
  folder, or placed at the same path as another family, in which case the
  staging placement is dropped and every write tool and generation refuse until
  the layout is corrected; a missing ``checker``. ``checker`` is a setting, not
  a family.

``P013`` Backlog (error)
  A duplicate item id; ``in-phase-<N>`` without a phase ``<N>`` file; a
  deliverable link to a missing file; a ``done`` item whose ``Outcome`` is
  ``none`` (warning).

``P014`` Time-varying fields (error)
  ``Implementation``, ``Verification``, ``Implementers`` or ``Revised`` not in
  its template format.

``P015`` Stray files (error)
  A file under ``_palette/`` other than ``layout.rst``, ``.gitignore``,
  ``.palette.lock`` and the documents the layout places; a file or folder
  inside a placed family folder that is not a document of that family, the
  staging folder's mirrors excepted. Research and evidence belong inside the
  record that relies on them; a decision or question in state; anything else
  outside the palette folders.

``P016`` Acceptance
  An ``Accepted`` value that names who accepted the record but not the date and
  time: an error when the contributing document's ``Records`` section states
  ``:Acceptance: who-and-time``, nothing when it states ``:Acceptance: who``, a
  warning when the field, the section or the document is absent.

``P017`` Directive structure (error)
  In a family that admits them, a ``list-table`` or ``code-block`` that
  docutils would reject or read differently. A ``list-table`` takes an optional
  title argument and only the options ``:header-rows:`` (a non-negative
  integer) and ``:widths:`` (``auto`` or positive integers, one per column),
  each at most once, directly after the directive line; a blank line, then a
  body that is one two-level list starting at the options' column: rows start
  with ``* -`` at the body's indent, further cells with ``-`` two columns
  deeper, one space separates a marker from the cell text, and cell content
  continues four columns deeper or more. Every row has as many cells as the
  first; ``:header-rows:`` greater than zero is less than the number of rows. A
  ``code-block`` takes exactly one language argument (one token of letters,
  digits and ``_ + . # -``) and no option; a blank line, then non-blank content
  indented deeper than the directive. Neither is indented with tabs. Each
  cell's content is scanned like the rest of the document, on its own;
  code-block content is not checked.

Summary rules
^^^^^^^^^^^^^

``P026`` Summaries
  In every document but a record, a changeset, an index, the layout and
  staging: a ``:Summary-base:`` that differs from the first twelve digits of
  the current digest of what its summary summarizes, naming the document or
  section (warning); a ``:Summary:`` without ``:Summary-base:`` (warning); a
  ``:Summary-base:`` without ``:Summary:`` (error).

Staging rules
^^^^^^^^^^^^^

Staging is the whole contract only when the maintained documents state what is
implemented, every unimplemented accepted edit is in a changeset, and every
edit still fits the section it replaces. These rules report each way it falls
short.

``P018`` Unimplemented markers
  ``not yet implemented``, in any case and across one line break, outside
  inline literals, in the prose of a design, specification, principles,
  glossary or contributing document (warning), or in the text of a changeset
  edit (error).

``P019`` Missing changeset (warning)
  An accepted record whose ``Implementation`` is ``not-started``,
  ``in-progress`` or ``partial``, whose ``Changes`` names a document a
  changeset may edit, and which has no changeset.

``P020`` Changesets that never apply (warning)
  A changeset whose record is ``Withdrawn``, ``Rejected`` or ``Superseded``.

``P021`` Edit check (warning)
  A ``Replace:``, ``Replace body:`` or ``Delete:`` edit of a draft, proposed or
  accepted record that the mode in force reports, naming the sentences of its
  current target the edit does not keep. A sentence is a run of prose ending in
  ``.``, ``!`` or ``?`` before a space or the end of its paragraph or list
  item; headings, literal blocks, explicit markup and summary fields hold none.
  A sentence is kept when the edit's text, whitespace collapsed, contains it.
  The target is the section as the edit sees it (see Edit bases);
  ``Replace body:`` compares the heading and the body before the first
  subsection, the others the whole section.

Edit check modes
""""""""""""""""

``base`` reports an edit whose recorded base differs from the first twelve
digits of its target's digest now; ``sentences`` reports a ``Replace:`` or
``Replace body:`` edit that drops a sentence of its target, whatever its base;
``both`` applies ``base`` to edits that recorded a base and ``sentences`` to
the rest, so an edit written before bases existed is checked too; ``off``
reports nothing. The mode is the lint tool's ``edit_check`` input or
``palette check --edit-check`` when given, else the checks document's
``:Edit check:``, else ``both``.

Project rules
^^^^^^^^^^^^^

A project's declarative rules and executable modules apply the same way in the
lint tool, in every write tool's lint gate, which refuses an error in a file
the write changes, and in ``palette check``. A declarative rule's finding
carries its id and severity. A ``Forbid`` rule reads each block of prose (a
title, a paragraph, a list item, a field or a definition body, ending at a
blank line, at a line that is not prose, and before a line that opens a list
item or a field) with each line's leading and trailing whitespace removed and
the lines joined by one space, so a phrase a line break splits matches as on
one line; it reports every match, at the line where the match starts, with the
match. A ``Require`` rule reports a document of its families without the field
at its title, and a value outside ``Values`` at the field.

A module runs as its ``Program``, with the single argument
``palette-module-1``, in the project folder, with an environment of ``PATH``
and ``HOME`` only, and on Windows ``SystemRoot``, which a process needs to
start. Its standard input is one JSON object: ``protocol``, ``palette`` (the
version), ``root``, ``graph`` (every node with its ``id``, ``kind``, ``title``,
``file``, ``line``, ``end``, ``family``, ``status``, ``digest`` and
``summary``, and every edge with ``from``, ``to``, ``kind`` and ``note``),
``documents`` (the ``path`` and ``text`` of every document the snapshot holds
differently from the disk, which inside a write tool are the documents the
write changes) and ``paths`` (the paths being checked; empty for all). It may
read any other document from the disk, where it is the same. It writes one JSON
object, ``{"findings": [...]}``, each with ``rule``, ``severity``, ``file``,
``line`` and ``message``, and exits 0; its findings join palette's.

A module runs only when the consent file holds an entry for the canonical
project root and the module's name with the digest of its declaration (its
subsection, as sections are digested) and the SHA-256 of the files under its
``Source`` paths, as they are now: each file in sorted project-relative path
order, as its path, a zero byte, its length as eight little-endian bytes and
its bytes, a symbolic link read as its target, and a path that does not exist
as its absence. A program built from its sources is not hashed, so rebuilding
it keeps the consent. The consent file is ``$XDG_CONFIG_HOME/palette/consent``,
else ``~/.config/palette/consent``, on Linux and macOS, and
``%APPDATA%\palette\consent`` on Windows, outside every repository. Only the
user's ``palette allow`` and ``palette revoke`` write it; no tool grants,
changes or reports consent. ``palette check --run-modules`` runs every module
without an entry.

``P022`` Project rules (error)
  In the checks document: a rule id that does not start with a letter, holds a
  character other than letters, digits and ``-``, begins with ``P``, or is
  declared twice; a pattern that does not compile; a family that does not
  exist, or none; a rule with both or neither of ``Forbid`` and ``Require``, or
  ``Values`` without ``Require``; a module declared twice, whose ``Program`` or
  a ``Source`` entry is not project-relative, which declares no rule id or one
  beginning with ``P``, or whose ``Timeout`` is not 1 to 600 seconds; an
  unknown ``Edit check`` or ``Link check`` mode.

``P023`` Module failure (error)
  At a module's declaration: it did not start, exited nonzero (with the end of
  its standard error), ran past its timeout and was stopped, or wrote output
  that is not one JSON object with a ``findings`` array; or one of its findings
  lacks a field or reports a rule id the module does not declare. Its findings
  that follow the protocol are still reported.

``P024`` Module not run (warning)
  At a module's declaration: the user has not allowed it, or its declaration or
  sources changed since, saying how to allow it; or its program is missing,
  with its ``Missing`` text.

Committed families
^^^^^^^^^^^^^^^^^^

``P027`` Committed families
  With a layout: a family the checks document's ``Families`` section places at
  another path than ``layout.rst`` does (error, at the field), and a family
  ``layout.rst`` places at a project path that a section listing families
  leaves out (warning, at the section's heading); a checkout without
  ``_palette/`` would otherwise check other places than the author's tools.
  P022 reports a ``Families`` field that names no family or the checks family,
  says ``internal``, holds a path ``layout.rst`` would refuse, repeats a
  family, or takes a path another listed family takes.

License rule
^^^^^^^^^^^^

``P025`` License header (error)
  A document of a family that carries the license header, other than an index
  or a staging document, whose first line is not the header with the configured
  expression followed by a blank line: missing, or naming another expression,
  reported at line 1.

P022 also reports, in the ``License`` section, an expression that does not
parse as an SPDX license expression, a family that does not exist, ``Indexes``
other than ``yes`` or ``no``, and ``Families`` or ``Indexes`` without
``Expression``; no header is then asked for.

Link check modes
^^^^^^^^^^^^^^^^

Rule P004 runs in one of two modes. ``all`` reports every finding the rule
lists. ``documents`` does not report a link whose target is missing when that
target lies outside every place a document family occupies: the folder or file
of each family the layout, or else the checks document's ``Families`` section,
places at a project path, and ``_palette/`` when the project has one. A missing
target inside those places, a missing anchor in a document, a link that leaves
the file system root and a link from a document under a project path into
``_palette/`` are reported in both modes.

The mode is the lint tool's ``link_check`` input or
``palette check --link-check`` when given, else the checks document's
``:Link check:``, else ``all``; a write tool's lint gate uses the setting, else
``all``. A check over a copy that holds only the documents, such as a build
step that stages its declared inputs, runs in ``documents``, while a checkout
checks every link.

Read tools
~~~~~~~~~~

Read tools change nothing and carry the MCP read-only annotation.
``palette --read-only-tools`` prints their names, one per line.

``palette_lint``
  Input: ``project``; optional ``paths``, ``edit_check`` (the mode of rule
  P021) and ``link_check`` (the mode of rule P004). Output: the findings,
  errors first.

``palette_status``
  Input: ``project``; optional ``record``. Without ``record``: every phase with
  its status, item counts by status, open questions, discrepancies, decisions
  not yet graduated, lint error count. With ``record``: its header, incoming
  links, dependency closure, what supersedes it (with the part when the
  supersession is partial), what amends it, its pending changeset edits and the
  staging documents they affect. The output stays under 4,000 characters and
  says what it omitted.

``palette_layout``
  Input: ``project``. Output: every family with its resolved absolute path and
  the settings.

``palette_template``
  Input: ``family``. Output: the template text.

``palette_search``
  Input: ``project``, ``query``; optional ``kinds`` (``document``, ``section``,
  ``record``, ``edit``, ``item``, ``entry``, ``term``), ``families``,
  ``statuses`` and ``limit`` (default 20, at most 200). Output: the nodes that
  hold the query's words, best first, each with its identifier, kind, title,
  file, line, family, status, summary with its stale flag, and score. A word is
  a run of letters, digits and ``_``, lowercased. For each word of the query a
  node holds, its score gains the natural logarithm of one plus the number of
  nodes over the number of nodes that hold the word, times three when the title
  holds it, two when the summary does and one when the node's own text does. A
  staging node whose digest equals that of the maintained node it comes from is
  not listed. An unknown kind or family, an empty query and a limit out of
  range are ``invalid_params``.

``palette_related``
  Input: ``project``, ``node``; optional ``edges`` (the kinds to follow; every
  kind by default) and ``depth`` (default 1, at most 5). ``node`` is an
  identifier, or a heading path alone when exactly one section has it. Output:
  the node, and every node its edges reach in either direction within the
  depth, each once, with the edge's kind and direction, the node it was reached
  from, its depth and the edge's note. An unknown node is ``not_found``.

``palette_read``
  Input: ``project``, ``node``; optional ``as`` (``maintained``, ``staged`` or
  ``both``, the default). Output: the node with its text as maintained and as
  staged. A maintained document or section reads in staging as the staging node
  that comes from it; when its document has a mirror and it has none, it has no
  staged text, since an accepted edit deletes or renames it; when its document
  has no mirror, both texts are the same. A staging node that comes from no
  maintained node has no maintained text, since an accepted edit creates it.
  Any other node reads as written, with no staged text.

Write tools
~~~~~~~~~~~

Every write tool takes ``project`` and an optional ``dry_run``; returns the
unified diff of every file it changed (or would change) and the identifiers it
allocated; and runs as one transaction:

- it takes a per-project lock (``_palette/.palette.lock``), waiting at most 10
  seconds, else fails with ``locked``;
- it wraps the prose fragments it receives (record sections, changeset edit
  bodies, phase, deliverable and state text, backlog bodies) at 79 columns as
  ``palette reflow`` does, before parsing and splicing them, and never rewraps
  the rest of a file;
- it parses every file it will change and fails with ``parse_error`` (naming
  the file and line) when one does not parse, changing nothing;
- it changes only the lines its operation concerns and keeps each file's line
  endings;
- it writes every changed file to a temporary sibling and renames them into
  place; if any step fails, every file keeps its previous content;
- it regenerates the indexes and staging it affects in the same transaction;
- it runs lint on the files it touched and fails with ``invariant_violation``,
  changing nothing, if the result would contain an error.

Tools:

``palette_init``
  Creates ``_palette/``, ``_palette/.gitignore`` (``*``), ``layout.rst`` from
  the given placements, and empty backlog and state documents. Fails with
  ``already_initialized`` when a layout exists.

``palette_layout_set``
  Moves one family to a new placement, moving its files and rewriting every
  link to them. Requires ``confirmed_by_user: true``; carries the destructive
  annotation. Before anything moves it parses every changeset, of every
  record's status, and checks each target that is valid today against the new
  placement with the rules the parser applies: inside the new document root,
  outside the new staging folder and every family folder, and with a mirror
  that takes no reserved mirror's place. A move that would make a target
  invalid, or one made while a changeset does not parse, is refused with
  ``invariant_violation`` listing ``<record>: <target> — <rule>`` or
  ``<record>: unreadable``, and nothing moves.

``palette_backlog_add``
  Adds an item (title, type, source, priority signal, depends, body); returns
  ``B-<n>``.

``palette_backlog_update``
  Changes an item's fields. Status moves only ``proposed`` → ``approved`` →
  ``in-phase-<N>`` → ``done``, or to ``dropped`` from any status;
  ``in-phase-<N>`` requires phase ``<N>`` to be active, and an item in one
  phase does not move to another.

``palette_phase_open``
  Creates ``phase-<N>/phase.rst`` from goal, reason, assumptions and exit
  criteria; adds the phase to the backlog as ``active``; moves the given items
  to ``in-phase-<N>``. Several phases may be active at once.

``palette_deliverable_create`` and ``palette_deliverable_update``
  Write a deliverable for one backlog item in an active phase and link it from
  the item.

``palette_phase_close``
  Takes, for every item in the phase, ``done`` with an outcome pointer or
  ``dropped``, plus new proposed items. Updates the backlog, marks the phase
  ``closed`` and removes the state pointers of graduated decisions. The phase
  and deliverable files stay as the record of what was approved.

``palette_state_record``
  Adds a decision (text, source, target), an open question (text, affects,
  optional proposal) or a discrepancy (text, evidence kind, date); returns
  ``D-<n>``, ``Q-<n>`` or ``X-<n>``.

``palette_state_resolve``
  Resolves an entry: a decision ``graduated`` to a record or document (the
  entry becomes a one-line pointer), a question ``answered`` (it becomes a
  decision) or ``withdrawn``, a discrepancy ``fixed`` (removed).

``palette_record_create``
  Allocates the next number of ``rfc`` or ``adr``, writes the record from the
  template with the given fields and sections, and sets the time-varying fields
  to their initial values. A ``supersedes`` entry takes ``partial: true`` to
  replace a part; only a whole entry sets the older record to ``Superseded``.

``palette_record_update``
  Changes a record. A draft or proposed record may change freely. An accepted
  record's body changes only with ``clarification: true`` (a mechanical
  correction), which adds a ``Revised`` entry. Status moves ``Draft`` →
  ``Proposed`` → ``Accepted`` (requires ``accepted_by`` and writes ``Accepted``
  as ``<who> (<YYYY-MM-DDTHH:MMZ>)`` with the current UTC time), or to
  ``Rejected`` or ``Withdrawn``; ``Superseded`` is set only through a newer
  record's whole ``Supersedes`` entry. ``supersedes`` entries take ``partial``
  as in ``palette_record_create``. A ``Revised`` entry is
  ``<YYYY-MM-DD> — <note>`` with the note's semicolons replaced by commas and
  its closing periods and spaces dropped, since entries are joined with ``; ``.

``palette_record_refresh``
  States that an Accepted record's change has landed outside a changeset and
  brings its derived fields in line. Input: ``record``, optional
  ``implementation`` (``partial``, ``in-progress``, ``abandoned`` or
  ``not-applicable``; ``complete`` is the default), ``implementation_scope``,
  ``implementers``, and ``verification`` (``none``, ``documentation``,
  ``static``, ``build`` or ``runtime``) with ``verification_note``. Without a
  given value: no changeset or no edit remaining sets ``Implementation`` to
  ``complete``; edits remaining with the current token ``partial`` keeps
  ``partial``; edits remaining with any other token is refused, naming
  ``palette_changeset_promote``. A given value is written as given whether or
  not edits remain; ``complete`` with edits remaining is refused. Given
  together, ``verification`` and a non-empty ``verification_note`` (its
  semicolons replaced as promotion replaces them) write ``Verification`` as
  ``<kind> — <YYYY-MM-DD>; <note>`` through promotion's writer; one without the
  other, or an empty note, is ``invalid_params``; with neither the field is
  kept. It sets the status to ``Superseded`` when a newer record's whole
  ``Supersedes`` entry names the record. It never writes ``Revised`` or
  ``Accepted`` and never changes the body; a Draft or Proposed record is
  refused.

``palette_changeset_edit``
  Adds, replaces or removes one edit in a record's changeset. ``kind`` is
  ``replace``, ``replace_body``, ``insert_after``, ``insert_into``, ``delete``
  or ``create``; ``document`` is a target as the changeset section writes it; a
  target the changeset may not edit is refused with the rule it fails.

``palette_changeset_promote``
  Merges implemented edits of a record into their maintained documents, removes
  them from the changeset, deletes an empty changeset, and sets the record's
  ``Implementation`` (``partial``, or ``complete`` when no edit remains),
  ``Implementers`` and ``Verification`` from the given values. ``Create:`` is
  promoted for design and spec documents only.

``palette_generate``
  Regenerates every index and staging document that is missing or differs from
  what the server would generate, as ``palette generate`` does, and returns the
  diff; with nothing to regenerate it returns an empty file list and says
  ``nothing to generate``.

Summaries
^^^^^^^^^

``palette_summarize``
  Writes the caller's summary of a document, or of a section, of a design,
  specification, principles, glossary or contributing document. Input:
  ``project``, ``node``, ``summary``, optional ``dry_run``. It writes
  ``:Summary:`` with the text, its whitespace collapsed and wrapped as a field
  at 79 columns, and ``:Summary-base:`` with the first twelve digits of the
  node's current digest. A section's fields open its body after a blank line; a
  document's follow its last header field. A summary already there is replaced
  in place. A record, a section of a record, a staging node, an item, an entry,
  a term and an edit are refused with ``invalid_params``, as is an empty
  summary; an unknown node is ``not_found``.

Edit bases in the write tools
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

``palette_changeset_edit`` writes a ``:Base:`` under every ``Replace:``,
``Replace body:`` and ``Delete:`` edit it adds or rewrites, from the target as
the edit sees it; it writes none when the target does not resolve, which the
lint gate then refuses (P007). ``palette_changeset_promote`` compares each
promoted edit's base with its target in the maintained document, with the
record's earlier promoted edits applied, and refuses with
``invariant_violation``, changing nothing, when they differ: the target changed
after the edit was written, and merging it would undo that change. Every write
tool's lint gate runs the modules the consent file allows.

License headers in the write tools
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

``palette_spdx``
  Input: ``project``, ``fix``, optional ``dry_run``. With ``fix``, it inserts
  the license header into every document of a family that carries it and lacks
  it, and replaces an SPDX comment with another expression on a first line,
  changing only those lines, as one transaction behind the lint gate; staging
  regenerated from those documents follows. Without ``fix`` it writes nothing
  and returns the diff it would write, without the lint gate, so an error
  already in a document it would touch does not hide it. Works on a checkout
  without ``_palette/``, finding the families from the documents. A project
  whose checks document sets no license is ``invalid_params``.

Committed families in the write tools
^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^

``palette_init``, when its placements put a family other than ``checks`` at a
project path, leaves a checks document at the checks placement whose
``Families`` section lists exactly those families with their paths, in the
layout's order: a new document, its other sections stating ``None.``, when the
path is free, or the document there with its ``Families`` section written,
inserted before its first section when it has none, and every other section
kept. With every family internal it writes none.

``palette_layout_set``, when the checks document's ``Families`` section lists
families, sets the moved family's field to its new project path, adds it when
the family leaves ``internal`` and removes it when the family becomes internal,
in the same transaction; a section stating ``None.`` is left as it is. Moving
the checks document itself adds a ``checks`` line to ``layout.rst``, before
``checker``, when the layout has none.

Command line
~~~~~~~~~~~~

- ``palette`` with no arguments serves MCP over stdio.
- ``palette check <project>`` prints the lint findings and exits 1 when there
  is an error, 0 otherwise, and 2 on a usage error or a project it cannot read;
  it resolves the project without the root rules and needs no ``_palette/``. It
  runs the project's modules the consent file allows; ``--run-modules`` runs
  every declared module, for a project's own build and CI, where running the
  project's code is the act already under way. ``--edit-check <mode>`` selects
  the mode of rule P021 for the run, and ``--link-check <mode>`` the mode of
  rule P004.
- ``palette allow <project> <module>`` records the user's consent to run the
  module as its declaration and sources are now, replacing an earlier entry,
  and prints the declaration, the source paths, their digest and the consent
  file; ``palette revoke <project> <module>`` removes the entry. Each exits 1
  when the module is not declared or the consent file cannot be found or
  written, and 2 on a usage error.
- ``palette spdx <project>`` prints every file ``palette_spdx`` would change
  and exits 1 when there is one, writing nothing; with ``--fix`` it writes
  them, prints each with its action and exits 0, or 1 on an error. It resolves
  the project without the root rules and needs no ``_palette/``.
- ``palette generate <project>`` regenerates every index and staging document
  of the project under the same lock and transaction as the write tools
  (without the lock when ``_palette/`` does not exist), prints the paths it
  wrote, and exits 1 on an error; it is how a repository without an MCP
  session, or a CI checkout, produces its generated files.
- ``palette reflow <project> [<path>...]`` rewraps, at 79 columns, every
  document the layout places and the server does not generate (the layout,
  indexes and staging excepted), or only the given project-relative files and
  folders, under the same lock and transaction as the write tools (without the
  lock, and with the families found from the documents, when ``_palette/`` does
  not exist): it regenerates staging from the rewrapped text, lints the result,
  writes only the files that changed, prints their paths and exits 1 on an
  error or on a path that is absolute, contains ``..`` or names no document.
  Only paragraphs, list items and definition bodies change, and only in their
  line breaks; titles and their underlines, field lists, definition terms,
  literal blocks with the paragraph that introduces them, directives with their
  whole indented extent (list-table cells included), tables, comments with
  their bodies and blank lines keep their bytes. A backtick-delimited span is
  one token, a link target split over lines is rejoined without a space,
  escapes are kept, a token longer than the width stands on its own line, and
  no line is made to start with a list, field, table or comment marker, a title
  rule, or ``done`` or ``pending`` (in any case, with or without a colon),
  which the status-marker rule (P009) reads at a line start. The scanned
  structure of every document (block kinds, titles, fields, links, directives)
  is the same before and after, or the document is refused and nothing is
  written; a second run changes nothing, and ``palette generate`` afterwards
  has nothing to generate. Findings of the rules that count physical lines
  (P011) or read one line (P009, P010) may change and are reported as usual. It
  is the only operation that rewraps an existing document.
- ``palette search <project> <words>...`` with ``--kind``, ``--family`` and
  ``--status`` (each repeatable or comma-separated) and ``--limit``;
  ``palette related <project> <node>`` with ``--edge`` (repeatable or
  comma-separated) and ``--depth``; and ``palette read <project> <node>`` with
  ``--as``: the read tools of the same names on the command line, resolving the
  project without the root rules. Each prints text, or with ``--json`` the JSON
  the tool returns, and exits 0; 1 on an unknown node or project; 2 on a usage
  error.
- ``palette --read-only-tools`` prints the read tool names.
- ``palette --version``.

Errors and edge cases
---------------------

Every error carries a stable ``code`` and a message that says how to fix it:
``invalid_params``, ``no_project_root``, ``outside_roots``, ``no_layout``,
``already_initialized``, ``not_found``, ``parse_error``, ``locked``,
``invariant_violation``, ``conflict`` (the file changed between read and
write), ``io_error``.

A ``server/discover`` request that a client (the Antigravity CLI) sends before
``initialize`` is answered with the JSON-RPC error ``-32601 Method not found``
and the standard handshake then proceeds; blank lines before it are ignored.

Ownership and ordering
----------------------

The server is the only writer of ``Implementation``, ``Verification``,
``Implementers``, ``Revised``, generated indexes and staging. Promotion writes
``Implementation``, ``Implementers`` and ``Verification`` as edits land;
``palette_record_refresh`` writes ``Implementation``, ``Implementers`` and the
``Superseded`` status from the documents as they stand, and ``Verification``
when given, for a record whose change lands outside a changeset;
``palette_generate`` rewrites the indexes and staging that drifted;
``palette reflow`` changes only line breaks inside prose. Any other text in a
palette document may also be edited by hand; the next lint reports what
drifted.

Compatibility
-------------

Tool names and input fields are stable within one contract number of the kit
(the descriptor's ``contract``). A new optional input field is compatible; a
removed or renamed one is not.

Conformance
-----------

``cargo test`` covers every lint rule with synthetic fixtures, including the
failures that motivated the document system (an oversized state, a status
recorded in two files, a dependency cycle) reproduced at small scale; every
write tool's success, dry run, and failure partway (every file unchanged); CRLF
files; and the project resolution rules. It also covers a layout move refused
for a stranded target, a target inside the new staging folder, a colliding
mirror and an unreadable changeset, with changesets of each status, the refusal
leaving every file unchanged; ``palette_record_refresh`` with and without the
verification arguments and each refusal; and the wrapping on the house-style
constructs (untouched bytes outside prose, the same scanned structure,
idempotence, a write tool's one-line paragraph stored wrapped, and promotion of
every edit kind after a reflow). It covers the graph's nodes and edges of each
kind, its build inside a write tool, search ranking and filters, related to
depth two, read as maintained and as staged, and summaries written, wrapped,
refused outside the maintained families and reported stale (P026); the checks
document's declarative rules in ``palette check``, the lint tool and the write
gate, each P022 case, P018 to P021 with every edit check mode and the setting's
default, the base a written edit records and the promotion it refuses; a module
program the tests build with ``rustc``, run only under a consent that follows
its declaration and sources and survives a rebuilt program, each failure as
P023 with the other findings kept, a missing program as P024, the would-be text
inside a write tool, and the ``allow``, ``revoke`` and ``check --run-modules``
commands; the license header on created, edited, staged and indexed documents,
P025, and the spdx tool and command with and without ``fix``; placements read
from the checks document without a layout, the walk past a nested repository,
the checks document found by its title, and P027; and P004 in each link check
mode, with the setting, its overrides and an unknown mode. The tests pass on
Linux, macOS and Windows.

References
----------

- ``docs/rfc/``: this repository's records, from the library and the graph
  (RFC-0001) to the committed family placements (RFC-0005). The families,
  placement and relation rules were decided before palette had its own
  repository, in slate-agent-kit's ``docs/rfc/``, where those records stay.
- ``templates/`` for the document structure the server derives its checks from.
