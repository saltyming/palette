RFC-0008: A forbid rule reads a block of prose with its lines joined
====================================================================

:Status: Accepted
:Implementation: complete — the Forbid rule's block reading in lint/project.rs,
  its host test and the checks template
:Verification: runtime — 2026-12-12; host tests of a phrase split across a
  paragraph's lines, of blocks a match does not span and of two matches on one
  line, the workspace build, tests, clippy and fmt on macOS, and palette check
  over the SaltyOS documents, the Linux and Windows CI run has not been made
:Areas: lint; checks document
:Authors: Claude Opus 5.5
:Reviewers: Hamin Sung
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T19:00Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0002 (direct use of the checks document's declarative rules,
  their Severity, Families and Message fields, and their findings in the lint
  tool, the write gate and palette check)
:Supersedes: RFC-0002 (in part: a Forbid rule matching each line of prose
  alone)
:Related: none
:Changes: spec/palette-server.rst (The checks document; Project rules);
  templates/checks.rst (the Rules placeholder says a Forbid pattern is matched
  against each block of prose with its lines joined)
:Description: A checks document's Forbid rule matches each block of prose with
  its lines joined by single spaces and reports every match at the line where
  it starts, so a forbidden phrase that a line break splits is still reported.

Summary
-------

A ``Forbid`` rule of the checks document reads each block of prose (a
paragraph, a list item, a field, a definition body or a title) with its lines
trimmed and joined by single spaces, and reports every match, at the line where
the match starts, with the match. A phrase that the 79-column wrapping splits
across two lines is then reported as it is on one line. Lines that are not
prose stay outside every block, and no match spans two blocks.

Problem and context
-------------------

A project declares a ``Forbid`` rule to keep a word or a phrase out of its
documents. palette writes prose wrapped at 79 columns, and so do authors
following its house style, so a phrase of two or more words is split by a line
break wherever the wrapping falls. The rule matches one line at a time, so a
phrase split that way is not reported: the rule holds for a phrase only while
the phrase happens to sit on one line, and a later rewrap of the same paragraph
can hide an occurrence the rule reported before.

A line also yields at most one finding, so a second forbidden match on the same
line surfaces only after the first is fixed.

Evidence
--------

Each item is a reading of the named source on 2026-12-13.

- The ``Forbid`` test matches ``re.find`` against the text of each prose line
  alone and reports one finding per line
  (``crates/palette/src/lint/project.rs:82-95``).
- The specification states the same: a pattern "no prose line of those
  documents may match" (``docs/spec/palette-server.rst:120``) and a rule that
  "reports each prose line that matches, at that line, with the match"
  (``:569``); the template says "a pattern no prose line of a document of those
  families may match" (``templates/checks.rst:47``).
- Prose is wrapped at 79 columns by every write tool and by ``palette reflow``
  (``crates/palette/src/reflow.rs:26``).
- ``Doc::prose_blocks`` already divides a document into the runs inline markup
  may wrap in: a title alone, and runs of text lines that end at a blank line,
  any line that is not text, and before a line that opens a list item or a
  field (``crates/palette/src/rst.rs:565-603``). Reflow rewraps these same
  blocks (``crates/palette/src/reflow.rs:152``).
- In the SaltyOS documents on 2026-12-12, after a project rule forbidding a set
  of phrases was added and its line findings fixed, a scan that joined each
  paragraph's lines found three more occurrences, each split across two lines,
  which the rule had not reported.

Goals and non-goals
-------------------

None.

Requirements and invariants
---------------------------

1. A ``Forbid`` rule MUST match its pattern against each prose block of a
   document of its families, as ``Doc::prose_blocks`` divides it: the block's
   lines with leading and trailing whitespace removed, joined by one space
   each.
2. It MUST report every match the pattern finds in a block, each at the line
   where the match starts and with the matched text, in the message form it
   uses now; findings equal in rule, file, line and message are reported once,
   as lint reports every rule's.
3. A line that is not prose (blank, literal, comment, directive or other
   explicit markup) MUST remain outside every block, so a literal block is
   never matched, as now.
4. A match MUST NOT span two blocks: a paragraph and the next, two list items,
   two fields, or a definition term and its body.
5. The specification and the checks template MUST state that a pattern is
   matched against each block of prose with its lines joined, so an author
   writes a phrase with single spaces and the anchors ``^`` and ``$`` mean the
   start and end of a block.

Design
------

``declarative`` in ``lint/project.rs`` takes the blocks from
``doc.prose_blocks()``. For each block it builds the joined text and, beside
it, the offset in that text where each line begins. It runs ``find_iter`` over
the joined text; for each match it finds the last line whose offset is at or
before the match's start and reports the finding there, with the rule's message
and the match in backticks, as today.

The joining removes only a line's leading and trailing whitespace and puts one
space between lines; whitespace inside a line is kept. A link target split over
two lines is joined with a space like any other break; a pattern does not
depend on it.

Impact and compatibility
------------------------

A rule reports what it reported before, plus the matches a line break split and
any further match on a line that already had one. A project whose documents
were clean under the old reading can have new findings, and an ``error`` rule
then refuses a write to such a document until it is fixed; that is the intent
of the change. A pattern anchored with ``^`` or ``$`` to mean a line now means
a block; a pattern written against a single line otherwise matches as before,
because a line's text is part of its block's joined text.

No document format, tool input or output field changes.

Implementation and transition
-----------------------------

The change is in ``crates/palette/src/lint/project.rs``, with tests in
``crates/palette/tests/project_rules.rs``. The template
``templates/checks.rst`` changes with it. The specification's two sections
change through this record's changeset and are promoted when the code lands.

Verification strategy
---------------------

Host tests:

- a phrase split across two lines of one paragraph is reported once, at its
  first line;
- the same phrase split between two list items, between two fields, or between
  a paragraph and the literal block after it is not reported;
- two different matches on one line give two findings;
- the existing single-line case keeps its finding, file, severity and message,
  in the lint tool, the write gate and ``palette check``.

``cargo test --release --workspace`` passes, and ``palette check`` over the
SaltyOS documents reports no finding of its project rules after the occurrences
above were fixed.

Alternatives and costs
----------------------

- Keep the line reading and tell authors to write ``\s+`` between words. A
  line's text holds no line break, so the pattern still cannot match across
  lines.
- Match the pattern against the whole document text. A match could then join
  the end of one block to the start of the next, or reach into a literal block,
  which is not prose.
- Join the lines but report only the first match of a block. A block of several
  lines would hide every further match until the first is fixed, which is the
  line reading's second fault in a larger unit.
- Exclude header fields from a rule by a setting. Header fields are prose and
  can carry the phrases a rule forbids; no rule has needed to skip them, so no
  setting is added.

Open questions
--------------

None.

References
----------

- ``crates/palette/src/lint/project.rs``
- ``crates/palette/src/rst.rs`` (``Doc::prose_blocks``)
- ``docs/spec/palette-server.rst`` (The checks document; Project rules)
