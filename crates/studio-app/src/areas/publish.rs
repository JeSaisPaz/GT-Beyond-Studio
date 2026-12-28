//! Publish: what the Workshop will show of the mod, what is still missing, and sending it there with the launcher's
//! client (`workshop-client`). The Workshop's approval decides when others see it.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use gtcore::job::Job;
use gtcore::manifest::is_release_version;
use gtcore::Manifest;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use studio_core::{files, Change, Problem};
use studio_media::{Fit, Limits, PictureOptions, Readers};
use workshop_client::publish::{self, Refusal, Sent, Session, Submission, E_SIGN_IN};

use crate::{build, value, Answer, Studio};

/// The mod's picture in the Workshop and the launcher.
const ICON: &str = "icon.png";
const ICON_SIDE: u32 = 256;
/// The Workshop keeps no larger picture.
const ICON_BYTES: usize = 1 << 20;
/// `source` of `mod.toml` is the one text the Workshop shows about where a mod is from; the licence is its end.
const LICENCE: &str = "Licence: ";
const BEFORE_LICENCE: &str = " · Licence: ";
const SESSION: &str = "workshop-session.json";

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// What the Workshop will show of the mod (name, description, picture, version, where it is from, licence) and who
    /// is signed in. Asks no server.
    PublishInfo,
    /// Build the mod and list everything that is missing or wrong before it can be sent, and what players are told it
    /// changes.
    PublishCheck,
    /// Say where the models and pictures of the mod come from, and its licence. An absent one stays, "" takes it out.
    SetOrigin { from: Option<String>, license: Option<String> },
    /// Give the mod the picture the Workshop shows, from any picture file on this PC. It is cut to a square.
    SetPicture { source: PathBuf },
    /// Send the mod to the Workshop: check it, sign in with GitHub in the browser if needed, upload. Others see a new
    /// mod once the Workshop's owner has approved it.
    Publish,
    /// What publishing is doing right now.
    PublishProgress,
    /// Stop the sign-in or the upload.
    PublishCancel,
    /// The versions of this mod that were sent, and what became of each.
    PublishState,
    /// Sign in to the Workshop with GitHub in the browser; the call waits until that is done.
    WorkshopSignIn,
    /// Forget the sign-in to the Workshop.
    WorkshopSignOut,
}

pub fn run(studio: &Studio, command: Do) -> Answer {
    let server = server();
    match command {
        Do::PublishInfo => info(studio, &server),
        Do::PublishCheck => {
            let project = studio.project()?;
            let (mut missing, changes) = missing(studio, &project, &build::hold(&project)?)?;
            // What the Workshop will say no to; without a connection, sending tells.
            if let (Some(session), Ok(manifest)) = (kept(&studio.folder, &server), manifest(&project)) {
                missing.extend(obstacles(&server, &session, &manifest, &Job::default()).ok().flatten().into_iter().flatten());
            }
            let ready = missing.iter().all(Problem::is_warning);
            Ok(json!({ "ready": ready, "missing": missing, "changes": changes }))
        }
        Do::SetOrigin { from, license } => {
            let old = manifest(&studio.project()?)?.source.unwrap_or_default();
            let (old_from, old_license) = split_origin(&old);
            let text = join_origin(from.as_deref().unwrap_or(old_from), license.as_deref().unwrap_or(old_license));
            let new = if text.is_empty() { Value::Null } else { Value::String(text) };
            let key = vec![studio_core::set::Key::Name("source".into())];
            super::project::run(studio, super::project::Do::Set { file: "mod.toml".into(), key, value: new })
        }
        Do::SetPicture { source } => {
            let options = PictureOptions { width: ICON_SIDE, height: ICON_SIDE, replacement: false, fit: Fit::Crop };
            let made = super::media::readers()
                .picture(&files::read_outside(&source)?, &options, Limits::default())
                .map_err(|e| Problem::new(&e.code, e.message))?;
            studio.commit("set_picture", ICON, vec![Change::put(ICON, made.png)])
        }
        Do::Publish => send(studio, &server),
        Do::PublishProgress => value(&*lock(&now(studio))),
        Do::PublishCancel => {
            lock(&now(studio)).cancel.store(true, Ordering::Relaxed);
            Ok(Value::Null)
        }
        Do::PublishState => state(studio, &server),
        Do::WorkshopSignIn => {
            let busy = begin(studio)?;
            let session = sign_in(&studio.folder, &server, &busy)?;
            Ok(json!({ "login": session.login }))
        }
        Do::WorkshopSignOut => {
            forget(&studio.folder)?;
            Ok(Value::Null)
        }
    }
}

