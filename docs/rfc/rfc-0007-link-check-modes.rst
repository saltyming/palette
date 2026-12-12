RFC-0007: A check can leave links outside the documents unchecked
=================================================================

:Status: Accepted
:Implementation: complete — the Link check setting, its overrides and P004's
  documents mode
:Verification: runtime — 2026-12-12; host tests of each link check mode, the
  setting, the overrides, the CLI option and the write gate on macOS, the Linux
  and Windows CI run has not been made
:Areas: lint; checks document; command line
:Authors: Claude Opus 5.5
:Reviewers: Hamin Sung
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T10:07Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0002 (direct use of the checks document's Settings section and of
  the way the Edit check mode is selected)
:Supersedes: none
:Related: RFC-0005 (a checkout without _palette/ reads exactly the places the
  Families section lists)
:Changes: spec/palette-server.rst (The checks document; Lint rules; Read tools;
  Command line; Conformance)
:Description: A Link check setting, the lint tool's link_check input and
  palette check --link-check choose whether rule P004 reports a missing link
  target outside the documents, so a check over a copy that holds only the
  documents passes where a checkout still checks every link.

Summary
-------

The checks document's ``Settings`` section gains
``:Link check: all | documents``. In the ``all`` mode, the default, rule P004
is unchanged. In the ``documents`` mode, P004 does not report a link whose
target is missing when that target lies outside every place a document family
occupies; every other P004 finding stays. ``palette check --link-check <mode>``
and the lint tool's ``link_check`` input select the mode for one run before the
setting, as ``--edit-check`` and ``edit_check`` do for P021.

Problem and context
-------------------

P004 reports a link whose target file does not exist, and a project's documents
link to its source as well as to each other. A check that runs where only the
documents are present, such as a build step that stages its declared inputs and
nothing else, finds every link into the source missing and fails, though the
checkout the documents came from holds every target. The project can stage its
whole source, and other repositories it links into, for a check of its
documents, or it cannot gate a build on palette at all.

Evidence
--------

- SaltyOS (saltyming.dev:saltyarn/saltyos/saltyos, revision ``196242fb03``),
  2026-12-12: its documents hold about 270 links whose target lies outside
  ``docs/``: 70 into ``kernite/``, 70 into ``lib/``, 57 into ``userland/``, 21
  into ``tools/``, 13 into ``toolchain/`` and the rest into ``boot/``,
  ``ports/``, ``src/`` and root files. The ``toolchain/llvm-project``,
  ``toolchain/rust`` and ``tools/buildutil`` targets are other repositories,
  which its build reads only as declared inputs.
- Its build runs a check in a sandbox that holds only the declared sources; one
  ``palette check`` of its documents takes 3.7 s on the author's machine.
- The user's decision of 2026-12-12: a palette setting, rather than staging
  every link target in the build or filtering P004 in the build's own module.

Goals and non-goals
-------------------

Goals: a check over the documents alone passes when the documents are
consistent among themselves; a checkout keeps checking every link by default.

Non-goals: checking anchors in files that are not documents, which P004 does
not do today; changing any other rule; a list of path prefixes to skip.

Requirements and invariants
---------------------------

1. The checks document's ``Settings`` section MAY carry ``:Link check:`` with
   the value ``all`` or ``documents``; any other value MUST be reported as
   P022.
2. The mode in force MUST be the lint tool's ``link_check`` input or
   ``palette check --link-check`` when given, else the setting, else ``all``.
   An invalid input MUST be refused as ``invalid_params``, and an invalid
   command-line value as a usage error. A write tool's lint gate MUST use the
   setting, else ``all``.
3. In the ``all`` mode P004 MUST behave as before this record.
4. In the ``documents`` mode P004 MUST NOT report a missing target that lies
   outside every place a document family occupies: the folder or file of each
   family the layout, or else the Families section, places at a project path,
   and ``_palette/`` when the project has one.
5. In the ``documents`` mode P004 MUST still report a missing target inside
   those places, a missing anchor in a document, a link that leaves the file
   system root and a link from a document under a project path into
   ``_palette/``.

Design
------

``checks.rs`` reads the setting into a ``LinkCheck`` mode beside ``EditCheck``,
with the same resolution: an override, then the setting, then the default. The
lint options carry the override; ``palette check`` parses ``--link-check`` as
it parses ``--edit-check``, and the lint tool takes ``link_check`` as it takes
``edit_check``. P004 computes the target as now; in the ``documents`` mode,
before it tests whether the target exists, it skips a target that is under no
family place and not under ``_palette/``. A link into such a place is checked
in full, so a link from a design document to a missing record still fails.

The checks template's ``Settings`` placeholder names the new field and its
modes.

Impact and compatibility
------------------------

Nothing changes for a project that sets nothing and passes no override. A
checks document that sets ``:Link check:`` is reported as P022 by a palette
that predates this record, so a project that needs to read it with older
palettes passes ``--link-check`` on the command line instead of setting it.

Implementation and transition
-----------------------------

One change to the palette crate: the setting, the two overrides, the P004
branch, the template and the tests. SaltyOS's build check passes
``--link-check documents``; its checks document sets no mode, so a checkout and
the write tools check every link.

Verification strategy
---------------------

Host tests: with ``documents``, a link from a design document to a missing
source file is not reported while a link to a missing document, a missing
anchor in a document, a link that leaves the root and a link into ``_palette/``
are; with ``all`` and with no setting the missing source file is reported; an
invalid setting is P022; ``--link-check`` and ``link_check`` override the
setting, and an invalid value is refused; a write tool's gate follows the
setting.

Alternatives and costs
----------------------

- Stage every link target in the build: the check then depends on every source
  file and on the other repositories, which a build declares only as inputs,
  and runs again on any source change.
- Filter P004 in the project's build module: each project repeats it, matching
  on finding text, and the decision lives outside palette.
- The setting alone, without an override: a project that sets ``documents`` for
  its build also stops checking source links in a checkout and in the write
  tools.
- A list of path prefixes to skip: the project must keep it in step with its
  source tree, which the document places already describe.

Open questions
--------------

None.

References
----------

- RFC-0002: the checks document's ``Settings`` section and the edit check
  overrides.
- RFC-0005: the Families section a checkout reads.
- SaltyOS revision ``196242fb03``: ``docs/``.
