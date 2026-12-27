//! MCP end-to-end test: spawn `gtstudio mcp`, speak JSON-RPC over stdio like a real client.
//! Verifies initialize, tools/list, and tools/call for op/undo/project_info against a real
//! project on disk (design §5: assistants are users of equal rank).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gtstudio-mcp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project: &PathBuf) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gtstudio"))
            .args(["mcp", "--project", &project.to_string_lossy()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn gtstudio mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        McpClient { child, stdin, stdout, next_id: 1 }
    }

    fn send(&mut self, message: &serde_json::Value) {
        writeln!(self.stdin, "{message}").expect("write to mcp stdin");
        self.stdin.flush().expect("flush");
    }

    /// Read lines until the response with the wanted id arrives (notifications are skipped).
    fn read_response(&mut self, id: u64) -> serde_json::Value {
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).expect("read mcp stdout");
            assert!(n > 0, "mcp server closed stdout unexpectedly");
            let value: serde_json::Value = serde_json::from_str(line.trim()).expect("mcp line is JSON");
            if value["id"] == id {
                return value;
            }
        }
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }));
        self.read_response(id)
    }

    fn call_tool(&mut self, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        self.request("tools/call", serde_json::json!({ "name": name, "arguments": arguments }))
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_server_serves_tools_over_stdio() {
    let dir = temp_dir("server");
    let (json, code) = studio_core::project::new(&dir.to_string_lossy(), "mcp-mod", None, None);
    assert_eq!(code, 0, "new failed: {json}");

    let mut client = McpClient::spawn(&dir);

    // initialize
    let init = client.request(
        "initialize",
        serde_json::json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test-client", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "gtstudio", "initialize: {init}");
    assert!(init["result"]["capabilities"]["tools"].is_object(), "tools capability: {init}");
    client.send(&serde_json::json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // tools/list
    let tools = client.request("tools/list", serde_json::json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in ["op", "undo", "check", "build", "project_info", "render", "screenshot"] {
        assert!(names.contains(&expected), "missing tool {expected}: {names:?}");
    }

    // tools/call op add_car
    let added = client.call_tool(
        "op",
        serde_json::json!({ "json": "{\"op\":\"add_car\",\"id\":838,\"name\":\"My Car\",\"brand\":\"My Brand\"}" }),
    );
    assert_eq!(added["result"]["isError"], false, "add_car: {added}");
    assert!(dir.join("cars/838/car.toml").is_file(), "add_car created the file");

    // tools/call op set_car_data, then undo restores
    let set = client.call_tool(
        "op",
        serde_json::json!({ "json": "{\"op\":\"set_car_data\",\"car\":838,\"field\":\"price\",\"value\":12000}" }),
    );
    assert_eq!(set["result"]["isError"], false, "set_car_data: {set}");
    let undone = client.call_tool("undo", serde_json::json!({}));
    assert_eq!(undone["result"]["isError"], false, "undo: {undone}");
    let text = std::fs::read_to_string(dir.join("cars/838/car.toml")).unwrap();
    assert!(text.contains("price = 0"), "undo restored price: {text}");

    // tools/call project_info returns the car list as structured content
    let info = client.call_tool("project_info", serde_json::json!({}));
    let cars = info["result"]["structuredContent"]["cars"].as_array().expect("cars array");
    assert_eq!(cars.len(), 1, "project_info cars: {info}");
    assert_eq!(cars[0]["name"], "My Car");

    // tools/call check returns gtmod's JSON shape (script compilation needs node; not asserted)
    let check = client.call_tool("check", serde_json::json!({}));
    assert_eq!(check["result"]["structuredContent"]["command"], "check", "check: {check}");

    // an operation failure is an isError result, not a protocol error
    let bad = client.call_tool(
        "op",
        serde_json::json!({ "json": "{\"op\":\"set_car_data\",\"car\":999,\"field\":\"price\",\"value\":1}" }),
    );
    assert_eq!(bad["result"]["isError"], true, "failing op isError: {bad}");

    let _ = std::fs::remove_dir_all(&dir);
}
