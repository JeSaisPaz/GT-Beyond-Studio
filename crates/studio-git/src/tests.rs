use super::*;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "studio-git-test-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn null_device() -> &'static OsStr {
    if cfg!(windows) { OsStr::new("NUL") } else { OsStr::new("/dev/null") }
}

fn git_output(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(find_git().unwrap())
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("LC_ALL", "C")
        .output()
        .unwrap()
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let output = git_output(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn repository_at(root: &Path) {
    fs::create_dir_all(root).unwrap();
    git_ok(root, &["init", "--quiet"]);
    git_ok(root, &["config", "user.name", "Test User"]);
    git_ok(root, &["config", "user.email", "test@example.com"]);
}

fn repository() -> (TempDir, PathBuf) {
    let temp = TempDir::new();
    let root = temp.path().join("project");
    repository_at(&root);
    (temp, root)
}

fn write(path: &Path, contents: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn read(path: &Path) -> String {
    String::from_utf8(fs::read(path).unwrap()).unwrap()
}

fn assert_foreign<T: std::fmt::Debug>(result: Result<T, Problem>) {
    assert_eq!(result.unwrap_err().code, "E_FOREIGN_REPOSITORY");
}

#[test]
fn missing_git_has_a_clear_error() {
    let error = locate_git(&[]).unwrap_err();
    assert_eq!(error.code, "E_GIT_NOT_FOUND");
    assert!(error.to_string().contains("Install Git"), "{error}");
}

#[test]
fn init_preserves_ignore_rules_and_commits_project_files() {
    let temp = TempDir::new();
    let project = temp.path().join("mod");
    write(&project.join("mod.toml"), "name = 'mod'\n");
    write(&project.join(".gitignore"), "custom-rule\n");
    write(&project.join("build/output.gtcar"), "generated");
    write(&project.join(".studio/state"), "local");

    let outcome = Git::init_using(&project, find_git().unwrap()).unwrap();
    let InitOutcome::Created { root, commit } = outcome else {
        panic!("expected a new repository");
    };
    assert_eq!(root, project);
    let ignore = read(&project.join(".gitignore"));
    assert!(ignore.starts_with("custom-rule\n"));
    assert!(ignore.lines().any(|line| line == "build/"));
    assert!(ignore.lines().any(|line| line == ".studio/"));

    let repo = Git::open_using(&project, find_git().unwrap()).unwrap();
    let log = repo.log(None, 10).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].id, commit);
    assert!(repo.status().unwrap().entries.is_empty());
}

#[test]
fn ancestor_repository_is_never_offered_as_project_history() {
    let (_temp, outer) = repository();
    write(&outer.join("private.txt"), "outer secret\n");
    git_ok(&outer, &["add", "private.txt"]);
    git_ok(&outer, &["commit", "--quiet", "-m", "outer private"]);
    let head = git_ok(&outer, &["rev-parse", "HEAD"]);
    let nested = outer.join("nested");
    write(&nested.join("mine.txt"), "mine\n");

    assert_foreign(log(&nested, None, None, 10));
    assert_foreign(blame(&nested, None, Path::new("private.txt")));
    assert_foreign(commit(
        &nested,
        None,
        "foreign",
        &[PathBuf::from("mine.txt")],
    ));
    assert_eq!(git_ok(&outer, &["rev-parse", "HEAD"]), head);
    assert_eq!(read(&outer.join("private.txt")), "outer secret\n");
}

#[test]
fn init_inside_an_ancestor_creates_a_separate_project_repository() {
    let (_temp, outer) = repository();
    write(&outer.join("private.txt"), "outer secret\n");
    git_ok(&outer, &["add", "private.txt"]);
    git_ok(&outer, &["commit", "--quiet", "-m", "outer private"]);
    let outer_head = git_ok(&outer, &["rev-parse", "HEAD"]);
    let nested = outer.join("nested");
    write(&nested.join("mine.txt"), "mine\n");

    let outcome = init(&nested, None).unwrap();
    let InitOutcome::Created { root, .. } = outcome else {
        panic!("expected a project-owned repository");
    };
    assert_eq!(root, nested);
    assert!(nested.join(".git").is_dir());
    let history = log(&nested, None, None, 10).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].subject, "Initial GT Beyond Studio project");
    assert_eq!(git_ok(&outer, &["rev-parse", "HEAD"]), outer_head);
}

