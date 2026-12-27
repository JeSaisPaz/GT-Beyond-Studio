//! Compiles the screen (`ui/`, TypeScript through `tsc` alone, as the launcher) into `ui/dist`,
//! which the window embeds, then runs Tauri's own build step.
//! Run `npm ci` in `apps/studio-window/ui` first; Linux needs libwebkit2gtk-4.1-dev.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

fn main() {
    for input in ["ui/src", "ui/tsconfig.json", "ui/index.html", "ui/style.css"] {
        println!("cargo::rerun-if-changed={input}");
    }
    build_ui().unwrap_or_else(|error| panic!("building apps/studio-window/ui: {error}"));
    tauri_build::build();
}

fn build_ui() -> io::Result<()> {
    let tsc = Path::new("ui/node_modules/typescript/bin/tsc");
    if !tsc.is_file() {
        return Err(io::Error::other("no TypeScript compiler; run `npm ci` in apps/studio-window/ui"));
    }
    let dist = Path::new("ui/dist");
    if dist.exists() {
        fs::remove_dir_all(dist)?;
    }
    let status = Command::new("node").arg(tsc).args(["-p", "ui/tsconfig.json"]).status()?;
    if !status.success() {
        return Err(io::Error::other(format!("tsc failed ({status})")));
    }
    for file in ["index.html", "style.css"] {
        fs::copy(Path::new("ui").join(file), dist.join(file))?;
    }
    Ok(())
}
