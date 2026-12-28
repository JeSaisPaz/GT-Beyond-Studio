//! `gtstudio`: every command of the Studio for people and scripts, and `gtstudio mcp` for AI assistants.
//! The answer is one JSON object on stdout; exit code 0 ok, 1 the command found a problem, 2 wrong use.

mod mcp;

use std::io::Write;
use std::path::PathBuf;
use std::process::exit;
use std::time::Duration;

use serde_json::{json, Map, Value};
use studio_app::{Command, Studio};
use studio_core::{Problem, E_USAGE};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = studio_app::start(&args) {
        exit(code);
    }
    let (reply, code) = run(Studio::new(None), args);
    if let Some(reply) = reply {
        // The other side may have hung up.
        let _ = writeln!(std::io::stdout(), "{reply}");
    }
    exit(code)
}

fn run(studio: Studio, mut args: Vec<String>) -> (Option<Value>, i32) {
    let mut project = PathBuf::from(".");
    if let Some(at) = args.iter().position(|a| a == "--project") {
        if at + 1 == args.len() {
            return wrong("--project needs a folder.");
        }
        project = args.remove(at + 1).into();
        args.remove(at);
    }
    // Commands that need no project work without one; the others say that none is open.
    let opened = studio.use_project(&project);

    let mut args = args.into_iter();
    let Some(name) = args.next().map(|name| name.replace('-', "_")) else {
        eprint!("{}", help(&studio, None));
        return (None, 2);
    };
    match name.as_str() {
        "help" | "__help" => {
            print!("{}", help(&studio, args.next().as_deref()));
            return (None, 0);
        }
        "mcp" => {
            let done = mcp::serve(studio);
            return (None, done.map_or_else(|e| { eprintln!("gtstudio mcp: {e}"); 2 }, |()| 0));
        }
        _ => {}
    }
    let Some(command) = studio.commands().find(|c| c.name == name) else {
        return wrong(&format!("There is no command \"{name}\". `gtstudio help` lists them all."));
    };
    let fields = match fields(command, args.collect()) {
        Ok(fields) => fields,
        Err(text) => return wrong(&text),
    };
    let mut reply = studio.reply(&name, fields);
    if reply["problems"][0]["code"] == "E_NO_PROJECT" {
        if let Err(problem) = opened {
            reply["problems"] = json!([problem]);
        }
    }
    // A picture is for the assistant's connection; here it is a file.
    if let Some(value) = reply["value"].as_object_mut() {
        value.remove("data");
    }
    if name == "start_game" && reply["ok"] == true {
        let status = follow(&studio);
        if status != 0 {
            let text = format!("The game ended with an error ({status}).");
            reply = json!({ "ok": false, "command": name, "problems": [Problem::new("E_GAME_ENDED", text)] });
        }
    }
    let code = match (&reply["ok"], reply["problems"][0]["code"].as_str()) {
        (Value::Bool(true), _) => 0,
        (_, Some(E_USAGE)) => 2,
        _ => 1,
    };
    (Some(reply), code)
}

/// The game ends with this program, so the command stays until the player closes it; its log goes to stderr.
fn follow(studio: &Studio) -> Value {
    let mut from = json!(0);
    loop {
        let Ok(state) = studio.call("game_state", json!({ "from": from })) else { return Value::Null };
        for line in state["lines"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            eprintln!("{line}");
        }
        if state["running"] != true {
            return state["status"].clone();
        }
        from = state["next"].clone();
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `--name value` for each field, or all of them as one JSON object.
fn fields(command: &Command, args: Vec<String>) -> Result<Value, String> {
    if let [one] = &args[..] {
        if one.starts_with('{') {
            return serde_json::from_str(one).map_err(|e| format!("The fields are not JSON: {e}"));
        }
    }
    let known = command.fields.get("properties").and_then(Value::as_object);
    let mut fields = Map::new();
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        let Some(name) = name.strip_prefix("--").map(|n| n.replace('-', "_")) else {
            return Err(format!("\"{name}\" is no field; write --name value. `gtstudio help {}` lists them.", command.name));
        };
        let value = args.next().ok_or_else(|| format!("--{name} needs a value."))?;
        // Text stays as it is; everything else is JSON.
        let is_text = known.and_then(|k| k.get(&name)).is_some_and(|field| {
            field["type"] == "string" || field["type"].as_array().is_some_and(|types| types.iter().any(|t| t == "string"))
        });
        let value = if is_text { Value::String(value) } else { serde_json::from_str(&value).unwrap_or(Value::String(value)) };
        fields.insert(name, value);
    }
    Ok(Value::Object(fields))
}

fn wrong(text: &str) -> (Option<Value>, i32) {
    (Some(json!({ "ok": false, "command": "gtstudio", "problems": [Problem::new(E_USAGE, text)] })), 2)
}

fn help(studio: &Studio, only: Option<&str>) -> String {
    let mut text = String::from(
        "gtstudio [--project FOLDER] <command> [--field value ...]   (or the fields as one JSON object)\n\
         gtstudio [--project FOLDER] mcp                             connection for AI assistants, over stdio\n",
    );
    let mut area = "";
    for command in studio.commands().filter(|c| only.is_none_or(|name| c.name == name.replace('-', "_"))) {
        if command.area != area {
            area = command.area;
            text += &format!("\n{area}\n");
        }
        text += &format!("  {:<18} {}\n", command.name, command.about);
        let required = command.fields.get("required").and_then(Value::as_array);
        for (name, field) in command.fields.get("properties").and_then(Value::as_object).into_iter().flatten() {
            let needed = required.is_some_and(|r| r.iter().any(|n| n == name));
            let about = field["description"].as_str().unwrap_or_default().replace('\n', " ");
            text += format!("  {:<18}   --{name}{} {about}", "", if needed { "" } else { " (optional)" }).trim_end();
            text += "\n";
        }
    }
    text
}