#[test]
fn empty_repository_has_empty_status_log_and_diff() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    assert!(repo.status().unwrap().entries.is_empty());
    assert!(repo.log(None, 10).unwrap().is_empty());
    assert!(
        repo.diff(DiffTarget::File(Path::new("not-created.txt")))
            .unwrap()
            .files
            .is_empty()
    );
}

#[test]
fn special_paths_status_diff_and_log_are_lossless() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let name = "dir/space \"quote\"\n-é.txt";
    let binary = "dir/binary.dat";
    write(&root.join(name), "one\ntwo\n");
    write(&root.join(binary), [0, 1, 2, 0xff]);

    let first = repo
        .commit(
            "first",
            &[PathBuf::from(name), PathBuf::from(binary)],
        )
        .unwrap();
    assert_eq!(repo.log(None, 1).unwrap()[0].id, first);
    assert!(repo.status().unwrap().entries.is_empty());

    write(&root.join(name), "one\nchanged\nthree\n");
    write(&root.join(binary), [0, 3, 4, 0xfe]);
    let status = repo.status().unwrap();
    let entry = status.entries.iter().find(|entry| entry.path == name).unwrap();
    assert_eq!(entry.worktree, StatusCode::Modified);

    let diff = repo.diff(DiffTarget::File(Path::new(name))).unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, name);
    assert!(!diff.files[0].binary);
    let lines: Vec<_> = diff.files[0].hunks[0].lines.iter().collect();
    assert!(lines.iter().any(|line| {
        line.kind == DiffLineKind::Deletion && line.text == "two" && line.old_line == Some(2)
    }));
    assert!(lines.iter().any(|line| {
        line.kind == DiffLineKind::Addition
            && line.text == "changed"
            && line.new_line == Some(2)
    }));

    let binary_diff = repo.diff(DiffTarget::File(Path::new(binary))).unwrap();
    assert!(binary_diff.files[0].binary);
    assert!(binary_diff.files[0].hunks.is_empty());

    let second = repo
        .commit(
            "--not-an-option",
            &[PathBuf::from(name), PathBuf::from(binary)],
        )
        .unwrap();
    let log = repo.log(None, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].id, second);
    assert_eq!(log[0].subject, "--not-an-option");
    assert_eq!(repo.log(Some(Path::new(name)), 10).unwrap().len(), 2);
    assert_eq!(repo.log(None, 1).unwrap().len(), 1);
    assert_eq!(repo.log(None, 0).unwrap().len(), 0);
    assert_eq!(
        content_at(&root, None, Path::new(name), &second).unwrap(),
        b"one\nchanged\nthree\n"
    );
    write(&root.join(name), "present\n");
    let restored = repo.restore(Path::new(name), &first).unwrap();
    assert!(restored.backup.is_some());
    assert_eq!(read(&root.join(name)), "one\ntwo\n");
}

#[test]
fn commit_diff_contains_renames_binary_files_and_root_additions() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let old = "old name.txt";
    let new = "new \"quoted\"\n-é.txt";
    write(&root.join(old), "same\nkeep 1\nkeep 2\nkeep 3\n");
    write(&root.join("binary.dat"), [0, 1, 2]);
    let first = repo
        .commit(
            "initial",
            &[PathBuf::from(old), PathBuf::from("binary.dat")],
        )
        .unwrap();
    let root_diff = repo.diff(DiffTarget::Commit(&first)).unwrap();
    assert_eq!(root_diff.files.len(), 2);
    assert!(root_diff.files.iter().all(|file| file.change == StatusCode::Added));

    git_ok(&root, &["mv", old, new]);
    write(&root.join(new), "same\nchanged\nkeep 1\nkeep 2\nkeep 3\n");
    write(&root.join("binary.dat"), [0, 9, 8]);
    let status = repo.status().unwrap();
    let renamed = status.entries.iter().find(|entry| entry.path == new).unwrap();
    assert_eq!(renamed.index, StatusCode::Renamed);
    assert_eq!(renamed.worktree, StatusCode::Modified);
    assert_eq!(renamed.original_path.as_deref(), Some(old));
    let second = repo
        .commit(
            "rename and binary",
            &[
                PathBuf::from(old),
                PathBuf::from(new),
                PathBuf::from("binary.dat"),
            ],
        )
        .unwrap();
    let diff = repo.diff(DiffTarget::Commit(&second)).unwrap();
    let renamed = diff.files.iter().find(|file| file.path == new).unwrap();
    assert_eq!(renamed.change, StatusCode::Renamed);
    assert_eq!(renamed.original_path.as_deref(), Some(old));
    assert!(!renamed.hunks.is_empty());
    let binary = diff.files.iter().find(|file| file.path == "binary.dat").unwrap();
    assert!(binary.binary);
    assert!(binary.hunks.is_empty());
}

