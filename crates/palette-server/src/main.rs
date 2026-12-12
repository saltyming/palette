//! Entry point of the palette command: MCP server over stdio and the command-line checker.
//!
//! Owns argument handling and process startup only. `palette` serves MCP,
//! `palette check <project>` prints lint findings, `palette generate <project>` writes the
//! generated files, `palette reflow <project> [paths]` rewraps the prose of existing
//! documents, `palette search`, `palette related` and `palette read` query the
//! graph of the documents, `palette --read-only-tools` prints
//! the read tool names and `palette --version` prints the version. The work is in the
//! `palette` library; the MCP layer is in this crate's `server` module.

use std::path::PathBuf;

use palette::ops::Ctx;
use palette::project::{ProcessEnv, Roots};
use palette_server::server::{PaletteServer, read_only_tool_names};
use rmcp::ServiceExt;

mod handshake;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None => serve(),
        Some("check") if args.len() >= 2 => palette::cli::check_args(&args[1..]),
        Some("allow") => palette::cli::allow(&args[1..]),
        Some("revoke") => palette::cli::revoke(&args[1..]),
        Some("spdx") => palette::cli::spdx(&args[1..]),
        Some("generate") => match args.get(1) {
            Some(p) if args.len() == 2 => palette::cli::generate(p),
            _ => usage(),
        },
        Some("reflow") => match args.get(1) {
            Some(p) => palette::cli::reflow(p, &args[2..]),
            None => usage(),
        },
        Some("search") => palette::cli::search(&args[1..]),
        Some("related") => palette::cli::related(&args[1..]),
        Some("read") => palette::cli::read(&args[1..]),
        Some("--read-only-tools") if args.len() == 1 => {
            for name in read_only_tool_names() {
                println!("{name}");
            }
            0
        }
        Some("--version") if args.len() == 1 => {
            println!("palette {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some(_) => usage(),
    };
    std::process::exit(code);
}

fn usage() -> i32 {
    eprintln!("usage: palette                  serve MCP over stdio");
    eprintln!(
        "       palette check <project> [--run-modules] [--edit-check both|base|sentences|off]"
    );
    eprintln!("                                [--link-check all|documents]");
    eprintln!(
        "                                print lint findings; exit 1 on an error (needs no _palette/)"
    );
    eprintln!(
        "       palette allow <project> <module>   let the project's module run (the user's consent)"
    );
    eprintln!("       palette revoke <project> <module>  withdraw that consent");
    eprintln!("       palette generate <project>  write the indexes and staging documents");
    eprintln!(
        "       palette spdx <project> [--fix]  list (or, with --fix, add) missing license headers"
    );
    eprintln!(
        "       palette reflow <project> [paths]  rewrap the prose of the project's documents at 79 columns"
    );
    eprintln!(
        "       palette search <project> <words...> [--kind k] [--family f] [--status s] [--limit n] [--json]"
    );
    eprintln!("       palette related <project> <node> [--edge k] [--depth n] [--json]");
    eprintln!("       palette read <project> <node> [--as maintained|staged|both] [--json]");
    eprintln!("       palette --read-only-tools");
    eprintln!("       palette --version");
    2
}

fn serve() -> i32 {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("palette: cannot start the runtime: {e}");
            return 1;
        }
    };
    match rt.block_on(run_server()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("palette: {e}");
            1
        }
    }
}

async fn run_server() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let cwd: PathBuf = std::env::current_dir()?;
    let roots = Roots::from_env(&ProcessEnv, &cwd);
    if roots.project_root.is_none() && roots.extra_roots.is_empty() {
        tracing::warn!(
            "no project root: cwd {} is not a plausible project directory and no *_PROJECT_DIR env is set; every tool will fail with no_project_root until PALETTE_EXTRA_ROOTS or SLATE_PROJECT_DIR is set",
            cwd.display()
        );
    }
    let server = PaletteServer::new(Ctx::new(roots));
    // Antigravity sends `server/discover` before `initialize`; answer it so
    // the library sees `initialize` first (handshake.rs).
    let mut stdout = tokio::io::stdout();
    let stdin = handshake::skip_discover(tokio::io::stdin(), &mut stdout).await?;
    let running = server.serve((stdin, stdout)).await?;
    tokio::select! {
        r = running.waiting() => { r?; }
        _ = shutdown_signal() => {}
    }
    Ok(())
}

#[cfg(unix)]
async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
