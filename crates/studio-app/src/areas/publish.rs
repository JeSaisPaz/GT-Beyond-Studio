//! Publish: what the Workshop will show of the mod, what is still missing, and sending it there with the launcher's
//! client (`workshop-client`). The Workshop's approval decides when others see it. The mod's page on the Workshop
//! (`page.toml`, `page/*.png`) is no part of the package: it is sent beside it, or by itself.

use std::collections::BTreeSet;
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
use studio_core::set::{set, toml_problem, Key};
use studio_core::{files, history, Change, Problem};
use studio_media::{Fit, Limits, PictureOptions, Readers};
use workshop_client::publish::{self, Page, Refusal, Sent, Session, Submission, E_SIGN_IN};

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
/// The mod's page as the project keeps it, and the folder of its pictures.
const PAGE: &str = "page.toml";
const SHOTS: &str = "page/";
/// What the Workshop takes of a page.
const MOST_BIO: usize = 4000;
const MOST_VIDEOS: usize = 4;
const MOST_SHOTS: usize = 8;
const SHOT: (u32, u32) = (1920, 1080);
const SHOT_BYTES: usize = 2 << 20;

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
    /// Send the mod to the Workshop: check it, sign in on the Workshop's site in the browser if needed, upload, and send
    /// the mod's page if it has one. Others see a new mod once the Workshop's owner has approved it.
    Publish,
    /// Write the mod's page on the Workshop (page.toml): the bio (plain text with https links, up to 4000 characters),
    /// the accent colour (#rrggbb), up to 4 YouTube links and the GitHub repository (owner/name or its address; its
    /// README and releases show on the page once it holds a file gtbeyond.txt with the mod's id). An absent field stays,
    /// "" or [] takes it out.
    SetPage { bio: Option<String>, accent: Option<String>, videos: Option<Vec<String>>, repository: Option<String> },
    /// Put a picture of this PC on the mod's page, at most 8. It is kept as a PNG under page/, made small enough for
    /// the Workshop (1920 x 1080, 2 MB).
    AddShot { source: PathBuf },
    /// Take a picture off the mod's page; `index` counts from 0 in the order the page shows them.
    RemoveShot { index: usize },
    /// Send only the mod's page to the Workshop, for a mod that was sent before. The owner approves a page's first
    /// version; later changes are live at once.
    UpdatePage,
    /// What publishing is doing right now.
    PublishProgress,
    /// Stop the sign-in or the upload.
    PublishCancel,
    /// The versions of this mod that were sent, and what became of each.
    PublishState,
    /// Sign in to the Workshop in the browser; the call waits until that is done.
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
            let ready = !missing.iter().any(Problem::is_error);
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
        Do::SetPage { bio, accent, videos, repository } => set_page(studio, bio, accent, videos, repository),
        Do::AddShot { source } => add_shot(studio, &source),
        Do::RemoveShot { index } => remove_shot(studio, index),
        Do::UpdatePage => update_page(studio, &server),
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

/// Where an account links GitHub; `GT_SITE_URL` names another site, for tests.
fn account_page() -> String {
    let site = std::env::var("GT_SITE_URL").ok().filter(|url| !url.is_empty());
    site.map_or_else(|| publish::ACCOUNT_PAGE.into(), |site| format!("{site}/account"))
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
        // Null when it cannot be read: the window then changes nothing of it, and the check says why.
        "page": match page_text(&project) {
            Ok(None) => Some(PageFile::default()),
            Ok(Some(text)) => toml_edit::de::from_str(&text).ok(),
            Err(_) => None,
        },
    }))
}

/// `page.toml`.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct PageFile {
    bio: String,
    accent: Option<String>,
    videos: Vec<String>,
    repository: Option<String>,
    /// Files of the project, in the order the page shows them.
    shots: Vec<String>,
}