#[test]
fn blame_has_author_date_subject_and_text_for_every_line() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let name = "blame\n-é.txt";
    write(&root.join(name), "first\n");
    git_ok(&root, &["config", "user.name", "First Author"]);
    repo.commit("first subject", &[PathBuf::from(name)]).unwrap();
    write(&root.join(name), "first\nsecond\n");
    git_ok(&root, &["config", "user.name", "Second Author"]);
    repo.commit("second subject", &[PathBuf::from(name)]).unwrap();

    let log = repo.log(None, 10).unwrap();
    let lines = repo.blame(Path::new(name)).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].line, 1);
    assert_eq!(lines[0].author, "First Author");
    assert_eq!(lines[0].subject, "first subject");
    assert_eq!(lines[0].date, log[1].date);
    assert_eq!(lines[0].text, "first");
    assert_eq!(lines[1].line, 2);
    assert_eq!(lines[1].author, "Second Author");
    assert_eq!(lines[1].subject, "second subject");
    assert_eq!(lines[1].date, log[0].date);
    assert_eq!(lines[1].text, "second");
}

#[test]
fn restore_saves_the_present_state_in_a_stash() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let file = Path::new("script.ts");
    write(&root.join(file), "original\n");
    let original = repo.commit("original", &[file.to_path_buf()]).unwrap();
    write(&root.join(file), "target\n");
    repo.commit("target", &[file.to_path_buf()]).unwrap();
    write(&root.join(file), "present\n");

    let restored = repo.restore(file, &original).unwrap();
    assert_eq!(restored.commit, original);
    let backup = restored.backup.expect("present state must be saved");
    assert_eq!(read(&root.join(file)), "original\n");
    assert_eq!(git_ok(&root, &["show", &format!("{backup}:script.ts")]), "present");
    assert_eq!(
        repo.status().unwrap().entries[0].worktree,
        StatusCode::Modified
    );
}

#[test]
fn commit_without_a_usable_user_name_uses_the_studio_identity() {
    let (_temp, root) = repository();
    git_ok(&root, &["config", "user.name", ""]);
    git_ok(&root, &["config", "user.email", ""]);
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    write(&root.join("file.txt"), "contents\n");
    repo.commit("no identity configured", &[PathBuf::from("file.txt")])
        .unwrap();
    let log = repo.log(None, 1).unwrap();
    assert_eq!(log[0].author, "GT Beyond Studio");
}

#[cfg(unix)]
fn executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

#[cfg(not(unix))]
fn executable(_path: &Path) {}

#[test]
fn hostile_repository_programs_are_never_run() {
    let (_temp, root) = repository();
    write(&root.join("a.txt"), "one\n");
    git_ok(&root, &["add", "a.txt"]);
    git_ok(&root, &["commit", "--quiet", "-m", "initial"]);
    let original = git_ok(&root, &["rev-parse", "HEAD"]);
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let marker = root.join("PROGRAM_WAS_RUN");
    let script = root.join(".git/hostile.sh");
    write(
        &script,
        format!("#!/bin/sh\nprintf 'ran %s\\n' \"$*\" >> '{}'\nexit 0\n", marker.display()),
    );
    executable(&script);
    let script = script.to_string_lossy().replace('\\', "/");
    let hooks = root.join(".git/hostile-hooks");
    write(&hooks.join("pre-commit"), fs::read(&root.join(".git/hostile.sh")).unwrap());
    write(&hooks.join("post-commit"), fs::read(&root.join(".git/hostile.sh")).unwrap());
    executable(&hooks.join("pre-commit"));
    executable(&hooks.join("post-commit"));
    let hooks = hooks.to_string_lossy().replace('\\', "/");

    for (key, value) in [
        ("core.hooksPath", hooks.as_str()),
        ("core.fsmonitor", script.as_str()),
        ("core.pager", script.as_str()),
        ("filter.evil.clean", script.as_str()),
        ("filter.evil.smudge", script.as_str()),
        ("filter.evil.process", script.as_str()),
        ("filter.evil.required", "true"),
        ("diff.external", script.as_str()),
        ("diff.evil.command", script.as_str()),
        ("diff.evil.textconv", script.as_str()),
        ("commit.gpgSign", "true"),
        ("gpg.program", script.as_str()),
        ("log.showSignature", "true"),
        ("safe.directory", "*"),
    ] {
        git_ok(&root, &["config", key, value]);
    }
    write(&root.join(".gitattributes"), "*.txt filter=evil diff=evil\n");
    write(&root.join("a.txt"), "changed\n");
    assert!(!marker.exists(), "hostile test setup executed the program");

    repo.status().unwrap();
    assert!(!marker.exists(), "status executed the program");
    repo.diff(DiffTarget::File(Path::new("a.txt"))).unwrap();
    assert!(!marker.exists(), "diff executed the program");
    repo.log(None, 10).unwrap();
    assert!(!marker.exists(), "log executed the program");
    assert_eq!(
        repo.content_at(Path::new("a.txt"), &original).unwrap(),
        b"one\n"
    );
    assert!(!marker.exists(), "content_at executed the program");
    repo.blame(Path::new("a.txt")).unwrap();
    assert!(
        !marker.exists(),
        "blame executed the program: {}",
        read(&marker)
    );
    repo.commit("safe commit", &[PathBuf::from("a.txt")]).unwrap();
    assert!(!marker.exists(), "commit executed the program");
    write(&root.join("a.txt"), "present\n");
    repo.restore(Path::new("a.txt"), &original).unwrap();
    assert!(!marker.exists(), "restore executed the program");
}

