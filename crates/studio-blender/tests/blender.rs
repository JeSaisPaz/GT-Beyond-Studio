#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use studio_blender::{
    blender_command, check_glb, find_with, not_found_problem, open, Blender, Event, Problem, Search,
    Watch, Version, DOWNLOAD_URL, MIN_VERSION,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!(
            "studio-blender-test-{}-{tag}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn join(&self, part: &str) -> PathBuf {
        self.0.join(part)
    }

    fn dir(&self, part: &str) -> PathBuf {
        let p = self.join(part);
        fs::create_dir_all(&p).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A small valid GLB with one node, one material and a triangle.
fn make_glb(node_name: &str, material_name: &str, positions: &[[f32; 3]]) -> Vec<u8> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut bin = Vec::new();
    for p in positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
        for v in p {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let json = serde_json::json!({
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": node_name, "mesh": 0}],
        "meshes": [{"name": format!("{node_name}Mesh"), "primitives": [{
            "attributes": {"POSITION": 0}, "material": 0, "mode": 4
        }]}],
        "materials": [{"name": material_name, "pbrMetallicRoughness": {
            "baseColorFactor": [0.7, 0.1, 0.1, 1.0],
            "metallicFactor": 0.2,
            "roughnessFactor": 0.5
        }}],
        "accessors": [{
            "bufferView": 0, "componentType": 5126, "count": positions.len(),
            "type": "VEC3", "min": min, "max": max
        }],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": positions.len() * 12}],
        "buffers": [{"byteLength": bin.len()}]
    });
    let mut json = serde_json::to_vec(&json).unwrap();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    glb
}

fn write_executable(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn fake_blender(dir: &Path, version: &str) -> PathBuf {
    let path = dir.join("blender");
    write_executable(&path, &format!("#!/bin/sh\necho 'Blender {version}'\n"));
    path
}

fn fake_blender_waiting(dir: &Path, log: &Path, stop: &Path) -> PathBuf {
    let path = dir.join("blender");
    write_executable(
        &path,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nwhile [ ! -f '{}' ]; do sleep 0.02; done\n",
            log.display(),
            stop.display()
        ),
    );
    path
}

fn test_fake_blender(path: PathBuf) -> Blender {
    Blender { path, version: Version { major: 4, minor: 5, patch: 0 } }
}

fn replace_file(path: &Path, bytes: &[u8]) {
    let tmp = path.with_file_name(format!(
        ".{}.tmp-{}",
        path.file_name().unwrap().to_string_lossy(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&tmp, bytes).unwrap();
    fs::rename(&tmp, path).unwrap();
}

fn wait_for_file(path: &Path, deadline: Duration) {
    let start = Instant::now();
    while start.elapsed() <= deadline {
        if path.is_file() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} was not written in time", path.display());
}

fn poll_until(handle: &mut studio_blender::Handle, deadline: Duration) -> Option<Event> {
    let start = Instant::now();
    loop {
        if let Some(event) = handle.poll() {
            return Some(event);
        }
        if start.elapsed() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn finds_newest_blender_in_program_files_folders() {
    let temp = TempDir::new("program-files");
    let pf = temp.dir("Program Files");
    for (folder, exe) in [
        ("Blender Foundation/Blender 4.1", "blender.exe"),
        ("Blender Foundation/Blender 4.2", "blender.exe"),
        ("Blender Foundation/Blender 4.5", "blender.exe"),
    ] {
        let dir = pf.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(exe), b"").unwrap();
    }
    let found = find_with(&Search { program_files: vec![pf.clone()], ..Search::default() });
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].path, pf.join("Blender Foundation/Blender 4.5/blender.exe"));
    assert_eq!(found[0].version, Version { major: 4, minor: 5, patch: 0 });
    assert_eq!(found[1].path, pf.join("Blender Foundation/Blender 4.2/blender.exe"));
    assert_eq!(found[1].version, Version { major: 4, minor: 2, patch: 0 });

    // Nothing newer than 4.1 means no Blender; the sentence names the download address.
    let old_pf = temp.dir("Old Program Files");
    let old_dir = old_pf.join("Blender Foundation/Blender 4.1");
    fs::create_dir_all(&old_dir).unwrap();
    fs::write(old_dir.join("blender.exe"), b"").unwrap();
    let none = find_with(&Search { program_files: vec![old_pf], ..Search::default() });
    assert!(none.is_empty());
    let problem = not_found_problem();
    assert_eq!(problem.code, "E_BLENDER_NOT_FOUND");
    assert!(problem.message.contains(DOWNLOAD_URL));
    assert_eq!(serde_json::to_value(&problem).unwrap()["code"], "E_BLENDER_NOT_FOUND");
}

#[test]
fn finds_blender_newest_first_in_path_flatpak_snap_and_steam_libraries() {
    let temp = TempDir::new("linux-places");
    let bin = temp.dir("bin");
    fake_blender(&bin, "4.3.0");
    let flatpak = temp.dir("flatpak/exports/bin");
    write_executable(&flatpak.join("org.blender.Blender"), "#!/bin/sh\necho 'Blender 4.4.0'\n");
    let snap = temp.dir("snap/bin");
    write_executable(&snap.join("blender"), "#!/bin/sh\necho 'Blender 4.2.0'\n");

    let steam = temp.dir("Steam");
    let base = steam.join("steamapps/common/Blender");
    write_executable(&base.join("blender"), "#!/bin/sh\necho 'Blender 4.6.0'\n");
    let library = temp.dir("Steam Library with spaces and ü");
    let lib_blender = library.join("steamapps/common/Blender");
    write_executable(&lib_blender.join("blender"), "#!/bin/sh\necho 'Blender 4.7.1'\n");
    fs::create_dir_all(steam.join("steamapps")).unwrap();
    fs::write(
        steam.join("steamapps/libraryfolders.vdf"),
        format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            library.display()
        ),
    )
    .unwrap();

    let found = find_with(&Search {
        path: vec![bin],
        flatpak: vec![flatpak],
        snap: vec![snap],
        steam: vec![steam],
        ..Search::default()
    });
    let versions: Vec<String> = found.iter().map(|b| b.version.to_string()).collect();
    assert_eq!(versions, vec!["4.7.1", "4.6", "4.4", "4.3", "4.2"]);
    assert_eq!(found[0].path, lib_blender.join("blender"));

    // Only an old copy anywhere gives no Blender.
    let old = temp.dir("old-bin");
    fake_blender(&old, "4.1.9");
    assert!(find_with(&Search { path: vec![old], ..Search::default() }).is_empty());
}

#[test]
fn user_path_wins_and_is_version_checked() {
    let temp = TempDir::new("user-path");
    let installed = temp.dir("installed");
    fake_blender(&installed, "4.9.0");
    let user_dir = temp.dir("my Blender ü");
    let user_blender = fake_blender(&user_dir, "4.2.0");

    let found = find_with(&Search {
        user: Some(user_dir.clone()),
        path: vec![installed.clone()],
        ..Search::default()
    });
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, user_blender);
    assert_eq!(found[0].version, Version { major: 4, minor: 2, patch: 0 });

    // A direct path to the program also works.
    let direct = find_with(&Search {
        user: Some(user_blender.clone()),
        path: vec![installed.clone()],
        ..Search::default()
    });
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].path, user_blender);

    let old_dir = temp.dir("old user");
    fake_blender(&old_dir, "4.1.0");
    assert!(find_with(&Search { user: Some(old_dir), ..Search::default() }).is_empty());
    assert!(find_with(&Search {
        user: Some(temp.join("missing-blender")),
        ..Search::default()
    })
    .is_empty());
}

