//! `gtstudio mcp` — MCP server over stdio (design §5), scoped to one project directory.
//!
//! Rights as the owner decided (grilling round 2): a connected assistant may do everything,
//! publishing included; the only limit is outside (owner approval at the Workshop); no
//! Studio-side guard. Main's dissent is recorded in `docs/obsidian/01 - Decisions.md`.
//! Every mutation goes through `studio_core::op::apply` — the one path (design §4), so CLI,
//! window and MCP cannot drift apart and undo works for all.

use std::path::Path;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::JsonSchema;
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler, ServiceExt};
use serde::Deserialize;

use studio_core::op;
use studio_core::project;

#[derive(Clone)]
pub struct StudioMcp {
    project: std::path::PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpArgs {
    /// The operation JSON, e.g. {"op":"add_car","id":838,"name":"My Car","brand":"My Brand"}
    /// or {"op":"set_car_data","car":838,"field":"price","value":12000}
    pub json: String,
}

#[tool_router]
impl StudioMcp {
    #[tool(description = "Apply one Studio operation to the open project (add_car, set_car_data). Every mutation is undoable with the undo tool.")]
    async fn op(&self, Parameters(args): Parameters<OpArgs>) -> Result<CallToolResult, ErrorData> {
        Ok(json_result(op::run_op(&self.project, &args.json, "op")))
    }

    #[tool(description = "Undo the last operation applied to the open project.")]
    async fn undo(&self) -> Result<CallToolResult, ErrorData> {
        Ok(json_result(op::run_op(&self.project, "{\"op\":\"undo\"}", "undo")))
    }

    #[tool(description = "Check the mod (delegates to gtmod check): manifest, API, permissions, sandbox, patches, pictures, texts and GTTS script compilation.")]
    async fn check(&self) -> Result<CallToolResult, ErrorData> {
        Ok(json_result(gtmod::execute(&[
            "check".to_string(),
            self.project.to_string_lossy().to_string(),
        ])))
    }

    #[tool(description = "Build the mod package (delegates to gtmod build).")]
    async fn build(&self) -> Result<CallToolResult, ErrorData> {
        Ok(json_result(gtmod::execute(&[
            "build".to_string(),
            self.project.to_string_lossy().to_string(),
        ])))
    }

    #[tool(description = "Read the open project: path, mod.toml, studio.toml and the car list with data and default marks.")]
    async fn project_info(&self) -> Result<CallToolResult, ErrorData> {
        match project::info(&self.project) {
            Ok(info) => Ok(CallToolResult::structured(
                serde_json::to_value(info).unwrap_or(serde_json::Value::Null),
            )),
            Err(d) => Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                "{}: {}",
                d.code, d.message
            ))])),
        }
    }

    #[tool(description = "Render a picture of a car model or menu page. Not implemented yet: M2.")]
    async fn render(&self) -> Result<CallToolResult, ErrorData> {
        Ok(CallToolResult::error(vec![ContentBlock::text(
            "render is M2 (docs/obsidian/12 - Plan M2 - Cars and Pictures.md)",
        )]))
    }

    #[tool(description = "Screenshot of the running game. Not implemented yet: needs the game-control wiring.")]
    async fn screenshot(&self) -> Result<CallToolResult, ErrorData> {
        Ok(CallToolResult::error(vec![ContentBlock::text(
            "screenshot needs the game-control wiring (docs/obsidian/11 - Plan M1 - Window and MCP.md)",
        )]))
    }
}

#[tool_handler]
impl ServerHandler for StudioMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("gtstudio", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "GT Beyond Studio MCP server, scoped to one project directory. Apply operations \
                 with `op`, inspect with `project_info`, verify with `check` and `build`. Every \
                 mutation is undoable with `undo`.",
            )
    }
}

/// Shape a (stdout JSON, exit code) pair from the CLI contract into a tool result: the JSON as
/// structured content, the raw text as content, is_error on non-zero exit.
fn json_result((out, code): (String, i32)) -> CallToolResult {
    let value: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| serde_json::Value::String(out.clone()));
    let mut result = CallToolResult::structured(value);
    result.content = vec![ContentBlock::text(out)];
    if code != 0 {
        result.is_error = Some(true);
    }
    result
}

/// Serve MCP over stdio until the client disconnects. The server owns stdout on this path:
/// nothing may be printed to stdout while it runs.
pub async fn serve(project: &Path) -> Result<(), String> {
    let service = StudioMcp { project: project.to_path_buf() };
    let running = service
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| format!("mcp serve: {e}"))?;
    running.waiting().await.map_err(|e| format!("mcp wait: {e}"))?;
    Ok(())
}