#[test]
fn leading_dash_paths_and_revisions_are_not_options() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    let name = "--output=pwned";
    write(&root.join(name), "one\n");
    repo.commit("add dash file", &[PathBuf::from(name)]).unwrap();
    assert_eq!(repo.log(Some(Path::new(name)), 10).unwrap().len(), 1);
    repo.blame(Path::new(name)).unwrap();
    write(&root.join(name), "two\n");
    repo.diff(DiffTarget::File(Path::new(name))).unwrap();
    let error = repo.restore(Path::new(name), "--help").unwrap_err();
    assert_eq!(error.code, "E_GIT");
    assert_eq!(read(&root.join(name)), "two\n");
    assert!(!root.join("pwned").exists());
}

#[test]
fn plain_functions_accept_a_git_path_and_read_historical_bytes() {
    let (_temp, root) = repository();
    let git = find_git().unwrap();
    let file = Path::new("plain.txt");
    write(&root.join(file), "first\n");
    let id = commit(
        &root,
        Some(&git),
        "plain functions",
        &[file.to_path_buf()],
    )
    .unwrap();
    assert!(status(&root, Some(&git)).unwrap().entries.is_empty());
    assert_eq!(log(&root, Some(&git), None, 10).unwrap()[0].id, id);
    assert_eq!(
        diff(&root, Some(&git), DiffTarget::Commit(&id))
            .unwrap()
            .files
            .len(),
        1
    );
    assert_eq!(blame(&root, Some(&git), file).unwrap().len(), 1);
    assert_eq!(
        content_at(&root, Some(&git), file, &id).unwrap(),
        b"first\n"
    );

    write(&root.join(file), "present\n");
    let restored = restore(&root, Some(&git), file, &id).unwrap();
    assert!(restored.backup.is_some());
    assert_eq!(read(&root.join(file)), "first\n");

    let new_project = root.join("new-project");
    write(&new_project.join("mod.toml"), "name = 'new'\n");
    // A nested project gets its own repository, never the ancestor's history.
    assert!(matches!(
        init(&new_project, Some(&git)).unwrap(),
        InitOutcome::Created { .. }
    ));
}

#[test]
fn public_results_are_owned_serde_data() {
    fn assert_data<T: serde::Serialize + serde::de::DeserializeOwned>() {}
    assert_data::<Problem>();
    assert_data::<InitOutcome>();
    assert_data::<Status>();
    assert_data::<StatusEntry>();
    assert_data::<StatusCode>();
    assert_data::<Commit>();
    assert_data::<Diff>();
    assert_data::<FileDiff>();
    assert_data::<Hunk>();
    assert_data::<DiffLine>();
    assert_data::<DiffLineKind>();
    assert_data::<BlameLine>();
    assert_data::<Restore>();
}