/// The Workshop's server; `GT_WORKSHOP_URL` names another one, for tests.
fn server() -> String {
    std::env::var("GT_WORKSHOP_URL").ok().filter(|url| !url.is_empty()).unwrap_or_else(|| workshop_client::DEFAULT_SERVER.into())
}

fn manifest(project: &Path) -> Result<Manifest, Problem> {
    let text = files::read_text(project, "mod.toml")?;
    Manifest::parse_str(&text).map_err(|e| Problem::from(e).at("mod.toml"))
}

fn info(studio: &Studio, server: &str) -> Answer {
    let project = studio.project()?;
    let manifest = manifest(&project)?;
    let (from, license) = split_origin(manifest.source.as_deref().unwrap_or_default());
    Ok(json!({
        "server": server,
        "login": kept(&studio.folder, server).map(|session| session.login),
        "id": manifest.id,
        "name": manifest.name,
        "version": manifest.version,
        "author": manifest.author,
        "description": manifest.description.as_deref().unwrap_or_default(),
        "from": from,
        "license": license,
        "picture": files::read_if(&project, ICON)?.is_some(),
    }))
}

fn split_origin(source: &str) -> (&str, &str) {
    match source.strip_prefix(LICENCE) {
        Some(license) => ("", license),
        None => source.rsplit_once(BEFORE_LICENCE).unwrap_or((source, "")),
    }
}

fn join_origin(from: &str, license: &str) -> String {
    match (from.trim(), license.trim()) {
        (from, "") => from.to_string(),
        ("", license) => format!("{LICENCE}{license}"),
        (from, license) => format!("{from}{BEFORE_LICENCE}{license}"),
    }
}

/// Everything missing or wrong, and, when the mod could be built, what it changes for players.
fn missing(studio: &Studio, project: &Path, held: &files::Lock) -> Result<(Vec<Problem>, Option<Vec<String>>), Vec<Problem>> {
    let manifest = manifest(project)?;
    let mut found = Vec::new();
    let at = |problem: Problem, key: &str| problem.at("mod.toml").key(key);
    if !is_release_version(&manifest.version) {
        let text = format!("The version \"{}\" cannot be published. Write it like 1.0.0.", manifest.version);
        found.push(at(Problem::new("E_BAD_VERSION", text), "version"));
    }
    let brings = files::list(project)?.iter().any(|entry| {
        let file = entry.file.to_ascii_lowercase();
        (file.starts_with("cars/") && file.ends_with("/car.toml")) || file.starts_with("pictures/replace/") || file.ends_with(".gtcar")
    });
    if brings && split_origin(manifest.source.as_deref().unwrap_or_default()).0.trim().is_empty() {
        let text = "Say where the car models and pictures of the mod come from.";
        found.push(at(Problem::new("E_NO_ORIGIN", text), "source"));
    }
    if manifest.description.as_deref().is_none_or(|d| d.trim().is_empty()) {
        let text = "Players see no description: say on the page Publish in a few words what the mod does (`set` with the key description).";
        found.push(at(Problem::new("E_NO_DESCRIPTION", text).warning(), "description"));
    }
    match files::read_if(project, ICON)? {
        None => found.push(Problem::new("E_NO_PICTURE", "Players see no picture of the mod. Choose one on the page Publish (`set_picture`).").at(ICON).warning()),
        Some(picture) if picture.len() > ICON_BYTES || !picture.starts_with(b"\x89PNG") => {
            let text = "The Workshop takes a PNG picture up to 1 MB. Choose the picture again (`set_picture`).";
            found.push(Problem::new("E_BAD_PICTURE", text).at(ICON).warning());
        }
        Some(_) => {}
    }

    let (built, changes) = match build::build(studio, project, held) {
        Err(problems) => (Err(problems), None),
        // The check packs the built mod and scans it as the Workshop's server does.
        Ok(_) => (build::check(studio, project, held), Some(gtcore::areas::of_dir(&build::folder(project)))),
    };
    let built = match built {
        Ok(answer) => serde_json::from_value(answer["problems"].clone()).unwrap_or_default(),
        Err(problems) => problems,
    };
    // Said above already, and in words for people.
    let said = |p: &Problem| {
        let origin = found.iter().any(|f| f.code == "E_NO_ORIGIN") && p.message.starts_with("say in mod.toml where ");
        let version = found.iter().any(|f| f.code == "E_BAD_VERSION") && p.message.contains("cannot be published");
        origin || version
    };
    let more: Vec<Problem> = built.into_iter().filter(|p| !said(p)).collect();
    found.extend(more);
    found.sort_by_key(Problem::is_warning);
    Ok((found, changes))
}

