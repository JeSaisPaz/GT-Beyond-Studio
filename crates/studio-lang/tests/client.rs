use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::json;
use studio_lang::{prepare_editor_files, LanguageClient, LanguageError, LanguagePaths};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn paths() -> LanguagePaths {
    LanguagePaths {
        node: Some(std::env::var_os("GTSTUDIO_TEST_NODE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("node"))),
        server: Some(root().join("crates/studio-lang/tests/fixtures/fake_server.mjs")),
        compiler: Some(root().join("tools/lang")),
        declarations: Some(root().join("tools/lang")),
    }
}

fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("studio-lang-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    dir
}

fn request(client: &mut LanguageClient, method: &str, params: serde_json::Value) -> serde_json::Value {
    client.request(method, params, Duration::from_secs(2)).unwrap()
}

#[test]
fn client_is_send_for_the_window_mutex() {
    fn assert_send<T: Send>() {}
    assert_send::<LanguageClient>();
}

#[test]
fn request_timeout_does_not_poison_the_next_request() {
    let dir = project("timeout");
    let mut client = LanguageClient::start(paths(), &dir).unwrap();
    let error = client.request("slow", json!({}), Duration::from_millis(20)).unwrap_err();
    assert!(matches!(error, LanguageError::Timeout), "{error}");
    assert_eq!(client.pid(), 0, "a timed-out process must be stopped");
    assert_eq!(request(&mut client, "echo", json!({"after": "timeout"})), json!({"after": "timeout"}));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn killed_node_is_restarted_and_unsaved_text_is_replayed() {
    let dir = project("restart");
    let mut client = LanguageClient::start(paths(), &dir).unwrap();
    client.update("scripts/main.ts", "const unsaved = 42;\n", Duration::from_secs(2)).unwrap();
    let old_pid = client.pid();
    let status = Command::new("kill").args(["-9", &old_pid.to_string()]).status().unwrap();
    assert!(status.success());
    assert_eq!(request(&mut client, "lastUpdate", json!({}))["text"], "const unsaved = 42;\n");
    assert_eq!(request(&mut client, "lastUpdate", json!({}))["file"], "scripts/main.ts");
    assert_ne!(client.pid(), old_pid);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn prepare_editor_files_returns_edits_and_never_writes_or_overwrites() {
    let dir = project("prepare");
    let edits = prepare_editor_files(&dir).unwrap();
    assert_eq!(edits.len(), 3);
    assert!(!dir.join("tsconfig.json").exists());
    assert!(!dir.join("types").exists());
    let config = edits.iter().find(|edit| edit.file == "tsconfig.json").unwrap();
    assert_eq!((config.start, config.end), (0, 0));
    assert!(config.text.contains("\"noLib\": true"));
    assert!(edits.iter().any(|edit| edit.file == "types/gtts.d.ts" && edit.text.contains("declare module \"gtts:ui\"")));
    assert!(edits.iter().any(|edit| edit.file == "types/gtts-lib.d.ts"));
    assert!(prepare_editor_files(&dir).unwrap().len() == 3, "preparation remains read-only");

    std::fs::write(dir.join("tsconfig.json"), "{\"mine\":true}\n").unwrap();
    assert!(prepare_editor_files(&dir).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("tsconfig.json")).unwrap(), "{\"mine\":true}\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn null_id_error_is_returned_instead_of_waiting_for_the_deadline() {
    let dir = project("null-id");
    let mut client = LanguageClient::start(paths(), &dir).unwrap();
    let error = client.request("nullError", json!({}), Duration::from_millis(200)).unwrap_err();
    assert!(matches!(error, LanguageError::Remote { ref code, .. } if code == "NULL_ID"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn refused_update_is_not_kept_for_replay() {
    let dir = project("refused-update");
    let mut client = LanguageClient::start(paths(), &dir).unwrap();
    let error = client.update("scripts/refused.ts", "not accepted", Duration::from_secs(2)).unwrap_err();
    assert!(matches!(error, LanguageError::Remote { ref code, .. } if code == "INVALID_FILE"), "{error}");
    let old_pid = client.pid();
    assert!(Command::new("kill").args(["-9", &old_pid.to_string()]).status().unwrap().success());
    assert_eq!(request(&mut client, "echo", json!({"after": "restart"})), json!({"after": "restart"}));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn prepare_rejects_a_dangling_symlink() {
    use std::os::unix::fs::symlink;

    let dir = project("prepare-dangling");
    let outside = project("prepare-outside");
    let target = outside.join("missing-tsconfig.json");
    symlink(&target, dir.join("tsconfig.json")).unwrap();
    assert!(prepare_editor_files(&dir).is_err());
    assert!(!target.exists(), "preparation must not create the link target");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(outside);
}

#[cfg(unix)]
#[test]
fn prepare_rejects_a_symlinked_parent() {
    use std::os::unix::fs::symlink;

    let dir = project("prepare-parent");
    let outside = project("prepare-parent-outside");
    symlink(&outside, dir.join("types")).unwrap();
    assert!(prepare_editor_files(&dir).is_err());
    assert!(!outside.join("gtts.d.ts").exists());
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(outside);
}

#[cfg(unix)]
#[test]
fn prepare_rejects_a_fifo_without_blocking() {
    let dir = project("prepare-fifo");
    assert!(Command::new("mkfifo").arg(dir.join("tsconfig.json")).status().unwrap().success());
    let (sender, receiver) = std::sync::mpsc::channel();
    let worker_dir = dir.clone();
    let handle = std::thread::spawn(move || {
        let _ = sender.send(prepare_editor_files(&worker_dir).map(|_| ()));
    });
    match receiver.recv_timeout(Duration::from_millis(300)) {
        Ok(Err(_)) => {}
        other => panic!("FIFO was not rejected promptly: {other:?}"),
    }
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}
