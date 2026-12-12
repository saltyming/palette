//! The palette MCP server over the `palette` library.
//!
//! Owns the MCP layer only: tool registration, descriptions, annotations and the
//! mapping of results and errors to MCP results. Every read, lint and write is a call
//! into the library. The binary (`main.rs`) parses the command line, serves MCP over
//! stdio and answers the pre-`initialize` handshake.

pub mod server;
