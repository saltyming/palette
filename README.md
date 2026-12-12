# palette

palette reads, checks and writes the palette documents of a project: its
records (RFCs and ADRs), its changesets of accepted and not yet implemented
edits, the staging and index documents generated from them, and the
maintained design and specification documents. It runs as an MCP server for
coding agents and as a command-line checker (`palette check`).

The kits of [slate-agent-kit](https://github.com/saltyming/slate-agent-kit)
ship it, and a project may pin this repository as a submodule to check its
documents in its own build.

- `crates/palette`: the library and the `palette` binary.
- `templates/`: the template of each document family, compiled into the
  binary; the lint checks every document against its family's template.
- `docs/spec/palette-server.rst`: the server's contract.

```sh
cargo build --release --workspace
cargo test --release --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```
