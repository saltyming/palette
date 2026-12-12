RFC-0003: palette writes and checks a project's SPDX header
===========================================================

:Status: Accepted
:Implementation: complete — the checks document's License section, the header
  on created and generated documents, rule P025, the spdx tool and command
:Verification: runtime — 2026-12-12; cargo test, clippy and fmt on macOS, and
  palette check and spdx run on a copy of SaltyOS's documents with its
  expression, the Linux and Windows CI run has not been made
:Areas: write tools; lint; command line
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T06:39Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0002 (direct use of the checks family, its template and rule P022
  for an invalid setting)
:Supersedes: none
:Related: none
:Changes: spec/palette-server.rst (Templates as schema; Changesets and staging;
  Lint rules; Write tools; Command line)
:Description: A project sets its SPDX license expression in its checks
  document, palette writes the header into every document it creates in the
  families that carry it, the lint reports a missing or different header, and
  an spdx tool adds or corrects headers.

Summary
-------

A project's checks document declares its SPDX license expression and the
families whose documents carry it. Every document palette creates in those
families starts with ``.. SPDX-License-Identifier: <expression>`` and a blank
line, an edit keeps the header it finds, a staging document carries the header
of the maintained document it comes from, and an index carries it when the
project asks. Rule P025 reports a document of those families whose first line
is not that header. ``palette spdx <project>`` reports what is missing or
different, and ``--fix``, or the write tool ``palette_spdx``, adds or corrects
the headers in one transaction.

Problem and context
-------------------

palette writes documents with no license header. A project that requires one on
every file, as SaltyOS's build does, gets records and changesets from palette
that fail its license check until someone adds the line by hand, and nothing in
palette notices a header that is missing or names another license.

Evidence
--------

- palette 26.10.2 at commit ``389c5c6``: no source file under
  ``crates/palette/src`` handles an SPDX header or a license.
- SaltyOS (saltyming.dev:saltyarn/saltyos/saltyos, revision ``196242fb03``):
  every record and changeset starts with
  ``.. SPDX-License-Identifier: GPL-2.0-only OR CC-BY-4.0`` (for example
  ``docs/rfcs/rfc-0192-a-units-error-costs-that-unit-not-the-boot.rst:1``), and
  its build's license rule exempts only the generated indexes and staging
  (``buildutil.toml:1195-1203``). On 2026-12-12 the six records and six
  changesets palette created there that day carried no header and were fixed by
  hand.

Goals and non-goals
-------------------

Goals: one committed setting for the expression and its families; the header
written by every palette write that creates a document; a rule that reports a
missing or different header; a tool that adds or corrects headers.

Non-goals: copyright lines (``SPDX-FileCopyrightText``); checking that an
identifier is on the SPDX license list; headers on files that are not palette
documents; inferring a header from documents a project already has.

Requirements and invariants
---------------------------

1. The expression and the families MUST be set only in the committed checks
   document; without the setting palette writes no header and P025 reports
   nothing.
2. A document palette creates in a listed family MUST start with the header
   line followed by one blank line; an edit MUST keep the header it finds.
3. A staging document MUST carry the header of the maintained document it comes
   from; an index MUST carry the header only when the setting asks for it.
4. The lint MUST report, as an error, a document of a listed family whose first
   line is not the header with the configured expression (P025).
5. The spdx tool MUST change only a document's header lines, MUST run as one
   transaction behind the write tools' lint gate, and without ``fix`` MUST
   change nothing.
6. A document of an internal family MUST NOT be given a header.
7. The expression MUST parse as an SPDX license expression: identifiers,
   ``LicenseRef-`` references, ``WITH``, ``AND``, ``OR`` and parentheses; one
   that does not is reported by P022.

Design
------

**Setting.** The checks document gains a ``License`` section with
``:Expression:`` (the SPDX expression), ``:Families:`` (the families whose
documents carry it; every committed family when absent) and ``:Indexes:``
(``yes`` or ``no``, default ``no``). The header is always the RST comment
``.. SPDX-License-Identifier: <expression>``.

**Writes.** Creating a record, a changeset's first edit and a new design or
specification document write the header first. Every other edit changes only
the lines it concerns, so a header stays. ``generate`` writes each staging
document with its maintained document's header, and each index with the header
when ``:Indexes:`` is ``yes``.

**Rule P025.** For each document of a listed family, the first line must be the
header with the configured expression and the second line blank; a missing
header and a different expression are reported at line 1 as errors. A write
tool that touches such a document is refused under the existing lint gate, so
palette's own writes keep headers right once the setting exists.

**Tool.** ``palette spdx <project>`` lists every document whose header is
missing or different and exits 1 when there is one;
``palette spdx <project> --fix`` inserts or replaces those headers. The write
tool ``palette_spdx`` takes ``project``, ``fix`` and ``dry_run`` and does the
same through the server, returning the diff.

Impact and compatibility
------------------------

A project without a ``License`` section sees no change. A project that adds one
gets P025 errors on its existing documents until it runs
``palette spdx --fix``; until then a write tool that touches such a document is
refused. The server gains one write tool, which changes no existing tool, so
the descriptor's contract number does not rise.

Implementation and transition
-----------------------------

Lands after the checks family of RFC-0002. The setting and its parsing come
first, then the header on writes and generation, then P025, then the tool and
the command. A project turns the setting on and runs ``--fix`` in the same
change.

Verification strategy
---------------------

Host tests: a record, a changeset and a new specification created under the
setting start with the header and a blank line; an edit of a document with a
header keeps it; staging carries its source's header and an index carries one
only with ``:Indexes: yes``; P025 on a missing header, on another expression
and on a document of an unlisted family (none); an unparsable expression yields
P022; ``palette spdx`` without ``--fix`` changes nothing and exits 1, with
``--fix`` makes P025 silent; ``palette_spdx`` returns the same diff. Run on a
copy of SaltyOS's documents with its expression and ``:Indexes: no``, P025
reports only the files without a header.

Alternatives and costs
----------------------

- Inferring the header from a project's existing documents: a wrong header
  would spread silently, and a project's first document has nothing to copy.
- The setting in ``_palette/layout.rst``: it is internal and not committed, so
  a checkout or CI would not see it.
- A header in each family's template: the templates are palette's, shared by
  every project, and the license is a project's.

Open questions
--------------

None.

References
----------

- RFC-0002: the checks family and rule P022.
- SaltyOS revision ``196242fb03``: ``buildutil.toml`` (license rules),
  ``docs/rfcs/rfc-0192-a-units-error-costs-that-unit-not-the-boot.rst``.