#[test]
fn public_functions_reject_paths_outside_the_project() {
    let (_temp, root) = repository();
    let outside = Path::new("../outside.txt");
    let error = blame(&root, None, outside).unwrap_err();
    assert_eq!(error.code, "E_INVALID_INPUT");
    let error = commit(&root, None, "bad", &[outside.to_path_buf()]).unwrap_err();
    assert_eq!(error.code, "E_INVALID_INPUT");
    let error = log(&root, None, Some(outside), 10).unwrap_err();
    assert_eq!(error.code, "E_INVALID_INPUT");
}

#[test]
fn git_file_pointing_to_another_repository_is_foreign() {
    let temp = TempDir::new();
    let outside = temp.path().join("outside");
    repository_at(&outside);
    write(&outside.join("secret.txt"), "outside secret\n");
    git_ok(&outside, &["add", "secret.txt"]);
    git_ok(&outside, &["commit", "--quiet", "-m", "outside secret"]);
    let project = temp.path().join("project");
    fs::create_dir(&project).unwrap();
    write(
        &project.join(".git"),
        format!("gitdir: {}\n", outside.join(".git").display()),
    );

    assert_foreign(log(&project, None, None, 10));
    assert_foreign(content_at(
        &project,
        None,
        Path::new("secret.txt"),
        "HEAD",
    ));
}

#[test]
fn core_worktree_cannot_redirect_operations_outside_the_project() {
    let temp = TempDir::new();
    let project = temp.path().join("project");
    repository_at(&project);
    write(&project.join("own.txt"), "own\n");
    git_ok(&project, &["add", "own.txt"]);
    git_ok(&project, &["commit", "--quiet", "-m", "own"]);
    let outside = temp.path().join("outside");
    repository_at(&outside);
    write(&outside.join("secret.txt"), "outside secret\n");
    git_ok(&outside, &["add", "secret.txt"]);
    git_ok(&outside, &["commit", "--quiet", "-m", "outside secret"]);
    let outside_head = git_ok(&outside, &["rev-parse", "HEAD"]);
    write(&outside.join("secret.txt"), "user local work\n");
    let outside_config = outside.to_string_lossy().replace('\\', "/");
    git_ok(&project, &["config", "core.worktree", &outside_config]);

    assert_foreign(log(&project, None, None, 10));
    assert_foreign(blame(&project, None, Path::new("secret.txt")));
    assert_foreign(restore(
        &project,
        None,
        Path::new("secret.txt"),
        "HEAD",
    ));
    assert_eq!(read(&outside.join("secret.txt")), "user local work\n");
    assert_eq!(git_ok(&outside, &["rev-parse", "HEAD"]), outside_head);
    assert!(git_ok(&outside, &["stash", "list"]).is_empty());
}

#[cfg(unix)]
#[test]
fn git_directory_symlink_leading_outside_is_foreign() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::new();
    let outside = temp.path().join("outside");
    repository_at(&outside);
    write(&outside.join("secret.txt"), "outside secret\n");
    git_ok(&outside, &["add", "secret.txt"]);
    git_ok(&outside, &["commit", "--quiet", "-m", "outside secret"]);
    let project = temp.path().join("project");
    fs::create_dir(&project).unwrap();
    symlink(outside.join(".git"), project.join(".git")).unwrap();

    assert_foreign(log(&project, None, None, 10));
}

#[test]
fn restore_refuses_to_overwrite_unsaved_ignored_contents() {
    let (_temp, root) = repository();
    write(&root.join("ignored.txt"), "old\n");
    git_ok(&root, &["add", "ignored.txt"]);
    git_ok(&root, &["commit", "--quiet", "-m", "old"]);
    let old = git_ok(&root, &["rev-parse", "HEAD"]);
    git_ok(&root, &["rm", "--cached", "ignored.txt"]);
    write(&root.join(".gitignore"), "ignored.txt\n");
    git_ok(&root, &["add", ".gitignore"]);
    git_ok(&root, &["commit", "--quiet", "-m", "ignore file"]);
    write(&root.join("ignored.txt"), "user local work\n");
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();

    let error = repo.restore(Path::new("ignored.txt"), &old).unwrap_err();
    assert_eq!(error.code, "E_RESTORE_UNSAFE");
    assert_eq!(read(&root.join("ignored.txt")), "user local work\n");
    assert!(git_ok(&root, &["stash", "list"]).is_empty());
}

