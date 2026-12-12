RFC-0002: Project rules and modules, and a lint that keeps staging whole
========================================================================

:Status: Accepted
:Implementation: complete — the checks family and its rules, the edit base and
  edit check modes, rules P018 to P024, the module protocol and consent
:Verification: runtime — 2026-12-12; cargo test, clippy and fmt on macOS, a
  module program built by the tests, and palette check run on SaltyOS's
  documents, the Linux and Windows CI run has not been made
:Areas: lint; checks family; modules; consent; changesets; command line
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T06:39Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0001 (direct use of the library, the graph as a module's input
  and the section digest)
:Supersedes: none
:Related: none
:Changes: spec/palette-server.rst (Scope and authority; Families and locations;
  Templates as schema; Changesets and staging; Lint rules; Write tools; Command
  line); README.md (the checks family and modules)
:Description: A project adds declarative rules and executable modules that
  apply alike in the server and in its build, an executable module reads the
  graph and runs only with the user's consent, and the lint reports what leaves
  staging short of the contract.

Summary
-------

A project adds rules in a committed checks document: declarative rules palette
applies itself, and executable modules palette runs with the project's graph
and reads findings from. Both apply alike in the server an agent writes
through, in the write tools' lint gate and in ``palette check``. An executable
module runs only for a project and module the user has allowed, by the digest
of its declaration and its sources, or under ``palette check --run-modules``,
which a project's own build passes; otherwise it is reported as not run. Seven
rules report what leaves staging short of the contract or a project's rules
broken: unimplemented markers, partly implemented records without a changeset,
changesets that never apply, edits that no longer fit their target, invalid
project rules, a failed module and a module not run.

Problem and context
-------------------

A project that keeps its documents with palette can check them only against
palette's own rules. SaltyOS wants rules of its own, that a maintained document
cites no record and carries no UAPI header value, and checks that read its
source tree, and wants them in its build and in the server alike; a rule only
the build applies lets the server accept a document the build refuses.

The same project showed that palette's rules miss how staging falls short of
the contract. Staging is the maintained documents with every accepted changeset
applied, the whole contract the source is to reach; it is right only when
maintained documents state what is implemented, every unimplemented accepted
edit is in a changeset, and an edit still fits the section it replaces. None of
these is checked: maintained documents carried hundreds of unimplemented
paragraphs marked in place, accepted records with unimplemented parts had no
changeset, and a replace edit written before its target section changed
silently undid that change in staging.

A project's code that palette ran on its own would run for anyone who opens the
repository with an agent, since palette ships in public kits.

Evidence
--------

- palette 26.10.2, ``crates/palette`` at commit ``389c5c6``:
  ``src/lint/mod.rs:141-157`` calls eight rule groups in a fixed order, each
  pushing findings whose rule id is a string literal, and ``Finding.rule`` is
  ``&'static str`` (``:46-58``); the only committed settings are the
  contributing document's ``Records`` fields (``src/records.rs:227-273``);
  without ``_palette/layout.rst`` a family is inferred from a document's title
  (``src/layout.rs:386``, ``:887``, ``:1001``); the write tools lint the
  would-be result in memory and refuse it on an error in a file they change
  (``src/ops/mod.rs:373-395``); ``palette check`` prints text and exits 1 on an
  error, 2 on a path or load error (``src/cli.rs:17-37``).
- SaltyOS (saltyming.dev:saltyarn/saltyos/saltyos, revision ``196242fb03``),
  2026-12-12: its maintained documents under ``docs/design`` and ``docs/spec``
  hold 364 paragraphs marked "Accepted and not yet implemented", kept in place
  by its earlier checker for records up to RFC-0104 and ADR-0022
  (``tools/docs/check.py:47-48``); more than thirty accepted records with
  ``Implementation: partial`` have no changeset; 319 of its 409 replace edits
  drop sentences of their target section, most as intended rewrites, and one,
  ``docs/changesets/rfc-0109.rst:1588``, drops a section the maintained
  ``docs/spec/service-wire.rst:744`` added after the edit was written, so
  staging reverts it; the changesets of two withdrawn records remain.

Goals and non-goals
-------------------

Goals: a committed checks document with declarative rules and executable
modules; one module protocol whose input is the graph; consent kept outside the
repository and granted only by the user; rules P018 to P024; a recorded base
for each edit that replaces text, and a choice of how edits are checked.

Non-goals: modules that write documents or rewrite palette's own findings; a
module format other than an executable; sandboxing a module beyond running it
only with consent; a central registry of modules.

Requirements and invariants
---------------------------

1. A project's declarative rules and executable modules MUST be declared in one
   committed checks document, found through the layout or, without it, by its
   title, and MUST apply the same way in the server's lint, in the write tools'
   lint gate and in ``palette check``.
