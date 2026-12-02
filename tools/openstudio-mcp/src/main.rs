//! `openstudio-mcp`: a Model Context Protocol server (stdio transport) for building
//! OpenStudio plugins.
//!
//! It gives an AI agent the plugin guide, the live API surface of the framework (read from
//! the workspace sources, so it never goes stale), real manifest validation through
//! `openstudio-core`, Rust code generation for manifests, a plugin crate scaffolder that
//! wires the crate into the workspace, and `cargo check/test/clippy` for a plugin.
//!
//! Usage: `openstudio-mcp [--root <workspace dir>]`. Without `--root` the server uses
//! `OPENSTUDIO_ROOT`, then the nearest ancestor of the current directory that contains
//! `crates/openstudio`, then the workspace it was built from.

mod codegen;
mod docs;
mod lint;
mod server;
mod source;
mod tools;
mod workspace;

use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "openstudio-mcp {}\n\nMCP server (stdio) for building OpenStudio plugins.\n\n\
             USAGE: openstudio-mcp [--root <workspace dir>]",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("openstudio-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let root = match workspace::find_root(&args) {
        Ok(root) => root,
        Err(e) => {
            eprintln!("openstudio-mcp: {e}");
            std::process::exit(2);
        }
    };
    eprintln!("openstudio-mcp: serving workspace {}", root.display());

    let server = server::Server::new(root);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = server.handle_line(&line)
            && (writeln!(stdout, "{response}").is_err() || stdout.flush().is_err())
        {
            break;
        }
    }
}