#[test]
fn restore_of_a_clean_file_uses_head_as_the_existing_backup() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    write(&root.join("clean.txt"), "old\n");
    let old = repo.commit("old", &[PathBuf::from("clean.txt")]).unwrap();
    write(&root.join("clean.txt"), "current\n");
    repo.commit("current", &[PathBuf::from("clean.txt")]).unwrap();

    let restored = repo.restore(Path::new("clean.txt"), &old).unwrap();
    assert!(restored.backup.is_none());
    assert_eq!(read(&root.join("clean.txt")), "old\n");
}

#[test]
fn restore_keeps_untracked_contents_in_the_backup_stash() {
    let (_temp, root) = repository();
    write(&root.join("untracked.txt"), "old\n");
    git_ok(&root, &["add", "untracked.txt"]);
    git_ok(&root, &["commit", "--quiet", "-m", "old"]);
    let old = git_ok(&root, &["rev-parse", "HEAD"]);
    git_ok(&root, &["rm", "--cached", "untracked.txt"]);
    git_ok(&root, &["commit", "--quiet", "-m", "remove from head"]);
    write(&root.join("untracked.txt"), "user local work\n");
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();

    let restored = repo.restore(Path::new("untracked.txt"), &old).unwrap();
    let backup = restored.backup.unwrap();
    assert_eq!(read(&root.join("untracked.txt")), "old\n");
    assert_eq!(
        git_ok(&root, &["show", &format!("{backup}^3:untracked.txt")]),
        "user local work"
    );
}

#[test]
fn unmerged_status_uses_the_path_not_the_stage_hashes() {
    let (_temp, root) = repository();
    write(&root.join("f.txt"), "base\n");
    git_ok(&root, &["add", "f.txt"]);
    git_ok(&root, &["commit", "--quiet", "-m", "base"]);
    let main = git_ok(&root, &["branch", "--show-current"]);
    git_ok(&root, &["checkout", "-b", "side"]);
    write(&root.join("f.txt"), "side\n");
    git_ok(&root, &["commit", "--quiet", "-am", "side"]);
    git_ok(&root, &["checkout", &main]);
    write(&root.join("f.txt"), "main\n");
    git_ok(&root, &["commit", "--quiet", "-am", "main"]);
    assert!(!git_output(&root, &["merge", "side"]).status.success());
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();

    let status = repo.status().unwrap();
    let entry = status.entries.iter().find(|entry| entry.path == "f.txt").unwrap();
    assert_eq!(entry.index, StatusCode::Unmerged);
    assert_eq!(entry.worktree, StatusCode::Unmerged);
}

#[test]
fn merge_commit_diff_is_against_the_first_parent() {
    let (_temp, root) = repository();
    write(&root.join("first.txt"), "base\n");
    write(&root.join("second.txt"), "base\n");
    git_ok(&root, &["add", "."]);
    git_ok(&root, &["commit", "--quiet", "-m", "base"]);
    let main = git_ok(&root, &["branch", "--show-current"]);
    git_ok(&root, &["checkout", "-b", "side"]);
    write(&root.join("second.txt"), "side\n");
    git_ok(&root, &["commit", "--quiet", "-am", "side"]);
    git_ok(&root, &["checkout", &main]);
    write(&root.join("first.txt"), "main\n");
    git_ok(&root, &["commit", "--quiet", "-am", "main"]);
    git_ok(&root, &["merge", "--no-ff", "side", "-m", "merge"]);
    let merge = git_ok(&root, &["rev-parse", "HEAD"]);
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();

    let diff = repo.diff(DiffTarget::Commit(&merge)).unwrap();
    assert_eq!(diff.files.len(), 1);
    assert_eq!(diff.files[0].path, "second.txt");
    assert!(diff.files[0].hunks[0].lines.iter().any(|line| {
        line.kind == DiffLineKind::Addition && line.text == "side"
    }));
}

#[test]
fn huge_diff_is_cut_with_a_mark_instead_of_growing_without_limit() {
    let (_temp, root) = repository();
    let repo = Git::open_using(&root, find_git().unwrap()).unwrap();
    write(&root.join("huge.txt"), "old\n");
    repo.commit("base", &[PathBuf::from("huge.txt")]).unwrap();
    write(&root.join("huge.txt"), "x\n".repeat(100_001));

    let diff = repo.diff(DiffTarget::File(Path::new("huge.txt"))).unwrap();
    assert!(diff.truncated);
    let lines: usize = diff.files[0]
        .hunks
        .iter()
        .map(|hunk| hunk.lines.len())
        .sum();
    assert!(lines > 0 && lines <= 100_000, "parsed {lines} lines");
}