#[test]
fn script_command_line_keeps_spaces_and_non_ascii() {
    let temp = TempDir::new("command line ü");
    let contract = temp.dir("blender contract");
    let log = contract.join("args.txt");
    write_executable(
        &contract.join("fake blender"),
        &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", log.display()),
    );
    let blender = test_fake_blender(contract.join("fake blender"));
    let script = temp.dir("script dir 日本語").join("script ü.py");
    fs::write(&script, "# test script\n").unwrap();
    let model = temp.dir("modèle à côté 車").join("model.glb");

    let status = blender_command(&blender, &script, &model).status().unwrap();
    assert!(status.success());
    let logged = fs::read_to_string(&log).unwrap();
    let args: Vec<&str> = logged.lines().collect();
    assert_eq!(
        args,
        vec![
            "--python",
            script.to_str().unwrap(),
            "--",
            model.to_str().unwrap(),
        ]
    );
}

#[test]
fn open_runs_blender_reports_sent_back_and_closed() {
    let temp = TempDir::new("open ü");
    let old = make_glb("OldBody", "OldPaint", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let new = make_glb("NewBody", "NewPaint", &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]]);
    let model_dir = temp.dir("project ü");
    let model = model_dir.join("model.glb");
    fs::write(&model, &old).unwrap();

    let contract = temp.dir("blender");
    let log = contract.join("args.txt");
    let stop = contract.join("stop");
    let blender = test_fake_blender(fake_blender_waiting(&contract, &log, &stop));
    let mut handle = open(&blender, &model).unwrap();
    assert_eq!(fs::read(handle.backup()).unwrap(), old);
    assert_eq!(handle.model(), model);
    let script = handle.script().to_path_buf();
    assert!(script.is_file());
    wait_for_file(&log, Duration::from_secs(3));
    let args: Vec<String> =
        fs::read_to_string(&log).unwrap().lines().map(str::to_string).collect();
    assert_eq!(
        args,
        vec![
            "--python".to_string(),
            script.to_string_lossy().into_owned(),
            "--".to_string(),
            model.to_string_lossy().into_owned(),
        ]
    );

    assert!(handle.poll().is_none());
    replace_file(&model, &new);
    match handle.poll() {
        Some(Event::SentBack { model: reported, backup }) => {
            assert_eq!(reported, model);
            assert_eq!(backup, handle.backup());
            assert_eq!(fs::read(&reported).unwrap(), new);
            assert_eq!(fs::read(&backup).unwrap(), old);
        }
        other => panic!("expected SentBack, got {other:?}"),
    }
    assert!(handle.poll().is_none());

    // A damaged file written in place of the model is an error event, backup untouched.
    replace_file(&model, b"not a glb");
    match handle.poll() {
        Some(Event::Error { problem }) => assert_eq!(problem.code, "E_GLB_INCOMPLETE"),
        other => panic!("expected Error, got {other:?}"),
    }
    assert_eq!(fs::read(handle.backup()).unwrap(), old);
    assert!(handle.poll().is_none());

    fs::write(&stop, b"").unwrap();
    match poll_until(&mut handle, Duration::from_secs(3)) {
        Some(Event::Closed) => {}
        other => panic!("expected Closed, got {other:?}"),
    }
    assert!(handle.poll().is_none());
}

