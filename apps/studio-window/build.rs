//! Makes the page (`ui/`) that the window carries, then runs Tauri's own step. `npm ci` in `ui/` first.

use std::process::Command;

fn main() {
    for input in ["ui/src", "ui/fonts", "ui/icons", "ui/tools", "ui/index.html", "ui/tsconfig.json", "ui/package-lock.json"] {
        println!("cargo::rerun-if-changed={input}");
    }
    let done = Command::new("node").arg("ui/tools/build.mjs").status();
    if !done.as_ref().is_ok_and(|status| status.success()) {
        panic!("the page of the window was not made ({done:?}); run `npm ci` in apps/studio-window/ui");
    }
    tauri_build::build();
}
