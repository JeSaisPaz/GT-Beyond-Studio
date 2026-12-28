//! What the Studio needs beside its own program: the declarations of `gtts:*`, the script compiler, TypeScript, the
//! language server and Node. An installed Studio has all of it in one folder, `kit/`:
//!
//! ```text
//! kit/api/  kit/tools/gtts/  kit/tools/adhoc/  kit/tools/lang/  kit/node_modules/typescript/  kit/node/
//! ```
//!
//! A developer has none: then `gtmod` uses the checkout it was built from, and node comes from the PATH.

use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static KIT: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Finds the kit and tells `gtmod` about it. Call it first thing in `main`, before any thread.
pub fn init() {
    let kit = KIT.get_or_init(find);
    let Some(kit) = kit else { return };
    let node = kit.join("node").join(if cfg!(windows) { "node.exe" } else { "bin/node" });
    // SAFETY: `main` calls this before it starts a thread.
    unsafe {
        env::set_var("GT_REPO_ROOT", kit);
        env::set_var("NODE_PATH", kit.join("node_modules"));
        if node.is_file() {
            env::set_var("GT_NODE", node);
        }
    }
}

/// The kit's folder; `None` in a developer's build without one.
pub fn folder() -> Option<&'static Path> {
    KIT.get().and_then(|kit| kit.as_deref())
}

/// The folder with `api/` and `tools/gtts/`: the kit, or the checkout `gtmod` was built from.
pub fn root() -> PathBuf {
    gtmod::paths::repo_root()
}

pub fn node() -> PathBuf {
    gtmod::paths::node_binary().into()
}

fn find() -> Option<PathBuf> {
    let given = env::var_os("GT_STUDIO_KIT").map(PathBuf::from);
    let program = env::current_exe().ok().and_then(|exe| exe.canonicalize().ok());
    let beside = program.as_deref().and_then(Path::parent);
    given
        .into_iter()
        .chain(beside.map(|dir| dir.join("kit")))
        .chain(beside.and_then(Path::parent).map(|dir| dir.join("lib/gt-beyond-studio/kit")))
        .find(|kit| kit.join("tools/gtts/gtts.mjs").is_file())
        .map(plain)
}

/// Without the `\\?\` that Windows puts before a canonical path: Node does not take it.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(short) if !short.starts_with("UNC") => short.into(),
        _ => path,
    }
}
