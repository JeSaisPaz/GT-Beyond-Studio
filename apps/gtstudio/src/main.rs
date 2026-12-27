//! `gtstudio` — GT Beyond Studio command line (design §5).
//! `gtstudio <command> [--project DIR] [--json]`: every operation, plus `new`, `check`, `build`,
//! `test`, `publish`. JSON on stdout, exit 0 / 1 / 2 as `gtmod`.

mod mcp;

use std::path::{Path, PathBuf};

use gtmod::json::E_USAGE;
use studio_core::op;
use studio_core::project;
use studio_core::{to_json, Diagnostic, Response, E_NOT_IMPLEMENTED, EXIT_USAGE};

const USAGE: &str = "usage: gtstudio <command> [--project DIR] [--json]\n\
commands:\n\
\x20 new <dir> --id <id> [--name <name>] [--author <author>]   scaffold a project (design 4.1)\n\
\x20 check [--project DIR]                                     check the mod (delegates to gtmod)\n\
\x20 build [--project DIR]                                     build the mod (delegates to gtmod)\n\
\x20 test [--project DIR]                                      run the mod in the game (game-control wiring)\n\
\x20 publish [--project DIR]                                   send the mod to the Workshop (M4)\n\
\x20 op '<json>' [--project DIR]                               apply one operation\n\
\x20 undo [--project DIR]                                      undo the last operation\n\
\x20 mcp [--project DIR]                                       MCP server over stdio, scoped to the project\n";

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The MCP server owns stdio: nothing may be printed to stdout on this path.
    if let Some(project) = mcp_requested(&args) {
        let code = match mcp::serve(&project).await {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("gtstudio mcp: {e}");
                2
            }
        };
        std::process::exit(code);
    }
    let (out, code) = run(&args);
    print!("{out}");
    std::process::exit(code);
}

/// If the command is `mcp`, return the project directory (--project, default ".").
fn mcp_requested(args: &[String]) -> Option<PathBuf> {
    let mut project = PathBuf::from(".");
    let mut command: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--project" => {
                if i + 1 < args.len() {
                    project = PathBuf::from(&args[i + 1]);
                }
                i += 2;
            }
            "--json" => i += 1,
            other => {
                if command.is_none() {
                    command = Some(other);
                }
                i += 1;
            }
        }
    }
    (command == Some("mcp")).then_some(project)
}

fn run(args: &[String]) -> (String, i32) {
    // Global options, anywhere on the line: --project <dir> (default "."), --json (accepted;
    // output is always JSON, as gtmod).
    let mut project_dir = ".".to_string();
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--project" => {
                if i + 1 >= args.len() {
                    return usage_error("--project requires a directory");
                }
                project_dir = args[i + 1].clone();
                i += 2;
            }
            "--json" => i += 1,
            other => {
                rest.push(other.to_string());
                i += 1;
            }
        }
    }

    let Some(command) = rest.first().map(String::as_str) else {
        return (USAGE.to_string(), EXIT_USAGE);
    };
    let project = Path::new(&project_dir);
    match command {
        "new" => run_new(&rest[1..]),
        "check" | "build" => {
            // Delegation to the shared code (design 4): gtmod takes the mod directory positionally.
            gtmod::execute(&[command.to_string(), project_dir.clone()])
        }
        "test" => not_implemented("test", "game-control wiring (docs/obsidian/11 - Plan M1 - Window and MCP.md)"),
        "publish" => not_implemented("publish", "publish is M4 (docs/obsidian/14 - Plan M4 - Publish and Release.md)"),
        "op" => {
            let Some(json) = rest.get(1) else {
                return usage_error("usage: gtstudio op '<json>' [--project DIR]");
            };
            op::run_op(project, json, "op")
        }
        "undo" => op::run_op(project, "{\"op\":\"undo\"}", "undo"),
        "help" | "-h" | "--help" => (USAGE.to_string(), studio_core::EXIT_OK),
        other => usage_error(&format!("unknown command: {other}")),
    }
}

fn run_new(args: &[String]) -> (String, i32) {
    let mut dir: Option<String> = None;
    let mut id: Option<String> = None;
    let mut name: Option<String> = None;
    let mut author: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                id = args.get(i + 1).cloned();
                i += 2;
            }
            "--name" => {
                name = args.get(i + 1).cloned();
                i += 2;
            }
            "--author" => {
                author = args.get(i + 1).cloned();
                i += 2;
            }
            option if option.starts_with('-') => return usage_error(&format!("unknown option: {option}")),
            d => {
                if dir.is_some() {
                    return usage_error("usage: gtstudio new <dir> --id <id> [--name <name>] [--author <author>]");
                }
                dir = Some(d.to_string());
                i += 1;
            }
        }
    }
    let (Some(dir), Some(id)) = (dir, id) else {
        return usage_error("usage: gtstudio new <dir> --id <id> [--name <name>] [--author <author>]");
    };
    project::new(&dir, &id, name.as_deref(), author.as_deref())
}

fn usage_error(message: &str) -> (String, i32) {
    (
        to_json(&Response {
            ok: false,
            command: "gtstudio".to_string(),
            op: None,
            files: Vec::new(),
            diagnostics: vec![Diagnostic::simple(E_USAGE, message)],
        }),
        EXIT_USAGE,
    )
}

/// Honest stub: exit 2 with a JSON diagnostic naming the milestone that implements the command.
/// No fake success (Main's call, docs/obsidian/01 - Decisions.md).
fn not_implemented(command: &str, message: &str) -> (String, i32) {
    (
        to_json(&Response {
            ok: false,
            command: command.to_string(),
            op: None,
            files: Vec::new(),
            diagnostics: vec![Diagnostic::simple(E_NOT_IMPLEMENTED, message)],
        }),
        EXIT_USAGE,
    )
}