2. A project rule's id MUST NOT begin with ``P``; palette's own rules keep
   ``P`` and three digits.
3. A module MUST receive the graph built from the snapshot under check, with
   the text of every document that snapshot holds differently from the disk, so
   in a write tool's lint gate it checks the would-be result.
4. An executable module MUST run only when the user's consent names the
   project, the module, the digest of its declaration and the digest of the
   files its declaration names as its source, as they are now, or under
   ``palette check --run-modules``. Without either, palette MUST NOT run it and
   MUST report it as not run. Rebuilding a module from the same sources MUST
   NOT end its consent.
5. An MCP tool or a write operation MUST NOT grant or change consent, and no
   tool reports its entries; only the user's command grants or revokes it.
6. A finding outside the module's declared rule ids, malformed output, a
   nonzero exit or an exceeded timeout MUST be reported as the module's failure
   and MUST NOT drop the other findings.
7. A replace, replace-body or delete edit MUST record the digest of its target
   section's text, with the record's dependency closure applied, as the edit
   was resolved when it was written.
8. A changeset's edit text MUST NOT mark itself unimplemented: staging is
   already the view of accepted, unimplemented text.

Design
------

**The checks family.** A new single-document family, ``checks``, committed
under a project path (``docs/checks.rst`` by default), titled
``Checks — <Project>``, with a template like every family. ``Rules`` holds one
subsection per declarative rule, titled by its id and name, with fields
``Severity`` (``error`` or ``warning``), ``Families`` (the families it reads),
``Forbid`` (a regular expression no line of those documents' prose may match)
or ``Require`` (a field every document of those families must carry, with
optional ``Values``), and ``Message``. ``Modules`` holds one subsection per
executable module, titled by its name, with fields ``Program`` (a
project-relative path), ``Source`` (the project-relative files and folders the
program is built from, or the program itself when it is a committed script),
``Rules`` (the rule ids it may report, as a prefix or a list), ``Timeout`` and
``Missing`` (what to tell the user when the program is not there). A
``Settings`` section holds ``:Edit check:`` (below). For example::

  Rules
  -----

  S001 Maintained documents cite no record
  ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

  :Severity: error
  :Families: design; spec; principles; glossary; contributing
  :Forbid: \b(RFC|ADR)-\d{4}\b
  :Message: A maintained document names a mechanism, not the record that decided it.

  Modules
  -------

  saltyos
  ~~~~~~~

  :Program: .buildutil/roots/latest-palette-module/palette-module
  :Source: tools/modules/palette
  :Rules: S1
  :Timeout: 30 s
  :Missing: Build it with ``./buildutil build palette-module``.

``Finding.rule`` becomes an owned string so a project rule's id can be
reported.

**The module protocol.** palette runs ``Program`` with the single argument
``palette-module-1`` in the project root, an environment of ``PATH`` and
``HOME`` only, and writes one JSON object to its standard input: the protocol
number, palette's version, the project root, the graph (every node with its
identifier, kind, location, digest and summary, and every edge), the text of
every document the snapshot holds differently from the disk, and the paths
being checked. The module reads any other document from the disk, where it is
the same as in the snapshot. It writes one JSON object,
``{"findings": [...]}``, each with ``rule``, ``severity``, ``file``, ``line``
and ``message``, and exits 0. Its findings join palette's and are sorted with
them.

**Consent.** Consent lives in the user's configuration directory, outside every
repository: ``$XDG_CONFIG_HOME/palette/consent`` or
``~/.config/palette/consent`` on Linux and macOS,
``%APPDATA%\\palette\\consent`` on Windows. Each entry names a canonical
project root, a module name, the SHA-256 of the module's declaration text and
the SHA-256 of the files under its ``Source`` paths, taken in sorted path order
with each file's path and contents. A program built from those sources is not
hashed itself, so rebuilding it keeps the consent; a program the declaration
lists in ``Source``, such as a committed script, is hashed with the rest.
``palette allow <project> <module>`` shows the declaration, the source paths
and their digest and records them; ``palette revoke <project> <module>``
removes the entry. A changed declaration or a changed source file no longer
matches, so the module stops running until the user allows it again. The server
and ``palette check`` run a module whose entry matches;
``palette check --run-modules`` runs every declared module without an entry,
for a project's own build and CI, where running the project's code is the act
already under way.

**Edit base and edit check.** ``palette_changeset_edit`` writes a ``:Base:``
field under each replace, replace-body and delete edit: the section digest of
RFC-0001 for the target section, with the record's dependency closure applied,
as the tool resolved the edit. A later edit of the same entry records the base
anew, and promotion refuses an edit whose base no longer matches. How P021
checks edits is a mode: ``base`` reports an edit whose recorded base differs
from its target's current digest; ``sentences`` reports, for every replace
edit, the sentences of its current target that the edit drops; ``both`` applies
``base`` to edits with a base and ``sentences`` to edits without one; ``off``
checks nothing. The mode is the checks document's ``:Edit check:`` (``base``
when absent), and ``palette check --edit-check <mode>`` and the lint tool's
``edit_check`` parameter override it for one run.