/// What of a page the Workshop would refuse: the key and why.
fn wrong_in(page: &PageFile) -> Vec<(&'static str, String)> {
    let mut wrong = Vec::new();
    // Control characters, and those that turn the direction of the text around them.
    let odd = |c: char| {
        !matches!(c, '\n' | '\r' | '\t')
            && (c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    };
    if page.bio.chars().count() > MOST_BIO || page.bio.contains(odd) {
        wrong.push(("bio", format!("The bio has more than {MOST_BIO} characters, or a control or direction character.")));
    }
    let colour = |text: &str| text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if page.accent.as_deref().is_some_and(|accent| !colour(accent)) {
        wrong.push(("accent", "Write the accent colour like #c8322a.".into()));
    }
    if page.videos.len() > MOST_VIDEOS {
        wrong.push(("videos", format!("A page shows at most {MOST_VIDEOS} videos.")));
    }
    if let Some(other) = page.videos.iter().find(|link| !youtube(link)) {
        wrong.push(("videos", format!("\"{other}\" is not a YouTube link.")));
    }
    if page.repository.as_deref().is_some_and(|text| !repository(text)) {
        wrong.push(("repository", "Write the GitHub repository as owner/name or as its address.".into()));
    }
    if page.shots.len() > MOST_SHOTS {
        wrong.push(("shots", format!("A page shows at most {MOST_SHOTS} pictures.")));
    }
    let shot = |file: &str| in_shots(file).is_some_and(|name| name.ends_with(".png") && !name.contains(['/', '\\']));
    if let Some(other) = page.shots.iter().find(|file| !shot(file)) {
        wrong.push(("shots", format!("\"{other}\" is not a PNG in the folder page/.")));
    }
    wrong
}

/// The name of a file in the folder of the page's pictures. Windows does not tell upper from lower case.
fn in_shots(file: &str) -> Option<&str> {
    let (folder, name) = file.split_at_checked(SHOTS.len())?;
    folder.eq_ignore_ascii_case(SHOTS).then_some(name)
}

/// A link or address without its `https://`.
fn without_scheme(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text)
}

/// An address of a video on YouTube, or its id alone: the forms the Workshop takes (`repo-server`'s `pages.rs`).
fn youtube(link: &str) -> bool {
    let is_id = |id: &str| id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if is_id(link.trim()) {
        return true;
    }
    let Some((host, rest)) = without_scheme(link).split_once('/') else { return false };
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = path.trim_end_matches('/');
    let host = host.to_ascii_lowercase();
    let host = ["www.", "m.", "music."].iter().find_map(|sub| host.strip_prefix(sub)).unwrap_or(&host);
    let id = match (host, path.split_once('/')) {
        ("youtu.be", None) => Some(path),
        ("youtube.com", None) if path == "watch" => query.split('&').find_map(|pair| pair.strip_prefix("v=")),
        ("youtube.com" | "youtube-nocookie.com", Some(("embed" | "shorts" | "live" | "v", id))) => Some(id),
        _ => None,
    };
    id.is_some_and(is_id)
}

/// `owner/name`, or the repository's address on github.com.
fn repository(text: &str) -> bool {
    let text = without_scheme(text);
    let text = text.strip_prefix("www.").unwrap_or(text);
    let text = text.strip_prefix("github.com/").unwrap_or(text).trim_end_matches('/');
    let Some((owner, name)) = text.strip_suffix(".git").unwrap_or(text).split_once('/') else { return false };
    let word = |text: &str, most: usize, marks: &[u8]| {
        !text.is_empty() && text.len() <= most && text.bytes().all(|b| b.is_ascii_alphanumeric() || marks.contains(&b))
    };
    word(owner, 39, b"-_") && word(name, 100, b"-_.") && !matches!(name, "." | "..")
}

/// What is wrong with `page.toml`, for the check of the project's files.
pub fn check(file: &str, text: &str) -> Vec<Problem> {
    if file != PAGE {
        return Vec::new();
    }
    match toml_edit::de::from_str::<PageFile>(text) {
        Ok(page) => wrong_in(&page).into_iter().map(|(key, why)| Problem::new("E_PAGE", why).at(PAGE).key(key)).collect(),
        Err(e) => vec![toml_problem(PAGE, text, e.message(), e.span())],
    }
}

fn page_text(project: &Path) -> Result<Option<String>, Problem> {
    Ok(match files::read_if(project, PAGE)? {
        Some(_) => Some(files::read_text(project, PAGE)?),
        None => None,
    })
}

/// The project's page, when it has one.
fn read_page(project: &Path) -> Result<Option<PageFile>, Vec<Problem>> {
    let Some(text) = page_text(project)? else { return Ok(None) };
    let wrong = check(PAGE, &text);
    if !wrong.is_empty() {
        return Err(wrong);
    }
    Ok(Some(toml_edit::de::from_str(&text).map_err(|e| vec![toml_problem(PAGE, &text, e.message(), e.span())])?))
}

/// A picture of the page with its bytes, or why it cannot go to the Workshop.
fn read_shot(project: &Path, file: &str) -> Result<Vec<u8>, Problem> {
    let Some(png) = files::read_if(project, file)? else {
        let text = format!("The page's picture {file} is not there: take it off the page or put it back.");
        return Err(Problem::new("E_PAGE_SHOT", text).at(PAGE).key("shots"));
    };
    wrong_shot(file, &png).map_or(Ok(png), Err)
}