#[test]
fn open_reports_blender_failing_and_missing_models() {
    let temp = TempDir::new("open-error");
    let model = temp.join("model.glb");
    fs::write(&model, make_glb("Body", "Paint", &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])).unwrap();
    let contract = temp.dir("blender");
    let path = contract.join("blender");
    write_executable(&path, "#!/bin/sh\nexit 3\n");
    let blender = test_fake_blender(path);
    let mut handle = open(&blender, &model).unwrap();
    match poll_until(&mut handle, Duration::from_secs(3)) {
        Some(Event::Error { problem }) => assert_eq!(problem.code, "E_BLENDER_FAILED"),
        other => panic!("expected Error, got {other:?}"),
    }
    assert!(handle.poll().is_none());

    let missing = temp.join("missing.glb");
    match open(&blender, &missing) {
        Err(Problem { code, .. }) => assert_eq!(code, "E_MODEL_MISSING"),
        Ok(_) => panic!("expected missing model error"),
    }
}

#[test]
fn watch_notices_a_complete_glb_and_keeps_the_old_model() {
    let temp = TempDir::new("watch");
    let dir = temp.dir("car");
    let model = dir.join("model.glb");
    let old = make_glb("Body", "Paint", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let new = make_glb("Body", "Paint", &[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 3.0, 0.0]]);
    fs::write(&model, &old).unwrap();

    let mut watch = Watch::new(&model).unwrap();
    let backup = watch.backup().to_path_buf();
    assert_ne!(backup, model);
    assert_eq!(fs::read(&backup).unwrap(), old);
    assert_eq!(watch.poll().unwrap(), None);

    replace_file(&model, &new);
    let event = watch.poll().unwrap().unwrap();
    assert_eq!(event.model, model);
    assert_eq!(event.backup, backup);
    assert_eq!(fs::read(&event.model).unwrap(), new);
    assert_eq!(fs::read(&event.backup).unwrap(), old);
    assert_eq!(watch.poll().unwrap(), None);

    // A second opening gets its own backup and leaves the first one alone.
    let mut second = Watch::new(&model).unwrap();
    assert_ne!(second.backup(), backup);
    assert_eq!(fs::read(&backup).unwrap(), old);
    assert_eq!(fs::read(second.backup()).unwrap(), new);

    // Undo copies the backup from the sent-back event over the model; both paths stay.
    fs::copy(&event.backup, &event.model).unwrap();
    assert_eq!(fs::read(&model).unwrap(), old);
    assert!(event.backup.is_file());
    assert_eq!(event.model, model);
    // The second watch now sees the restored old model as a change too, keeping its own backup.
    let restored = second.poll().unwrap().unwrap();
    assert_eq!(fs::read(&restored.backup).unwrap(), new);
    assert_eq!(restored.model, model);
}

