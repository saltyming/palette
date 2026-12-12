Contributing — palette
======================

:Status: Maintained
:Date: 2026-12-12

Branches
--------

Work lands on ``main``. A change starts on its own branch named
``<type>/<topic>`` with the commit types below (``feat/project-modules``,
``fix/changeset-target``) and reaches ``main`` through a pull request. A
release is numbered ``YY.MM.N`` as slate-agent-kit numbers its releases: the
year and month of the release and its ordinal in that month from 0. A release
that slate-agent-kit ships carries the number of that slate release.

Commits
-------

A commit message is ``<type>(<scope>): <subject>``, a blank line, then a
body. The scope names the part of palette changed (``lint``, ``changeset``,
``server``, ``templates``) and may be left out for a cross-cutting change. The
types are ``feat``, ``fix``, ``docs``, ``chore``, ``refactor``, ``test`` and
``perf``. Signing and attribution follow the committer's own git settings. An
unrelated refactor goes in its own commit.

Pull requests
-------------

A pull request states what changed, with the records that decided it; the
commands run and what was not run; and whether a consumer that pins palette,
slate-agent-kit's kits or a project's submodule, needs a new pin. A reviewer
checks the change against the verification below before merging.

Verification
------------

Before a change is proposed::

  cargo build --release --workspace
  cargo test --release --workspace
  cargo clippy --workspace --all-targets --all-features -- -D warnings
  cargo fmt --all -- --check
  palette check .

CI repeats the Rust steps on Linux, macOS and Windows; a change is not
complete until that run is green.

Records
-------

:Amends: none
:Acceptance: who-and-time

A record names older records only. ``Depends`` lists the records whose
contract it uses directly, ``Supersedes`` the records it replaces, written
``RFC-NNNN (in part: <what is replaced>)`` when it replaces part of one, and
``Related`` the older records a reader needs for context.