/// Why the Workshop would not take a picture of the page: one put into `page/` by hand. `add_shot` makes them fit.
fn wrong_shot(file: &str, png: &[u8]) -> Option<Problem> {
    let side = |at: usize| png.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let fits = png.len() <= SHOT_BYTES
        && png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        && side(16).is_some_and(|width| width <= SHOT.0)
        && side(20).is_some_and(|height| height <= SHOT.1);
    let text = format!(
        "The page's picture {file} is no PNG of at most 1920 x 1080 pixels and 2 MB: take it off the page and add it again \
         (`remove_shot`, `add_shot`)."
    );
    (!fits).then(|| Problem::new("E_BAD_SHOT", text).at(file).key("shots"))
}

/// The page as it goes to the Workshop, with the bytes of its pictures. Nothing is written while it is read.
fn page_to_send(project: &Path) -> Result<Option<(Page, Vec<Vec<u8>>)>, Vec<Problem>> {
    let _edit = history::edit(project)?;
    let Some(page) = read_page(project)? else { return Ok(None) };
    let shots = page
        .shots
        .iter()
        .map(|file| read_shot(project, file))
        .collect::<Result<Vec<_>, _>>()?;
    let PageFile { bio, accent, videos, repository, .. } = page;
    Ok(Some((Page { bio, accent, videos, repository, shots: Vec::new() }, shots)))
}

fn set_page(studio: &Studio, bio: Option<String>, accent: Option<String>, videos: Option<Vec<String>>, repository: Option<String>) -> Answer {
    let given = PageFile {
        bio: bio.as_deref().unwrap_or_default().replace("\r\n", "\n").trim().to_string(),
        accent: accent.as_deref().map(|a| a.trim().to_ascii_lowercase()).filter(|a| !a.is_empty()),
        videos: videos.iter().flatten().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).collect(),
        repository: repository.as_deref().map(|r| r.trim().to_string()).filter(|r| !r.is_empty()),
        shots: Vec::new(),
    };
    let wrong: Vec<Problem> = wrong_in(&given).into_iter().map(|(key, why)| Problem::new("E_PAGE", why).at(PAGE).key(key)).collect();
    if !wrong.is_empty() {
        return Err(wrong);
    }
    let old = page_text(&studio.project()?)?;
    let mut text = old.clone().unwrap_or_default();
    let written = |empty: bool, value: Value| if empty { Value::Null } else { value };
    let changes = [
        ("bio", bio.map(|_| written(given.bio.is_empty(), json!(given.bio)))),
        ("accent", accent.map(|_| json!(given.accent))),
        ("videos", videos.map(|_| written(given.videos.is_empty(), json!(given.videos)))),
        ("repository", repository.map(|_| json!(given.repository))),
    ];
    let mut about = Vec::new();
    for (key, value) in changes {
        let Some(value) = value else { continue };
        text = set(PAGE, &text, &[Key::Name(key.into())], &value)?;
        about.push(key);
    }
    // Taking something out of a page that is not there writes none.
    if old.is_none() && text.is_empty() {
        return Ok(json!({ "files": [] }));
    }
    studio.commit("set_page", &about.join(", "), vec![Change::put(PAGE, text)])
}

/// `page.toml` with these pictures.
fn with_shots(project: &Path, shots: &[String]) -> Result<Change, Problem> {
    let value = if shots.is_empty() { Value::Null } else { json!(shots) };
    let text = set(PAGE, &page_text(project)?.unwrap_or_default(), &[Key::Name("shots".into())], &value)?;
    Ok(Change::put(PAGE, text))
}

fn add_shot(studio: &Studio, source: &Path) -> Answer {
    let project = studio.project()?;
    let mut shots = read_page(&project)?.unwrap_or_default().shots;
    if shots.len() >= MOST_SHOTS {
        let text = format!("A page shows at most {MOST_SHOTS} pictures. Take one off first.");
        return Err(vec![Problem::new("E_PAGE", text).at(PAGE).key("shots")]);
    }
    let (name, bytes) = super::media::source(source)?;
    let options = PictureOptions { width: SHOT.0, height: SHOT.1, replacement: false, fit: Fit::Within };
    let made = super::media::readers()
        .picture(&bytes, &options, Limits::default())
        .map_err(|e| Problem::new(&e.code, e.message))?;
    // No picture that is there, listed or not, is written over.
    let taken: BTreeSet<String> = files::list(&project)?
        .iter()
        .map(|entry| entry.file.as_str())
        .chain(shots.iter().map(String::as_str))
        .filter_map(|file| in_shots(file)?.rsplit_once('.'))
        .map(|(stem, _)| stem.to_ascii_lowercase())
        .collect();
    let file = format!("{SHOTS}{}.png", super::media::free_name(&name, true, &taken));
    shots.push(file.clone());
    let changes = vec![Change::put(file.as_str(), made.png), with_shots(&project, &shots)?];
    studio.commit("add_shot", &file, changes)
}