**New rules.**

- P018 Unimplemented markers: "not yet implemented" in the prose of a
  maintained document is a warning; in a changeset's edit text it is an error.
- P019 Missing changeset: an accepted record whose ``Implementation`` is
  ``not-started``, ``in-progress`` or ``partial``, whose ``Changes`` names an
  RST document a changeset may edit, and which has no changeset, is a warning.
- P020 Changesets that never apply: a changeset whose record is Withdrawn,
  Rejected or Superseded is a warning.
- P021 Edit check: an edit reported by the mode in force is a warning naming
  the sentences the current target has and the edit does not.
- P022 Project rules: a checks document whose rule has an invalid pattern, a
  ``P`` id, a duplicate id, an unknown family or an unknown mode is an error.
- P023 Module failure: a module that exits nonzero, times out, writes malformed
  output or reports a rule id it does not declare is an error at its
  declaration.
- P024 Module not run: a module without consent, or whose program is missing,
  is a warning at its declaration, with its ``Missing`` text.

Impact and compatibility
------------------------

The binary's name, its commands and the existing MCP tools do not change; the
lint tool gains one optional parameter, and the descriptor's contract number
does not rise. A project without a checks document sees only the new rules,
which report existing drift as warnings, apart from P018 in changeset text,
which blocks a write tool that touches that changeset. Running a module costs a
process and the graph's serialization per lint. palette gains a dependency for
SHA-256 if RFC-0001 has not brought one. Security: a repository's code runs
only under the user's consent tied to its declaration and sources, or when the
user runs the project's own build; opening a repository never runs it.

Implementation and transition
-----------------------------

Lands on the library and graph of RFC-0001. The checks family, its template and
the declarative rules come first, then the edit base, the edit check modes and
P018 to P022, then the module protocol, consent, the ``allow``, ``revoke`` and
``--run-modules`` commands, P023 and P024. The maintained specification's
changes land with the last step. slate-agent-kit's kits take the release that
carries them; SaltyOS pins the same release.

Verification strategy
---------------------

Host tests on the library: each new rule on a fixture that triggers it and one
that does not; a checks document's forbid and require rules reported by
``palette check`` and by the server's lint tool for the same document; a module
fixture, a small program built by the tests, whose findings appear in both;
inside a write tool, a module that sees the would-be text of the document being
written; a module not run without consent or after a source file changes, still
run after its program is rebuilt from unchanged sources, and run under
``--run-modules``; a module's nonzero exit, timeout, malformed output and
undeclared rule id each yielding P023; consent written by ``palette allow`` and
removed by ``revoke``; an edit's base recorded by the write tool; each
edit-check mode on an edit whose target changed after it was written and on one
without a base. CI runs the suite on Linux, macOS and Windows, and
``palette check`` passes on this repository.

Alternatives and costs
----------------------

- Rules compiled into a project-specific palette binary: the server an agent
  uses would not carry them, so the server and the build would disagree.
- WebAssembly modules: portable and sandboxed, but a runtime dependency much
  larger than palette and a target a project's toolchain may not have.
- Running modules without consent: any repository an agent opens could run its
  code.
- Consent stored in the repository: the repository could grant itself consent.
- Consent bound to the built program's digest: every rebuild would end it, the
  server would skip the module while the build kept running it, and the two
  checks would silently differ.
- Settings in the contributing document instead of a checks family: the
  contributing document describes how people work, and rules there would escape
  the template-as-schema check a family gets.
- A module that reads every document from the disk: inside a write tool it
  would check the text before the write, so the gate could not stop a document
  that breaks the project's rules.

Open questions
--------------

None.

References
----------

- RFC-0001: the library, the graph and the section digest.
- ``docs/spec/palette-server.rst``: Families and locations (:38), Templates as
  schema (:81), Changesets and staging (:151), Lint rules (:202), Write tools
  (:370), Command line (:505).
- slate-agent-kit (github.com/saltyming/slate-agent-kit, revision ``bcb3d5c``),
  ``docs/rfc/rfc-0007-checking-without-the-layout.rst``,
  ``rfc-0010-amends-cutoff-in-contributing.rst`` and
  ``rfc-0020-acceptance-setting-in-contributing.rst``: the inference of
  families without a layout and the committed settings this record builds
  beside.
- SaltyOS revision ``196242fb03``: ``tools/docs/check.py``,
  ``docs/changesets/rfc-0109.rst``, ``docs/spec/service-wire.rst``.