#[test]
fn watch_rejects_a_damaged_glb_once_and_keeps_the_backup() {
    let temp = TempDir::new("watch-damaged");
    let dir = temp.dir("car");
    let model = dir.join("model.glb");
    let old = make_glb("Body", "Paint", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    fs::write(&model, &old).unwrap();
    let mut watch = Watch::new(&model).unwrap();
    let backup = watch.backup().to_path_buf();

    let truncated = &old[..old.len() - 8];
    replace_file(&model, truncated);
    let problem = watch.poll().unwrap_err();
    assert_eq!(problem.code, "E_GLB_INCOMPLETE");
    assert_eq!(fs::read(&backup).unwrap(), old);
    // The same damaged file is not reported again and again.
    assert_eq!(watch.poll().unwrap(), None);

    let fresh = make_glb("Fixed", "Paint", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]]);
    replace_file(&model, &fresh);
    let event = watch.poll().unwrap().unwrap();
    assert_eq!(fs::read(&event.model).unwrap(), fresh);
    assert_eq!(fs::read(&event.backup).unwrap(), old);
}

#[test]
fn glb_check_accepts_complete_files_and_rejects_broken_ones() {
    let temp = TempDir::new("glb");
    let good = make_glb("Body", "Paint", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    let path = temp.join("model.glb");
    fs::write(&path, &good).unwrap();
    check_glb(&path).unwrap();

    // Truncated: the declared length no longer matches.
    fs::write(&path, &good[..good.len() - 4]).unwrap();
    assert_eq!(check_glb(&path).unwrap_err().code, "E_GLB_INCOMPLETE");

    // Wrong signature.
    let mut bad_magic = good.clone();
    bad_magic[0] = b'x';
    fs::write(&path, &bad_magic).unwrap();
    assert_eq!(check_glb(&path).unwrap_err().code, "E_GLB_INCOMPLETE");

    // Leftover bytes after the declared length.
    let mut extra = good.clone();
    extra.extend_from_slice(&[0u8; 4]);
    fs::write(&path, &extra).unwrap();
    assert_eq!(check_glb(&path).unwrap_err().code, "E_GLB_INCOMPLETE");

    // Not a GLB at all.
    fs::write(&path, b"hello").unwrap();
    assert_eq!(check_glb(&path).unwrap_err().code, "E_GLB_INCOMPLETE");
}

#[test]
fn min_version_is_blender_4_2() {
    assert_eq!(MIN_VERSION, Version { major: 4, minor: 2, patch: 0 });
}