fn remove_shot(studio: &Studio, index: usize) -> Answer {
    let project = studio.project()?;
    let mut shots = read_page(&project)?.unwrap_or_default().shots;
    if index >= shots.len() {
        return Err(vec![Problem::new(studio_core::E_VALUE, format!("The page has no picture {index}.")).at(PAGE).key("shots")]);
    }
    let file = shots.remove(index);
    let mut changes = vec![with_shots(&project, &shots)?];
    if !shots.contains(&file) {
        changes.push(Change::remove(file.as_str()));
    }
    studio.commit("remove_shot", &file, changes)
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

    // A page that cannot be read is among what the build says. A picture of it keeps the page back, not the mod.
    for shot in read_page(project).ok().flatten().unwrap_or_default().shots {
        found.extend(read_shot(project, &shot).err().map(Problem::warning));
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
    found.sort_by_key(|p| !p.is_error());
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
        let errors: Vec<Problem> = found.into_iter().filter(Problem::is_error).collect();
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
                // Read before the mod goes out. A page that cannot go does not hold the mod back.
                let page = page_to_send(&project);
                let published = match publish::send(server, &session, &folder, &job).map_err(Problem::from)? {
                    Sent::Taken(published) => published,
                    Sent::Refused(refused) => return Err(refusal(refused)),
                };
                let mut answer = value(&published)?;
                // The mod is there now, whatever becomes of its page.
                match page {
                    Ok(None) => {}
                    Ok(Some((page, shots))) => match publish::send_page(server, &session, &published.id, &page, &shots, &busy.job()) {
                        Ok(Ok(state)) => answer["page"] = state.into(),
                        Ok(Err(refused)) => answer["page_problem"] = refused.reason().into(),
                        Err(e) => answer["page_problem"] = e.message.into(),
                    },
                    Err(wrong) => answer["page_problem"] = wrong.into_iter().map(|p| p.message).collect::<Vec<_>>().join(" ").into(),
                }
                return Ok(answer);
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

fn update_page(studio: &Studio, server: &str) -> Answer {
    let project = studio.project()?;
    let none = || Problem::new("E_NO_PAGE", "This mod has no page yet: write a bio or add a picture first (`set_page`, `add_shot`).");
    // What is missing or wrong is said before a sign-in is asked for.
    if page_to_send(&project)?.is_none() {
        return Err(vec![none()]);
    }
    let busy = begin(studio)?;
    let mut signed_in = false;
    loop {
        let session = match kept(&studio.folder, server) {
            Some(session) => session,
            None => {
                signed_in = true;
                sign_in(&studio.folder, server, &busy)?
            }
        };
        busy.phase("sending");
        // Read only now: the author may have written on while he signed in.
        let (page, shots) = page_to_send(&project)?.ok_or_else(none)?;
        let id = manifest(&project)?.id;
        match publish::send_page(server, &session, &id, &page, &shots, &busy.job()).map_err(Problem::from)? {
            Ok(state) => return Ok(json!({ "page": state })),
            // The server has forgotten the sign-in.
            Err(refused) if refused.status == 401 && !signed_in => forget(&studio.folder)?,
            Err(refused) if refused.status == 404 => {
                let text = "The Workshop has no mod of yours with this id. Send the mod first.";
                return Err(vec![Problem::new("E_NOT_SENT", text)]);
            }
            Err(refused) => return Err(refusal(refused)),
        }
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
    if refused.needs_github() {
        let address = account_page();
        crate::open_in_browser(&address);
        let text = format!("Publishing a mod needs a GitHub account linked to your Workshop account. Link it at {address} and send again.");
        return vec![Problem::new(publish::E_GITHUB_NEEDED, text)];
    }
    if refused.violations.is_empty() {
        let code = match refused.code.as_str() {
            _ if refused.status == 401 => E_SIGN_IN,
            "large_needs_approved_mod" => "E_LARGE_FIRST",
            "server_full" => "E_SERVER_FULL",
            "upload_damaged" => "E_UPLOAD_DAMAGED",
            _ => "E_REFUSED",
        };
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
        eprintln!("Sign in in your browser: {address}");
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
