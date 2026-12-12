# palette

palette reads, checks and writes the palette documents of a project: its
records (RFCs and ADRs), its changesets of accepted and not yet implemented
edits, the staging and index documents generated from them, and the
maintained design and specification documents. It runs as an MCP server for
coding agents and as a command-line checker (`palette check`), and finds what
bears on a question across those documents (`palette search`). Summaries are
written by the agent into the documents and reported once their text changes;
palette uses no language model or embedding.

The kits of [slate-agent-kit](https://github.com/saltyming/slate-agent-kit)
ship it, and a project may pin this repository as a submodule to check its
documents in its own build.

- `crates/palette`: the library. It holds every read, lint and write, and
  the graph of a project's documents that `palette search`, `palette related`
  and `palette read` query; it has no MCP dependency, so a project's own
  build can link it.
- `crates/palette-server`: the MCP server and the `palette` binary, above the
  library.
- `templates/`: the template of each document family, compiled into the
  library; the lint checks every document against its family's template.
- `docs/spec/palette-server.rst`: the server's contract.

A project adds rules of its own in a committed checks document
(`docs/checks.rst` unless its layout places it elsewhere; the template is
`templates/checks.rst`): declarative rules palette applies, and executable
modules palette runs with the graph of the documents on standard input and
reads findings from. Both apply alike in the server's lint, in every write
tool's lint gate and in `palette check`. A module runs only after the user
has run `palette allow <project> <module>`, which ties the consent to the
module's declaration and sources as they are then; `palette check
--run-modules`, for a project's own build and CI, runs every module.

```sh
cargo build --release --workspace
cargo test --release --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```
