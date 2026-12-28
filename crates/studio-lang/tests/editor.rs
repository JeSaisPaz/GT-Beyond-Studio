use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use studio_lang::{Completions, LanguageClient, LanguagePaths};

const MAIN: &str = "scripts/main.ts";
const OTHER: &str = "scripts/other.ts";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn compiler() -> PathBuf {
    std::env::var_os("GTSTUDIO_TEST_GTTS").map(PathBuf::from).unwrap_or_else(|| {
        root().join("../GT-PC/tools/gtts")
    })
}

fn paths() -> LanguagePaths {
    LanguagePaths {
        node: Some(std::env::var_os("GTSTUDIO_TEST_NODE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("node"))),
        server: Some(root().join("tools/lang/server.mjs")),
        compiler: Some(compiler()),
        declarations: Some(root().join("tools/lang")),
    }
}

fn column(line: &str, needle: &str) -> usize {
    line.find(needle).unwrap() + 1
}

fn after(line: &str, needle: &str) -> usize {
    line.find(needle).unwrap() + needle.len() + 1
}

fn offset(text: &str, line: usize, column: usize) -> usize {
    text.split_inclusive('\n').take(line - 1).map(str::len).sum::<usize>() + column - 1
}

fn labels(result: &Completions) -> Vec<&str> {
    result.items.iter().map(|item| item.label.as_str()).collect()
}

#[test]
#[ignore = "requires the GTTS compiler checkout and its installed TypeScript package"]
fn sample_project_acceptance_and_warm_timings() {
    let dir = std::env::temp_dir().join(format!("studio-lang-editor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join(MAIN), "import { notify } from \"gtts:ui\";\nnotify(\"hello\");\n").unwrap();
    std::fs::write(dir.join(OTHER), "export const sharedValue = 1;\n").unwrap();
    std::fs::write(dir.join("mod.toml"), "permissions = []\n").unwrap();
    let mut client = LanguageClient::start(paths(), &dir).unwrap();
    let limit = Duration::from_secs(10);

    let import_completion = "import { not";
    let text = format!("{import_completion}\n");
    let completed = client.complete(MAIN, &text, (1, after(import_completion, "not")), limit).unwrap();
    assert!(labels(&completed).contains(&"notify"), "{completed:?}");

    let event_text = "import { on } from \"gtts:events\";\non(\"menu_open\", (event) => { event. });\n";
    let event_line = event_text.lines().nth(1).unwrap();
    let event = client.complete(MAIN, event_text, offset(event_text, 2, after(event_line, "event.")), limit).unwrap();
    for field in ["kind", "menuId", "language"] {
        assert!(labels(&event).contains(&field), "missing {field}: {event:?}");
    }

    let help_text = "import { notify } from \"gtts:ui\";\nnotify(\"hello\");\n";
    let help_line = help_text.lines().nth(1).unwrap();
    let hover = client.hover(MAIN, help_text, (2, column(help_line, "notify")), limit).unwrap().unwrap();
    assert!(hover.text.contains("notify"), "{hover:?}");
    let signature = client.signature(MAIN, help_text, offset(help_text, 2, after(help_line, "notify(")), limit).unwrap();
    assert!(!signature.items.is_empty(), "{signature:?}");
    let definition = client.definition(MAIN, help_text, (2, column(help_line, "notify")), limit).unwrap();
    assert!(definition.iter().any(|location| location.file == "types/gtts.d.ts"), "{definition:?}");

    let broken = "import { notify } from \"gtts:ui\";\nnotify(1);\nthrow new Error(\"no\");\n";
    let diagnostics = client.errors(MAIN, broken, limit).unwrap();
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.line == Some(2) && diagnostic.code.starts_with("TS")), "{diagnostics:?}");
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.line == Some(3) && diagnostic.code == "UNSUPPORTED_THROW"), "{diagnostics:?}");

    let other_text = "export const sharedValue = 1;\n";
    let main_text = "import { sharedValue } from \"./other\";\nexport const localValue = sharedValue;\n";
    client.update(OTHER, other_text, limit).unwrap();
    let main_line = main_text.lines().nth(1).unwrap();
    let edits = client.rename(MAIN, main_text, offset(main_text, 2, column(main_line, "sharedValue")), "renamedValue", limit).unwrap();
    for (file, original) in [(MAIN, main_text), (OTHER, other_text)] {
        let mut file_edits: Vec<_> = edits.iter().filter(|edit| edit.file == file).collect();
        assert!(!file_edits.is_empty(), "missing {file}: {edits:?}");
        file_edits.sort_by_key(|edit| std::cmp::Reverse(edit.start));
        let mut changed = original.to_string();
        for edit in file_edits {
            assert!(!edit.file.starts_with('/') && !edit.file.contains(".."));
            changed.replace_range(edit.start..edit.end, &edit.text);
        }
        assert!(changed.contains("renamedValue"), "{changed}");
    }

    let mut lines = vec!["import { notify } from \"gtts:ui\";".to_string()];
    lines.extend((0..496).map(|index| format!("const value{index} = {index};")));
    lines.extend(["notify(\"warm\");", "notify(\"x\");", "notify(\"y\");"].map(str::to_string));
    assert_eq!(lines.len(), 500);
    let large = lines.join("\n") + "\n";
    let last = lines.last().unwrap();
    let mut measurements = Vec::new();
    macro_rules! measure {
        ($name:literal, $call:expr) => {{
            $call.unwrap();
            let mut worst: f64 = 0.0;
            for _ in 0..3 {
                let start = Instant::now();
                $call.unwrap();
                let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                worst = worst.max(elapsed);
                assert!(elapsed < 150.0, "{} took {elapsed:.1} ms", $name);
            }
            measurements.push(format!("{}={worst:.1} ms", $name));
        }};
    }
    measure!("completion", client.complete(MAIN, &large, (500, after(last, "notify")), limit));
    measure!("hover", client.hover(MAIN, &large, offset(&large, 500, column(last, "notify")), limit));
    measure!("signature", client.signature(MAIN, &large, (500, after(last, "notify(")), limit));
    measure!("definition", client.definition(MAIN, &large, offset(&large, 500, column(last, "notify")), limit));
    measure!("errors", client.errors(MAIN, &large, limit));
    measure!("rename", client.rename(MAIN, &large, (2, column(&lines[1], "value0")), "renamedValue", limit));
    println!("warm 500-line request times (worst of 3): {}", measurements.join(", "));

    #[cfg(unix)]
    {
        let old_pid = client.pid();
        assert!(Command::new("kill").args(["-9", &old_pid.to_string()]).status().unwrap().success());
        let restarted = client.complete(MAIN, &large, (500, after(last, "notify")), limit).unwrap();
        assert!(labels(&restarted).contains(&"notify"), "{restarted:?}");
        assert_ne!(client.pid(), old_pid);
        println!("killed Node {old_pid}; replacement {} answered completion", client.pid());
    }

    let _ = std::fs::remove_dir_all(dir);
}
