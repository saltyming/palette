RFC-0006: Setting palette up and moving a family keep the committed families in the checks document
===================================================================================================

:Status: Accepted
:Implementation: complete — the checks document palette_init writes or updates,
  the Families section palette_layout_set keeps in step, the checks line a move
  adds to layout.rst
:Verification: runtime — 2026-12-12; cargo test, clippy and fmt on macOS with
  init and move cases, and palette check on a checkout without _palette, the
  Linux and Windows CI run has not been made
:Areas: write tools; checks family; layout
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T08:49Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0005 (direct use of the Families section, its reading without a
  layout and rule P027)
:Supersedes: none
:Related: none
:Changes: spec/palette-server.rst (Write tools)
:Description: palette_init writes the checks document with a Families section
  listing every family it places at a project path, and palette_layout_set
  keeps that section in step with the move, so the committed placements a
  checkout reads never disagree with the layout.

Summary
-------

RFC-0005 gave the checks document a ``Families`` section that a checkout
without ``_palette/`` reads, and P027 reports one that disagrees with
``layout.rst``. Nothing writes the section: a project set up with
``palette_init`` has none, so its checkouts still guess their families, and a
family moved with ``palette_layout_set`` leaves the section behind, which P027
then reports. ``palette_init`` now writes the checks document, or brings an
existing one's ``Families`` section in line, whenever it places a family at a
project path; ``palette_layout_set`` changes, adds or removes the moved
family's field when the section lists families, and adds the ``checks`` line to
``layout.rst`` when it moves the checks document and the layout has none.

Problem and context
-------------------

The committed placements are only as good as their agreement with the layout. A
hand-written section drifts with the first move, and an agent setting a project
up has no reason to write a document the tools do not mention. The tool that
places the families is the one that knows where they go.

Evidence
--------

- palette ``11b4abf``: ``ops/init.rs`` (``init``) writes ``layout.rst``,
  ``.gitignore``, the backlog and the state; ``move_family`` moves a family's
  files, rewrites links and changes the family's ``layout.rst`` line, and
  refuses a family whose line is missing, which is every layout without a
  ``checks`` line since the checks document has a default path (RFC-0002).
- RFC-0005: a ``Families`` section that lists families is read instead of
  walking the tree, and P027 reports a field that disagrees with ``layout.rst``
  and a project-path family it leaves out.
- The user's decision of 2026-12-12: the tools write and keep the section.

Goals and non-goals
-------------------

Goals: every project set up by the tool has the committed placements a checkout
reads; every move keeps them in step.

Non-goals: writing the checks document's rules, modules or license; changing a
``Families`` section that states ``None.``, which a project chose to leave
empty; moving a family by hand.

Requirements and invariants
---------------------------

1. When ``palette_init`` places at least one family other than ``checks`` at a
   project path, it MUST leave a checks document at the checks placement whose
   ``Families`` section lists exactly those families with their paths, in the
   order of the layout's families.
2. A checks document already at that path MUST keep every other section and
   only have its ``Families`` section written, inserted before ``Settings``
   when it is missing.
3. When ``palette_layout_set`` moves a family and the checks document's
   ``Families`` section lists families, it MUST set the moved family's field to
   its new project path, add it when it was internal, and remove it when it
   becomes internal, in the same transaction.
4. When ``palette_layout_set`` moves the checks document and ``layout.rst`` has
   no ``checks`` line, it MUST add one, before ``checker``.
5. A ``Families`` section that states ``None.`` MUST NOT be changed by a move.

Design
------

The library gains two functions on the checks document: a new document for a
project, its sections stating ``None.`` but ``Families``; and a document with
its ``Families`` section's body replaced by the given fields (``None.`` for
none), or the section inserted before ``Settings``. ``palette_init`` computes
the families its placements put at a project path, and writes the checks
document through them, the new one when the path is free, the updated one when
a document is there. ``move_family`` reads the checks document as the move
leaves it, at its new path when the moved family is ``checks``, and writes the
updated section when it lists families; the lint gate then checks P027 on the
result. The ``checks`` line is inserted before ``:checker:``, or after the last
field when there is none.

Impact and compatibility
------------------------

``palette_init`` writes one more file for a project with any family at a
project path, which the user commits with the others; a project whose families
are all internal sees no change. ``palette_layout_set`` changes the checks
document when it moves a listed family. No input or tool changes.

Implementation and transition
-----------------------------

Lands with the release that carries RFC-0005, so no project set up by that
release lacks the section.

Verification strategy
---------------------

Host tests: ``palette_init`` with project placements writes the checks document
listing them, and ``palette check`` on a copy without ``_palette/`` reads only
them; with every family internal it writes none; with a checks document present
it keeps its other sections. ``palette_layout_set`` moving a listed family, an
internal family to a project path, and a listed family to internal updates the
section with no P027; a section stating ``None.`` stays; moving the checks
document without a ``checks`` line adds the line.

Alternatives and costs
----------------------

- The ``palette-init`` skill writing the section by hand: the first move leaves
  it stale, and P027 reports it after the fact.
- Deriving the section from the layout in ``palette generate``: the checks
  document is not generated, and a project may keep its section empty on
  purpose.

Open questions
--------------

None.

References
----------

- RFC-0005: the ``Families`` section and P027.
- palette ``11b4abf``: ``crates/palette/src/ops/init.rs``.
