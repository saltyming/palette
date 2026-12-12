//! palette: reads, checks and writes the palette documents of one project.
//!
//! The library holds every read, lint and write; it has no MCP dependency, so a
//! project's own build can link it. The `palette-server` crate puts the MCP server and
//! the `palette` binary above it. The contract is `docs/spec/palette-server.rst`.

pub mod backlog;
pub mod changeset;
pub mod checks;
pub mod cli;
pub mod directives;
pub mod docs;
pub mod edit;
pub mod errors;
pub mod generated;
pub mod graph;
pub mod layout;
pub mod license;
pub mod lint;
pub mod modules;
pub mod ops;
pub mod params;
pub mod project;
pub mod records;
pub mod reflow;
pub mod rst;
pub mod schema;
pub mod state;
pub mod status;
pub mod text;
pub mod tools;
pub mod util;
pub mod vfs;
