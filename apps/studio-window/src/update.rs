//! Studio self-update: look only when the window asks, install only on `update_install`.
//! A released AppImage or NSIS install is replaced solely by the update signed for its version.

use std::env;
use std::future::poll_fn;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use serde_json::{json, Value};
use studio_app::Studio;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri::async_runtime::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

const LOOK: Duration = Duration::from_secs(20);
const IDLE: Duration = Duration::from_secs(30);
const FEED: &str = "GTSTUDIO_UPDATE_FEED";

fn error(code: &str, message: impl Into<String>) -> Value {
    json!({"code": code, "message": message.into()})
}

fn studio(app: &AppHandle) -> Arc<Studio> {
    app.state::<Arc<Studio>>().inner().clone()
}

fn busy_error() -> Value {
    error("E_UPDATE_BUSY", "wait for the current build or game to finish")
}

static SELF_UPDATE: LazyLock<Mutex<Option<Option<Update>>>> = LazyLock::new(|| Mutex::new(None));

struct Started {
    released: bool,
    exe: PathBuf,
    no_update: Option<OsString>,
    appimage: Option<OsString>,
    appdir: Option<OsString>,
}

impl Started {
    fn now() -> Self {
        Self {
            released: !cfg!(debug_assertions) && matches!(bundle_type(), Some(BundleType::AppImage | BundleType::Nsis)),
            exe: env::current_exe().unwrap_or_default(),
            no_update: env::var_os("GTSTUDIO_NO_UPDATE"),
            appimage: env::var_os("APPIMAGE"),
            appdir: env::var_os("APPDIR"),
        }
    }

    fn replaceable(&self) -> Option<PathBuf> {
        if !self.released || self.no_update.as_ref().is_some_and(|value| !value.is_empty()) {
            return None;
        }
        self.own_file()
    }

    #[cfg(not(windows))]
    fn own_file(&self) -> Option<PathBuf> {
        let inside = fs::canonicalize(self.appdir.as_ref()?).ok()?;
        fs::canonicalize(&self.exe).ok().filter(|exe| exe.starts_with(inside))?;
        fs::canonicalize(self.appimage.as_ref()?).ok().filter(|file| file.is_file())
    }

    #[cfg(windows)]
    fn own_file(&self) -> Option<PathBuf> {
        let exe = fs::canonicalize(&self.exe).ok()?;
        let installed = fs::canonicalize(installed_folder()?).ok()?;
        (exe.parent() == Some(&installed)).then_some(exe)
    }
}

#[cfg(windows)]
fn installed_folder() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::w;

    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: the buffer is as long as said, and both names are constants that end in 0.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\GT Beyond Studio"),
            w!("UninstallString"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let length = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    let quoted = OsString::from_wide(&text[..length]).into_string().ok()?;
    Path::new(quoted.trim_matches('"')).parent().map(Path::to_path_buf)
}

async fn look(app: &AppHandle, feed: Option<String>) -> Option<Update> {
    let found = async {
        let mut updater = app.updater_builder().timeout(LOOK)
            .configure_client(|client| client.connect_timeout(LOOK).read_timeout(IDLE));
        if let Some(feed) = feed {
            updater = updater.endpoints(vec![feed.parse()?])?;
        }
        updater.build()?.check().await
    };
    found.await.unwrap_or_else(|e: Error| {
        eprintln!("gt-studio: could not look for a newer version: {e}");
        None
    })
}

/// `null` when there is no newer signed release (also for development builds and `GTSTUDIO_NO_UPDATE`).
/// Otherwise `{version, notes}`. This only looks; it never downloads or installs.
#[tauri::command]
pub async fn update_look(app: AppHandle) -> Option<Value> {
    Started::now().replaceable()?;
    let mut found = SELF_UPDATE.lock().await;
    if found.is_none() {
        *found = Some(look(&app, env::var(FEED).ok()).await);
    }
    found.as_ref()?.as_ref().map(|update| json!({"version": update.version, "notes": update.body}))
}