/// What publishing does, for the window to show and to stop. `phase` is empty when nothing is under way.
#[derive(Default, Serialize)]
struct Now {
    phase: &'static str,
    /// Bytes of the upload, told between its parts.
    sent: u64,
    total: u64,
    /// Where to sign in, should no browser have opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<String>,
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Publishing(Arc<Mutex<Now>>);

fn now(studio: &Studio) -> Arc<Mutex<Now>> {
    studio.keep(|publishing: &mut Publishing| publishing.0.clone())
}

fn lock(now: &Mutex<Now>) -> MutexGuard<'_, Now> {
    now.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One sign-in or upload at a time; over when dropped.
struct Busy(Arc<Mutex<Now>>);

impl Busy {
    fn phase(&self, phase: &'static str) {
        let mut now = lock(&self.0);
        now.phase = phase;
        now.address = None;
    }

    fn job(&self) -> Job {
        let shared = self.0.clone();
        Job::with_cancel(lock(&self.0).cancel.clone(), move |sent, total| {
            eprintln!("sent {} of {} MB", sent >> 20, total >> 20);
            let mut now = lock(&shared);
            (now.sent, now.total) = (sent, total);
        })
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        *lock(&self.0) = Now::default();
    }
}

fn begin(studio: &Studio) -> Result<Busy, Problem> {
    let shared = now(studio);
    let mut now = lock(&shared);
    if !now.phase.is_empty() {
        return Err(Problem::new("E_PUBLISH_BUSY", "The mod is being sent already."));
    }
    *now = Now { phase: "checking", ..Now::default() };
    drop(now);
    Ok(Busy(shared))
}

fn send(studio: &Studio, server: &str) -> Answer {
    let project = studio.project()?;
    let busy = begin(studio)?;
    let folder = build::folder(&project);
    let mut signed_in = false;
    loop {
        // What was checked is what goes out: no other build comes between. A sign-in takes as long as the player likes, so
        // nobody waits for it, and the check comes again after it.
        let held = build::hold(&project)?;
        let (found, _) = missing(studio, &project, &held)?;
        let errors: Vec<Problem> = found.into_iter().filter(|p| !p.is_warning()).collect();
        if !errors.is_empty() {
            return Err(errors);
        }
        let job = busy.job();
        job.check().map_err(Problem::from)?;
        if let Some(session) = kept(&studio.folder, server) {
            busy.phase("sending");
            let manifest = Manifest::load(&folder).map_err(Problem::from)?;
            if let Some(found) = obstacles(server, &session, &manifest, &job)? {
                if !found.is_empty() {
                    return Err(found);
                }
                return match publish::send(server, &session, &folder, &job).map_err(Problem::from)? {
                    Sent::Taken(published) => value(published),
                    Sent::Refused(refused) => Err(refusal(refused)),
                };
            }
            // The server has forgotten the sign-in.
            forget(&studio.folder)?;
        }
        drop(held);
        if signed_in {
            return Err(Problem::new(E_SIGN_IN, "The Workshop does not accept the sign-in.").into());
        }
        sign_in(&studio.folder, server, &busy)?;
        signed_in = true;
        busy.phase("checking");
    }
}

/// What the Workshop will say no to; `None` when the sign-in has ended.
fn obstacles(server: &str, session: &Session, manifest: &Manifest, job: &Job) -> Result<Option<Vec<Problem>>, Vec<Problem>> {
    let sent = match publish::submissions(server, session, job).map_err(Problem::from)? {
        Ok(sent) => sent,
        Err(refused) if refused.status == 401 => return Ok(None),
        Err(refused) => return Err(refusal(refused)),
    };
    let found = publish::obstacles(server, session, manifest, &sent, job).map_err(Problem::from)?;
    let place = |e: gtcore::CoreError| {
        let key = if e.code == publish::E_ID_TAKEN { "id" } else { "version" };
        Problem::from(e).at("mod.toml").key(key)
    };
    Ok(Some(found.into_iter().map(place).collect()))
}

fn refusal(refused: Refusal) -> Vec<Problem> {
    if refused.violations.is_empty() {
        let code = if refused.status == 401 { E_SIGN_IN } else { "E_REFUSED" };
        return vec![Problem::new(code, refused.reason())];
    }
    refused.violations.into_iter().map(|v| Problem::new(&v.code, v.message).at(v.path)).collect()
}

fn state(studio: &Studio, server: &str) -> Answer {
    let id = manifest(&studio.project()?)?.id;
    let nobody = || Ok(json!({ "login": null, "versions": [] }));
    let Some(session) = kept(&studio.folder, server) else { return nobody() };
    let sent: Vec<Submission> = match publish::submissions(server, &session, &Job::default()).map_err(Problem::from)? {
        Ok(sent) => sent.into_iter().filter(|s| s.id == id).collect(),
        Err(refused) if refused.status == 401 => {
            forget(&studio.folder)?;
            return nobody();
        }
        Err(refused) => return Err(refusal(refused)),
    };
    Ok(json!({ "login": session.login, "versions": sent }))
}

fn sign_in(folder: &Path, server: &str, busy: &Busy) -> Result<Session, Problem> {
    busy.phase("signing_in");
    let session = publish::sign_in(server, &busy.job(), |address| {
        lock(&busy.0).address = Some(address.to_string());
        eprintln!("Sign in with GitHub in your browser: {address}");
        crate::open_in_browser(address);
        Ok(())
    })?;
    keep(folder, server, &session)?;
    Ok(session)
}

/// The sign-in as it is written down, for one server.
#[derive(Deserialize)]
struct Kept {
    server: String,
    session: Session,
}

fn kept(folder: &Path, server: &str) -> Option<Session> {
    let kept: Kept = serde_json::from_slice(&fs::read(folder.join(SESSION)).ok()?).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let good = kept.server == server && (kept.session.expires_at == 0 || kept.session.expires_at > now);
    good.then_some(kept.session)
}

/// Its token gives the account's rights: only this user may read the file.
fn keep(folder: &Path, server: &str, session: &Session) -> Result<(), Problem> {
    let path = folder.join(SESSION);
    let fail = |e: std::io::Error| Problem::io(path.display(), e);
    fs::create_dir_all(folder).map_err(fail)?;
    forget(folder)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let text = json!({ "server": server, "session": session }).to_string();
    options.open(&path).and_then(|mut file| file.write_all(text.as_bytes())).map_err(fail)
}

fn forget(folder: &Path) -> Result<(), Problem> {
    let path = folder.join(SESSION);
    match fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Problem::io(path.display(), e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_licence_comes_back_out_of_the_text_the_workshop_shows() {
        for (from, license) in [("Model by Ann · 2024", "CC BY 4.0"), ("", "CC0"), ("Model by Ann", ""), ("", "")] {
            assert_eq!(split_origin(&join_origin(from, license)), (from, license));
        }
    }

    #[test]
    fn a_sign_in_is_used_only_for_its_server_and_until_it_ends() {
        let folder = std::env::temp_dir().join(format!("studio-session-{}", std::process::id()));
        let session = |ends: i64| -> Session {
            serde_json::from_value(json!({ "token": "secret", "login": "ann", "expires_at": ends })).unwrap()
        };
        keep(&folder, "https://one", &session(i64::MAX)).unwrap();
        assert_eq!(kept(&folder, "https://one").unwrap().login, "ann");
        assert!(kept(&folder, "https://two").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(folder.join(SESSION)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        keep(&folder, "https://one", &session(1)).unwrap();
        assert!(kept(&folder, "https://one").is_none());
        let _ = fs::remove_dir_all(&folder);
    }
}
