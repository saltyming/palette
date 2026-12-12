RFC-0005: A project commits where its committed families live, and the walk skips other repositories
====================================================================================================

:Status: Accepted
:Implementation: complete — the checks document's Families section, placements
  from it without a layout, rule P027, the walk that skips nested repositories
:Verification: runtime — 2026-12-12; cargo test, clippy and fmt on macOS, and
  palette check on this repository with and without _palette and on
  slate-agent-kit with the submodule, the Linux and Windows CI run has not been
  made
:Areas: layout; checks family; lint
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T08:24Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0002 (direct use of the checks document, its template and its
  default path)
:Supersedes: none
:Related: none
:Changes: spec/palette-server.rst (Families and locations; The checks document;
  Lint rules)
:Description: The checks document may list where each family placed at a
  project path lives, so a checkout without _palette/ checks exactly those
  documents; without that list the families are still found from the documents,
  but a folder that is its own repository is never walked.

Summary
-------

A checkout without ``_palette/``, a collaborator's or CI's, finds its families
by walking every folder and guessing each document's family from its title. The
walk reads documents that are not the project's: a submodule's, a vendored
source tree's. The checks document, which is committed, gains a ``Families``
section listing where each family placed at a project path lives, as
``layout.rst`` places it; without a layout, palette reads the families from it
and walks nothing. With a layout, rule P027 reports a family the two place
differently, and one the layout places at a project path that the section
leaves out. A project without the section is still checked by the walk, which
no longer enters a folder that is its own repository.

Problem and context
-------------------

``layout.rst`` is internal and never committed, so a checkout made by anyone
but its author has no statement of where the families live, and palette infers
them. The inference reads every ``.rst`` outside a few folder names, so any
other project's documents inside the tree are taken for the project's:
slate-agent-kit took palette as the submodule ``shared/palette``, and
``palette check`` on slate then read palette's records and specification as
slate's, twelve errors. SaltyOS's tree holds submodules with thousands of
``.rst`` files (``toolchain/llvm-project``). Skipping one more folder name per
case never ends; the project knows where its documents are and can say so in a
committed document.

Evidence
--------

- slate-agent-kit with the submodule ``shared/palette`` at palette ``9a9b637``,
  2026-12-12: ``palette check .`` reports twelve errors, every one in
  ``shared/palette/``, among them P012 for
  ``shared/palette/docs/rfc/rfc-0004-edit-check-both-by-default.rst`` ("that
  family was already found at docs/rfc").
- palette ``9a9b637``: ``Layout::infer`` (``crates/palette/src/layout.rs``)
  walks every folder but ``_palette``, ``.git``, ``target``, ``node_modules``,
  ``fixtures`` and hidden ones; the checks document is committed and found at
  ``docs/checks.rst`` by default (``Family::CHECKS_DEFAULT``).
- SaltyOS (revision ``196242fb03``): ``.gitmodules`` lists
  ``toolchain/llvm-project``, ``toolchain/rust``, ``tools/buildutil`` and
  others; its ``_palette/`` is internal.
- The user's decision of 2026-12-12: commit the placements in the checks
  document, and skip nested repositories for projects without them.

Goals and non-goals
-------------------

Goals: a committed statement of where the committed families live, read without
a layout; a check that it agrees with the layout; a walk that reads only the
project's own tree.

Non-goals: committing the work families or ``layout.rst``; changing how a
layout places families; a list of folders to skip.

Requirements and invariants
---------------------------

1. The checks document MAY have a ``Families`` section with one field per
   family placed at a project path, named by the family's key, its value the
   project path as ``layout.rst`` writes it.
2. Without ``_palette/layout.rst``, when the checks document lists families,
   palette MUST place each listed family there, every other family internal,
   and the checks document where it was found, and MUST NOT walk the tree for
   documents.
3. Without a layout, the checks document MUST be found at ``docs/checks.rst``,
   else by its title in a walk.
4. A walk MUST NOT enter a folder below the project root that holds ``.git``,
   as a file or a folder.
5. With a layout, P027 MUST report, as an error, a family the section places
   other than the layout does; and, as a warning, a family the layout places at
   a project path that the section leaves out while it lists others.
6. A field naming no family, ``internal``, a path outside the project or one
   inside ``_palette/``, or two families at one path MUST be P022.

Design
------

**Families section.** The checks template gains a first section, ``Families``,
whose fields are family keys with project paths (``:rfc: docs/rfc``,
``:principles: docs/principles.rst``); ``checks`` itself is not listed, since
the section is found where the checks document is. A section with no field
states ``None.`` and lists nothing. Each value is normalized as ``layout.rst``
normalizes it.

**Without a layout.** Loading looks for ``docs/checks.rst``; when it is absent,
it walks the tree for a document titled ``Checks —``. When that document lists
families, the layout is those placements, the checks family at the document's
path, every other family internal, and the checker ``none``; no other document
is classified by title. A staging placement inside another family's folder, or
a family inside the staging folder, is refused as P012 refuses it in
``layout.rst``. Otherwise the families are inferred as before.

**The walk.** Every walk of the tree, for inference and for finding the checks
document, skips a folder below the root that holds ``.git``: a submodule, whose
``.git`` is a file, or a clone inside the tree.

**Rule P027** Committed families: with a layout, a family the checks document's
``Families`` section places at another path than the layout does (error, at the
field), and a family the layout places at a project path that a non-empty
section leaves out (warning, at the section's heading).

Impact and compatibility
------------------------

A project without a ``Families`` section is checked as before, except that
documents inside a nested repository are no longer read; a project that relied
on such documents being its own must list them in the section. A checks
document written under RFC-0002 has no ``Families`` section and gets a P002
error until it adds one (``None.`` suffices); the checks family is new in the
same release. No tool or input changes.

Implementation and transition
-----------------------------

Lands before slate-agent-kit pins palette as a submodule, so slate's own checks
document can list its families and its CI reads only them.

Verification strategy
---------------------

Host tests: a project without a layout whose checks document lists families is
loaded with exactly those placements and no document outside them; one without
the section walks the tree and skips a folder holding a ``.git`` file and one
holding a ``.git`` folder; a checks document at another path is found by its
title; P027 reports a disagreeing placement and an omitted family with a
layout; P022 reports each invalid field. ``palette check`` on slate-agent-kit
with the submodule and a ``Families`` section reports no finding from
``shared/palette/``.

Alternatives and costs
----------------------

- Skipping nested repositories alone: removes this case and leaves the guess
  for every other foreign tree.
- Committing ``layout.rst``: it also places the internal work families, which
  are the user's own record and stay uncommitted.
- A separate committed placement file: another document family for one section
  the checks document can hold.

Open questions
--------------

None.

References
----------

- RFC-0002: the checks document.
- palette ``9a9b637``: ``crates/palette/src/layout.rs`` (``Layout::infer``).