/// Download and install the update returned by `update_look`, then restart. Emits `update-progress`
/// with `{done, total}` (`total` is null when the server did not give one). Errors are `{code, message}`.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), Value> {
    let program = Started::now().replaceable()
        .ok_or_else(|| error("E_UPDATE_IO", "this copy of the Studio cannot be updated"))?;
    let studio = studio(&app);
    let _paused = studio.pause(Duration::from_secs(3)).ok_or_else(busy_error)?;
    let found = SELF_UPDATE.lock().await.clone().flatten();
    let update = found.ok_or_else(|| error("E_UPDATE_IO", "there is no update; check again first"))?;
    let bytes = download(&app, &update).await?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || install(&handle, &update, &program, &bytes))
        .await
        .map_err(|e| error("E_UPDATE_IO", e.to_string()))??;
    app.restart()
}

async fn download(app: &AppHandle, update: &Update) -> Result<Vec<u8>, Value> {
    let mut done = 0;
    let arrived = |length: usize, total: Option<u64>| {
        done += length as u64;
        let _ = app.emit("update-progress", json!({"done": done, "total": total}));
    };
    let mut download = pin!(update.download(arrived, || {}));
    poll_fn(|cx| download.as_mut().poll(cx).map_err(problem)).await
}

#[cfg(not(windows))]
fn install(_: &AppHandle, _: &Update, program: &Path, bytes: &[u8]) -> Result<(), Value> {
    replace(program, bytes)
}

#[cfg(windows)]
fn install(app: &AppHandle, update: &Update, _: &Path, bytes: &[u8]) -> Result<(), Value> {
    update.install(bytes).map_err(|e| {
        for window in app.webview_windows().values() {
            let _ = window.show();
        }
        problem(e)
    })
}

#[cfg(not(windows))]
fn replace(program: &Path, new: &[u8]) -> Result<(), Value> {
    if !new.starts_with(b"\x7fELF") {
        return Err(error("E_UPDATE_SIGNATURE", "the update is not an AppImage"));
    }
    let mut name = program.as_os_str().to_owned();
    name.push(".part");
    let part = PathBuf::from(name);
    let write = || -> io::Result<()> {
        let mut file = File::create(&part)?;
        file.write_all(new)?;
        file.set_permissions(fs::metadata(program)?.permissions())?;
        file.sync_all()?;
        fs::rename(&part, program)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&part);
        error("E_UPDATE_IO", format!("{}: {e}", program.display()))
    })?;
    if let Some(parent) = program.parent() {
        let _ = File::open(parent).and_then(|directory| directory.sync_all());
    }
    Ok(())
}

fn problem(failure: Error) -> Value {
    use std::io::ErrorKind;
    let code = match &failure {
        Error::Reqwest(_) | Error::Network(_) => "E_UPDATE_DOWNLOAD",
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion
        | Error::InvalidUpdaterFormat => "E_UPDATE_SIGNATURE",
        Error::Io(e) if e.kind() == ErrorKind::StorageFull => "E_UPDATE_SPACE",
        _ => "E_UPDATE_IO",
    };
    error(code, failure.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn a_bad_appimage_leaves_the_old_file() {
        let folder = env::temp_dir().join(format!("gt-studio-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("GT Beyond Studio.AppImage");
        fs::write(&program, b"old").unwrap();
        assert_eq!(replace(&program, b"bad").unwrap_err()["code"], "E_UPDATE_SIGNATURE");
        assert_eq!(fs::read(&program).unwrap(), b"old");
        assert!(!program.with_extension("AppImage.part").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn a_whole_appimage_replaces_the_old_file() {
        let folder = env::temp_dir().join(format!("gt-studio-update-good-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("GT Beyond Studio.AppImage");
        fs::write(&program, b"old").unwrap();
        replace(&program, b"\x7fELFnew").unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"\x7fELFnew");
        assert!(!program.with_extension("AppImage.part").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
