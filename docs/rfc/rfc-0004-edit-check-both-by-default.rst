RFC-0004: Edits are checked both ways by default
================================================

:Status: Accepted
:Implementation: complete — the default edit check mode
:Verification: runtime — 2026-12-12; host tests of each mode with and without a
  checks document setting, on macOS, the Linux and Windows CI run has not been
  made
:Areas: lint; changesets
:Authors: Claude Opus 5.5
:Reviewers: none yet
:Implementers: Claude Opus 5.5
:Accepted: Hamin Sung (2026-12-12T06:41Z)
:Date: 2026-12-12
:Revised: none
:Depends: RFC-0002 (direct use of the edit check modes and the Edit check
  setting)
:Supersedes: RFC-0002 (in part: the edit check mode in force when the checks
  document sets none)
:Related: none
:Changes: spec/palette-server.rst (Lint rules)
:Description: Without an Edit check setting, rule P021 checks an edit with a
  recorded base against that base and an edit without one by the sentences it
  drops, so the edits a project wrote before bases existed are checked too.

Summary
-------

When the checks document has no ``:Edit check:`` setting, or there is no checks
document, rule P021 runs in the ``both`` mode: an edit that recorded a base is
reported when its target changed after it was written, and an edit without a
base is reported for the sentences of its current target that it drops.
RFC-0002 set ``base`` as that default.

Problem and context
-------------------

Under ``base``, an edit without a recorded base is not checked at all, and
every edit written before palette recorded bases has none. A project's existing
changesets, the ones whose replace edits may already undo later text in
staging, would pass without a word, and the check would only start to matter
for edits written from now on.

Evidence
--------

- SaltyOS (saltyming.dev:saltyarn/saltyos/saltyos, revision ``196242fb03``),
  2026-12-12: none of its 409 replace edits carries a base, since palette has
  never written one; ``docs/changesets/rfc-0109.rst:1588`` drops a section that
  ``docs/spec/service-wire.rst:744`` added after the edit was written, so
  staging reverts it, and only the sentence comparison reports that edit. 319
  of the 409 edits drop sentences of their target, most as intended rewrites.
- The user's decision of 2026-12-12: the default is ``both``.

Goals and non-goals
-------------------

Goals: the existing edits of a project are checked without any setting.

Non-goals: changing the modes themselves, their severity, or the setting and
the overrides that select one.

Requirements and invariants
---------------------------

1. Without an ``:Edit check:`` setting, P021 MUST run in the ``both`` mode.
2. An ``:Edit check:`` setting, ``palette check --edit-check`` and the lint
   tool's ``edit_check`` parameter MUST select the mode as RFC-0002 states.

Design
------

The mode in force when the checks document sets none, or when there is no
checks document, is ``both``. Nothing else in RFC-0002's edit check changes.

Impact and compatibility
------------------------

A project with edits that drop sentences of their target gets a P021 warning
for each such edit until it records bases for them, by rewriting each edit
through ``palette_changeset_edit``, or sets another mode. The findings are
warnings and block no write tool.

Implementation and transition
-----------------------------

Lands with RFC-0002's edit check; the two are implemented together.

Verification strategy
---------------------

Host tests: with no checks document and with a checks document without
``:Edit check:``, an edit without a base that drops a sentence of its target is
reported and an edit with a matching base is not; ``:Edit check: base`` reports
neither.

Alternatives and costs
----------------------

- ``base`` as the default (RFC-0002): no noise, but no existing edit is
  checked, so the reversions already in a project stay hidden.
- ``sentences`` as the default: also checks edits written with a base, which
  reports every intended rewrite again after the base already shows the target
  has not changed.

Open questions
--------------

None.

References
----------

- RFC-0002: the edit check modes and the setting.
- SaltyOS revision ``196242fb03``: ``docs/changesets/rfc-0109.rst``,
  ``docs/spec/service-wire.rst``.
