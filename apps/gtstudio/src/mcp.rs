//! `gtstudio mcp`: every command of the Studio as a tool, over stdin and stdout. An assistant may do all that the
//! window can (owner's decision, `docs/obsidian/01 - Decisions.md`); the Workshop's approval is what stands outside.

use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;
use studio_app::Studio;

#[derive(Clone)]
struct Server(Arc<Studio>);

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("gtstudio", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "GT Beyond Studio makes mods for GT Beyond (Gran Turismo PSP on the PC). `project_info` shows the open mod; \
                 `set` changes one value of a .toml file, `write_file` a script; every change can be taken back with `undo`. \
                 `check` and `build` say what is wrong, `start_game` shows it in the game.",
            )
    }

    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let tools = self.0.commands().map(|c| Tool::new(c.name.clone(), c.about.clone(), Arc::new(c.fields.clone())));
        Ok(ListToolsResult { tools: tools.collect(), ..Default::default() })
    }

    async fn call_tool(&self, asked: CallToolRequestParams, _: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let studio = self.0.clone();
        // A build or an import takes its time; the connection stays awake.
        let reply = tokio::task::spawn_blocking(move || studio.reply(&asked.name, Value::Object(asked.arguments.unwrap_or_default())));
        let mut reply = reply.await.map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        // A picture goes as a picture, not as text.
        let picture = reply["value"].as_object_mut().and_then(|v| v.remove("data")).and_then(|d| d.as_str().map(str::to_string));
        let failed = reply["ok"] != true;
        let mut content = vec![ContentBlock::text(reply.to_string())];
        content.extend(picture.map(|data| ContentBlock::image(data, "image/png")));
        let mut result = CallToolResult::structured(reply);
        result.content = content;
        result.is_error = Some(failed);
        Ok(result.into())
    }
}

/// Until the assistant hangs up. Nothing else may write to stdout meanwhile.
pub fn serve(studio: Studio) -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let studio = Arc::new(studio);
        let running = Server(studio.clone()).serve(rmcp::transport::stdio()).await.map_err(|e| e.to_string())?;
        let ended = running.waiting().await.map(|_| ()).map_err(|e| e.to_string());
        studio.close();
        ended
    })
}
