//! Project history for GT Beyond Studio, using the installed Git.
//!
//! Repository output is parsed only from porcelain or NUL-delimited formats. Repository
//! hooks, filters, fsmonitor, external diffs, signing and lazy network fetches are disabled.

mod process;

pub use process::find_git;
#[cfg(test)]
pub(crate) use process::locate_git;

#[cfg(test)]
mod tests;

use process::{Runner, expect_success, strings};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    GitNotFound,
    NotRepository,
    ForeignRepository,
    RestoreUnsafe,
    InvalidInput,
    InvalidOutput,
    Git,
    Io,
}

impl ErrorKind {
    fn code(self) -> &'static str {
        match self {
            Self::GitNotFound => "E_GIT_NOT_FOUND",
            Self::NotRepository => "E_NOT_REPOSITORY",
            Self::ForeignRepository => "E_FOREIGN_REPOSITORY",
            Self::RestoreUnsafe => "E_RESTORE_UNSAFE",
            Self::InvalidInput => "E_INVALID_INPUT",
            Self::InvalidOutput => "E_INVALID_OUTPUT",
            Self::Git => "E_GIT",
            Self::Io => "E_IO",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

pub(crate) use Problem as Error;

impl Problem {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            code: kind.code().to_string(),
            message: message.into(),
        }
    }

    pub(crate) fn invalid_output(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidOutput, message)
    }

    pub(crate) fn io(action: &str, error: impl fmt::Display) -> Self {
        Self::new(ErrorKind::Io, format!("Could not {action}: {error}"))
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InitOutcome {
    Created { root: PathBuf, commit: String },
    Existing { root: PathBuf },
}

#[derive(Debug, Clone, Copy)]
pub enum DiffTarget<'a> {
    /// Changes between HEAD (or the empty tree) and the working tree for one file.
    File(&'a Path),
    /// Changes from the first parent, or from the empty tree for a root commit.
    Commit(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub entries: Vec<StatusEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusEntry {
    pub path: String,
    pub original_path: Option<String>,
    pub index: StatusCode,
    pub worktree: StatusCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusCode {
    Unmodified,
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Unmerged,
    Untracked,
    Ignored,
    Unknown(char),
}

impl StatusCode {
    fn from_code(code: u8) -> Self {
        match code {
            b'.' => Self::Unmodified,
            b'M' => Self::Modified,
            b'A' => Self::Added,
            b'D' => Self::Deleted,
            b'R' => Self::Renamed,
            b'C' => Self::Copied,
            b'T' => Self::TypeChanged,
            b'U' => Self::Unmerged,
            b'?' => Self::Untracked,
            b'!' => Self::Ignored,
            other => Self::Unknown(other as char),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub id: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub date: i64,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diff {
    pub files: Vec<FileDiff>,
    /// True when the line or hunk budget cut this diff short.
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub original_path: Option<String>,
    pub change: StatusCode,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    pub section: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u64>,
    pub new_line: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Addition,
    Deletion,
    NoNewline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlameLine {
    pub line: u64,
    pub commit: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub date: i64,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    /// The stash commit containing the previous state, if there were local changes.
    pub backup: Option<String>,
    pub commit: String,
}

pub(crate) struct Git {
    runner: Runner,
    root: PathBuf,
}

impl Git {
    fn open_using(project: impl AsRef<Path>, program: PathBuf) -> Result<Self, Error> {
        let project = canonical_project(project.as_ref())?;
        let mut runner = Runner::new(program)?;
        let Some(root) = own_repository(&runner, &project)? else {
            return Err(missing_repository(&runner, &project));
        };
        runner.pin_worktree(&root);
        Ok(Self { runner, root })
    }

    /// Initialize a project-owned repository. An ancestor repository is never reused.
    fn init_using(project: impl AsRef<Path>, program: PathBuf) -> Result<InitOutcome, Error> {
        let project = project.as_ref();
        fs::create_dir_all(project).map_err(|error| Error::io("create the project folder", error))?;
        let project = canonical_project(project)?;
        let mut runner = Runner::new(program)?;
        if let Some(root) = own_repository(&runner, &project)? {
            runner.pin_worktree(&root);
            return Ok(InitOutcome::Existing { root });
        }
        let output = runner.raw(&project, &strings(&["init", "--quiet", "--", "."]))?;
        expect_success(output, "initialize the repository")?;
        let root = own_repository(&runner, &project)?.ok_or_else(|| {
            Error::invalid_output("Git initialized a repository but did not report its root")
        })?;
        runner.pin_worktree(&root);
        ensure_gitignore(&root)?;
        let repo = Self { runner, root: root.clone() };
        let commit = repo.commit(
            "Initial GT Beyond Studio project",
            &[PathBuf::from(".")],
        )?;
        Ok(InitOutcome::Created { root, commit })
    }

    pub fn status(&self) -> Result<Status, Error> {
        let output = self.runner.run(
            &self.root,
            &strings(&[
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=all",
                "--renames",
                "--",
            ]),
            &[],
        )?;
        parse_status(&expect_success(output, "read the project status")?)
    }

    /// Stage and commit only `paths`. The message is always an argument to `-m`, never an option.
    pub fn commit(&self, message: &str, paths: &[PathBuf]) -> Result<String, Error> {
        if paths.is_empty() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Choose at least one file to commit",
            ));
        }
        let mut list = strings(&[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ]);
        list.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
        let output = self.runner.run(&self.root, &list, &[])?;
        let existing = expect_success(output, "find the selected files")?;
        let existing: Vec<OsString> = existing
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(path_from_bytes)
            .collect();
        if !existing.is_empty() {
            let mut add = strings(&["add", "--all", "--"]);
            add.extend(existing);
            let output = self.runner.run(&self.root, &add, &[])?;
            expect_success(output, "stage the selected files")?;
        }

        let identity = self.identity_config()?;
        let mut commit = strings(&[
            "commit",
            "--only",
            "--no-verify",
            "--no-gpg-sign",
            "--no-status",
            "--quiet",
            "-m",
            message,
            "--",
        ]);
        commit.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
        let output = self.runner.run(&self.root, &commit, &identity)?;
        expect_success(output, "commit the selected files")?;
        self.log(None, 1)?
            .into_iter()
            .next()
            .map(|commit| commit.id)
            .ok_or_else(|| Error::invalid_output("Git committed but HEAD has no commit"))
    }

    pub fn log(&self, path: Option<&Path>, limit: usize) -> Result<Vec<Commit>, Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut args = strings(&[
            "log",
            "-z",
            "--format=%H%x00%an%x00%at%x00%s",
            "--no-color",
        ]);
        args.push(OsString::from(format!("--max-count={limit}")));
        args.push(OsString::from("--"));
        if let Some(path) = path {
            args.push(path.as_os_str().to_os_string());
        }
        let output = self.runner.run(&self.root, &args, &[])?;
        if !output.status.success() && self.is_unborn()? {
            return Ok(Vec::new());
        }
        parse_log(&expect_success(output, "read the project history")?)
    }

    pub fn diff(&self, target: DiffTarget<'_>) -> Result<Diff, Error> {
        let mut args = match target {
            DiffTarget::File(path) => {
                let base = match self.head()? {
                    Some(head) => head,
                    None => self.empty_tree()?,
                };
                let mut args = strings(&["diff"]);
                args.push(OsString::from(base));
                args.push(OsString::from("--"));
                args.push(path.as_os_str().to_os_string());
                args
            }
            DiffTarget::Commit(commit) => {
                let commit = self.resolve_commit(commit)?;
                let base = self.first_parent(&commit)?;
                let mut args = strings(&["diff"]);
                args.push(OsString::from(base));
                args.push(OsString::from(commit));
                args.push(OsString::from("--"));
                args
            }
        };
        let common = strings(&[
            "--patch-with-raw",
            "-z",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
            "--no-abbrev",
            "--ignore-submodules=all",
        ]);
        args.splice(1..1, common);
        let output = self.runner.run(&self.root, &args, &[])?;
        parse_diff(&expect_success(output, "read the changes")?)
    }

    pub fn blame(&self, file: &Path) -> Result<Vec<BlameLine>, Error> {
        let mut args = strings(&["blame", "--line-porcelain", "--no-textconv", "--"]);
        args.push(file.as_os_str().to_os_string());
        let output = self.runner.run(&self.root, &args, &[])?;
        parse_blame(&expect_success(output, "read the line history")?)
    }

    pub fn content_at(&self, file: &Path, commit: &str) -> Result<Vec<u8>, Error> {
        let commit = self.resolve_commit(commit)?;
        self.content_at_resolved(file, &commit)
    }

    fn content_at_resolved(&self, file: &Path, commit: &str) -> Result<Vec<u8>, Error> {
        let mut object = OsString::from(commit);
        object.push(":");
        object.push(file.as_os_str());
        let mut args = strings(&["cat-file", "blob"]);
        args.push(object);
        let output = self.runner.run(&self.root, &args, &[])?;
        expect_success(output, "read the file at that commit")
    }

    /// Restore one file from `commit`, first saving any present local state in a new stash.
    pub fn restore(&self, file: &Path, commit: &str) -> Result<Restore, Error> {
        let present_path = self.restore_path(file)?;
        let commit = self.resolve_commit(commit)?;
        let target = self.content_at_resolved(file, &commit)?;
        let before = self.stash_head()?;
        let identity = self.identity_config()?;
        let mut stash = strings(&[
            "stash",
            "push",
            "--include-untracked",
            "--quiet",
            "-m",
            "GT Beyond Studio backup before restore",
            "--",
        ]);
        stash.push(file.as_os_str().to_os_string());
        let output = self.runner.run(&self.root, &stash, &identity)?;
        expect_success(output, "save the present state before restore")?;
        let after = self.stash_head()?;
        let backup = if after != before { after } else { None };
        if backup.is_none() {
            let present = read_present_file(&present_path)?;
            if let Some(present) = present {
                if present != target && !self.present_in_head(file, &present)? {
                    return Err(restore_unsafe(
                        "Restore was refused because the present file is not saved in Git.",
                    ));
                }
            }
        }

        let mut restore = strings(&["restore", "--worktree", "--quiet"]);
        restore.push(OsString::from(format!("--source={commit}")));
        restore.push(OsString::from("--"));
        restore.push(file.as_os_str().to_os_string());
        let output = self.runner.run(&self.root, &restore, &[])?;
        if let Err(error) = expect_success(output, "restore the file") {
            let message = match &backup {
                Some(backup) => format!(
                    "{error} The present state is safe in stash commit {backup}"
                ),
                None => error.to_string(),
            };
            return Err(Problem {
                code: error.code,
                message,
            });
        }
        Ok(Restore { backup, commit })
    }

    fn present_in_head(&self, file: &Path, present: &[u8]) -> Result<bool, Error> {
        let Some(head) = self.head()? else {
            return Ok(false);
        };
        Ok(self
            .content_at_resolved(file, &head)
            .map(|saved| saved == present)
            .unwrap_or(false))
    }

    fn restore_path(&self, file: &Path) -> Result<PathBuf, Error> {
        let path = self.root.join(file);
        let mut ancestor = path.parent();
        while let Some(current) = ancestor {
            match fs::canonicalize(current) {
                Ok(resolved) => {
                    if !resolved.starts_with(&self.root) {
                        return Err(restore_unsafe(
                            "Restore was refused because the file leads outside the project.",
                        ));
                    }
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    ancestor = current.parent();
                }
                Err(error) => return Err(Error::io("resolve the restore path", error)),
            }
        }
        if fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(restore_unsafe(
                "Restore was refused because the present file is a link.",
            ));
        }
        Ok(path)
    }

    fn identity_config(&self) -> Result<Vec<OsString>, Error> {
        let author = self
            .runner
            .raw(&self.root, &strings(&["var", "GIT_AUTHOR_IDENT"]))?;
        let committer = self
            .runner
            .raw(&self.root, &strings(&["var", "GIT_COMMITTER_IDENT"]))?;
        if author.status.success() && committer.status.success() {
            Ok(Vec::new())
        } else {
            Ok(strings(&[
                "user.name=GT Beyond Studio",
                "user.email=gt-studio@localhost",
            ]))
        }
    }

    fn resolve_commit(&self, commit: &str) -> Result<String, Error> {
        let revision = format!("{commit}^{{commit}}");
        let output = self.runner.raw(
            &self.root,
            &strings(&["rev-parse", "--verify", "--end-of-options", &revision]),
        )?;
        parse_hash(&expect_success(output, "find that commit")?)
    }

    fn first_parent(&self, commit: &str) -> Result<String, Error> {
        let output = self.runner.raw(
            &self.root,
            &strings(&["rev-list", "--parents", "-n", "1", commit]),
        )?;
        let output = expect_success(output, "read the commit's first parent")?;
        let line = strip_line_ending(&output);
        let mut hashes = line.split(|byte| byte.is_ascii_whitespace());
        let Some(_) = hashes.next() else {
            return Err(Error::invalid_output("Git returned an empty commit parent record"));
        };
        match hashes.next() {
            Some(parent) if !parent.is_empty() => parse_hash(parent),
            _ => self.empty_tree(),
        }
    }

    fn head(&self) -> Result<Option<String>, Error> {
        let output = self.runner.raw(
            &self.root,
            &strings(&["rev-parse", "--verify", "--end-of-options", "HEAD^{commit}"]),
        )?;
        if !output.status.success() && self.is_unborn()? {
            return Ok(None);
        }
        parse_hash(&expect_success(output, "read HEAD")?).map(Some)
    }

    fn stash_head(&self) -> Result<Option<String>, Error> {
        let output = self.runner.raw(
            &self.root,
            &strings(&[
                "rev-parse",
                "--verify",
                "--end-of-options",
                "refs/stash^{commit}",
            ]),
        )?;
        if output.status.success() {
            return parse_hash(&output.stdout).map(Some);
        }
        let error = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if error.contains("unknown revision")
            || error.contains("ambiguous argument")
            || error.contains("needed a single revision")
        {
            Ok(None)
        } else {
            Err(process::git_failure("read the backup stash", &output))
        }
    }

    fn is_unborn(&self) -> Result<bool, Error> {
        let output = self.runner.run(
            &self.root,
            &strings(&["status", "--porcelain=v2", "-z", "--branch", "--"]),
            &[],
        )?;
        let output = expect_success(output, "check whether the repository is empty")?;
        Ok(output
            .split(|byte| *byte == 0)
            .any(|record| record == b"# branch.oid (initial)"))
    }

    fn empty_tree(&self) -> Result<String, Error> {
        let output = self.runner.run(&self.root, &strings(&["mktree"]), &[])?;
        parse_hash(&expect_success(output, "create an empty comparison tree")?)
    }
}

pub fn status(project: &Path, git: Option<&Path>) -> Result<Status, Problem> {
    open_with(project, git)?.status()
}

pub fn init(project: &Path, git: Option<&Path>) -> Result<InitOutcome, Problem> {
    let program = match git {
        Some(path) => path.to_path_buf(),
        None => find_git()?,
    };
    Git::init_using(project, program)
}

pub fn commit(
    project: &Path,
    git: Option<&Path>,
    message: &str,
    paths: &[PathBuf],
) -> Result<String, Problem> {
    validate_paths(paths)?;
    open_with(project, git)?.commit(message, paths)
}

pub fn log(
    project: &Path,
    git: Option<&Path>,
    path: Option<&Path>,
    limit: usize,
) -> Result<Vec<Commit>, Problem> {
    if let Some(path) = path {
        validate_path(path)?;
    }
    open_with(project, git)?.log(path, limit)
}

pub fn diff(
    project: &Path,
    git: Option<&Path>,
    target: DiffTarget<'_>,
) -> Result<Diff, Problem> {
    if let DiffTarget::File(path) = target {
        validate_path(path)?;
    }
    open_with(project, git)?.diff(target)
}

pub fn blame(project: &Path, git: Option<&Path>, file: &Path) -> Result<Vec<BlameLine>, Problem> {
    validate_path(file)?;
    open_with(project, git)?.blame(file)
}

pub fn content_at(
    project: &Path,
    git: Option<&Path>,
    file: &Path,
    commit: &str,
) -> Result<Vec<u8>, Problem> {
    validate_path(file)?;
    open_with(project, git)?.content_at(file, commit)
}

pub fn restore(
    project: &Path,
    git: Option<&Path>,
    file: &Path,
    commit: &str,
) -> Result<Restore, Problem> {
    validate_path(file)?;
    open_with(project, git)?.restore(file, commit)
}

fn open_with(project: &Path, git: Option<&Path>) -> Result<Git, Problem> {
    let program = match git {
        Some(path) => path.to_path_buf(),
        None => find_git()?,
    };
    Git::open_using(project, program)
}

fn validate_paths(paths: &[PathBuf]) -> Result<(), Problem> {
    for path in paths {
        validate_path(path)?;
    }
    Ok(())
}

fn validate_path(path: &Path) -> Result<(), Problem> {
    use std::path::Component;
    if path.as_os_str().is_empty()
        || path.components().any(|component| {
            matches!(
                component,
                Component::Prefix(_) | Component::RootDir | Component::ParentDir
            )
        })
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "Paths must be relative and stay inside the project",
        ));
    }
    Ok(())
}

fn canonical_project(project: &Path) -> Result<PathBuf, Error> {
    fs::canonicalize(project).map_err(|error| Error::io("open the project folder", error))
}

fn foreign_repository() -> Error {
    Error::new(
        ErrorKind::ForeignRepository,
        "This project does not have its own Git repository.",
    )
}

fn restore_unsafe(message: &str) -> Error {
    Error::new(ErrorKind::RestoreUnsafe, message)
}

fn read_present_file(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    const MAX_PRESENT: u64 = 64 * 1024 * 1024;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::io("inspect the present file", error)),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(restore_unsafe(
            "Restore was refused because the present file is not a regular file.",
        ));
    }
    if metadata.len() > MAX_PRESENT {
        return Err(restore_unsafe(
            "Restore was refused because the present file is too large to keep safely.",
        ));
    }
    let file = fs::File::open(path).map_err(|error| Error::io("read the present file", error))?;
    let mut bytes = Vec::with_capacity((metadata.len() as usize).min(8192));
    file.take(MAX_PRESENT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Error::io("read the present file", error))?;
    if bytes.len() as u64 > MAX_PRESENT {
        return Err(restore_unsafe(
            "Restore was refused because the present file grew too large to keep safely.",
        ));
    }
    Ok(Some(bytes))
}

fn own_repository(runner: &Runner, project: &Path) -> Result<Option<PathBuf>, Error> {
    let dotgit = project.join(".git");
    let metadata = match fs::symlink_metadata(&dotgit) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::io("inspect the project's .git folder", error)),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(foreign_repository());
    }
    let canonical_git = fs::canonicalize(&dotgit)
        .map_err(|error| Error::io("resolve the project's .git folder", error))?;
    if canonical_git.parent() != Some(project) {
        return Err(foreign_repository());
    }

    let config = dotgit.join("config");
    let config_metadata = fs::symlink_metadata(&config)
        .map_err(|error| Error::io("inspect the project's Git configuration", error))?;
    if config_metadata.file_type().is_symlink() || !config_metadata.is_file() {
        return Err(foreign_repository());
    }
    let mut config_args = strings(&["config", "--file"]);
    config_args.push(config.as_os_str().to_os_string());
    config_args.extend(strings(& [
        "--null",
        "--includes",
        "--get",
        "core.worktree",
    ]));
    let output = runner.raw(project, &config_args)?;
    if output.status.success() {
        return Err(foreign_repository());
    }
    if output.status.code() != Some(1) {
        return Err(process::git_failure("read the project's Git configuration", &output));
    }

    let mut pin = OsString::from("core.worktree=");
    pin.push(project);
    let pin = [pin];
    let output = runner.raw_with_config(
        project,
        &strings(&["rev-parse", "--show-toplevel"]),
        &pin,
    )?;
    if !output.status.success() {
        return Err(foreign_repository());
    }
    let root = PathBuf::from(text(strip_line_ending(&output.stdout)));
    if fs::canonicalize(&root).ok().as_deref() != Some(project) {
        return Err(foreign_repository());
    }
    let output = runner.raw_with_config(
        project,
        &strings(&["rev-parse", "--absolute-git-dir"]),
        &pin,
    )?;
    if !output.status.success() {
        return Err(foreign_repository());
    }
    let gitdir = PathBuf::from(text(strip_line_ending(&output.stdout)));
    if fs::canonicalize(&gitdir).ok().as_deref() != Some(canonical_git.as_path()) {
        return Err(foreign_repository());
    }
    Ok(Some(project.to_path_buf()))
}

fn missing_repository(runner: &Runner, project: &Path) -> Error {
    match discover(runner, project) {
        Ok(Some(_)) => foreign_repository(),
        Ok(None) => Error::new(
            ErrorKind::NotRepository,
            format!("{} is not a Git repository", project.display()),
        ),
        Err(error) => error,
    }
}

fn discover(runner: &Runner, project: &Path) -> Result<Option<PathBuf>, Error> {
    let output = runner.raw(project, &strings(&["rev-parse", "--show-toplevel"]))?;
    if output.status.success() {
        let path = String::from_utf8_lossy(strip_line_ending(&output.stdout)).into_owned();
        if path.is_empty() {
            return Err(Error::invalid_output("Git reported an empty repository root"));
        }
        return Ok(Some(PathBuf::from(path)));
    }
    let error = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    if error.contains("not a git repository") {
        Ok(None)
    } else {
        Err(process::git_failure("find the repository", &output))
    }
}

fn ensure_gitignore(root: &Path) -> Result<(), Error> {
    const MAX_IGNORE: u64 = 1024 * 1024;
    let path = root.join(".gitignore");
    let mut existing = Vec::new();
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    ".gitignore must be a regular file, not a link or directory",
                ));
            }
            if metadata.len() > MAX_IGNORE {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    ".gitignore is larger than 1 MiB; add build/ and .studio/ yourself",
                ));
            }
            let file = fs::File::open(&path).map_err(|error| Error::io("read .gitignore", error))?;
            file.take(MAX_IGNORE + 1)
                .read_to_end(&mut existing)
                .map_err(|error| Error::io("read .gitignore", error))?;
            if existing.len() as u64 > MAX_IGNORE {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    ".gitignore grew larger than 1 MiB while being read",
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::io("inspect .gitignore", error)),
    }

    let mut additions = String::new();
    for rule in ["build/", ".studio/"] {
        let present = existing.split(|byte| *byte == b'\n').any(|line| {
            line == rule.as_bytes()
                || line.strip_suffix(b"\r").unwrap_or(line) == rule.as_bytes()
        });
        if !present {
            if !existing.is_empty()
                && !existing.ends_with(b"\n")
                && additions.is_empty()
            {
                additions.push('\n');
            }
            additions.push_str(rule);
            additions.push('\n');
        }
    }
    if additions.is_empty() {
        return Ok(());
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(additions.as_bytes()))
        .map_err(|error| Error::io("update .gitignore", error))
}

fn parse_status(bytes: &[u8]) -> Result<Status, Error> {
    let mut records = bytes.split(|byte| *byte == 0).filter(|record| !record.is_empty());
    let mut entries = Vec::new();
    while let Some(record) = records.next() {
        if record.starts_with(b"#") {
            continue;
        }
        match record.first() {
            Some(b'?') | Some(b'!') => {
                let code = record[0];
                entries.push(StatusEntry {
                    path: text(record.get(2..).ok_or_else(|| {
                        Error::invalid_output("Git status has a short untracked record")
                    })?),
                    original_path: None,
                    index: StatusCode::Unmodified,
                    worktree: StatusCode::from_code(code),
                });
            }
            Some(b'1') => {
                let (index, worktree) = status_xy(record)?;
                entries.push(StatusEntry {
                    path: text(after_spaces(record, 8)?),
                    original_path: None,
                    index,
                    worktree,
                });
            }
            Some(b'u') => {
                let (index, worktree) = status_xy(record)?;
                entries.push(StatusEntry {
                    path: text(after_spaces(record, 10)?),
                    original_path: None,
                    index,
                    worktree,
                });
            }
            Some(b'2') => {
                let (index, worktree) = status_xy(record)?;
                let path = text(after_spaces(record, 9)?);
                let original = records.next().ok_or_else(|| {
                    Error::invalid_output("Git status rename has no original path")
                })?;
                entries.push(StatusEntry {
                    path,
                    original_path: Some(text(original)),
                    index,
                    worktree,
                });
            }
            _ => return Err(Error::invalid_output("Git status returned an unknown record")),
        }
    }
    Ok(Status { entries })
}

fn status_xy(record: &[u8]) -> Result<(StatusCode, StatusCode), Error> {
    if record.len() < 4 || record[1] != b' ' {
        return Err(Error::invalid_output("Git status has a short status record"));
    }
    Ok((
        StatusCode::from_code(record[2]),
        StatusCode::from_code(record[3]),
    ))
}

fn after_spaces(record: &[u8], count: usize) -> Result<&[u8], Error> {
    let mut offset = 0;
    for _ in 0..count {
        let space = record
            .get(offset..)
            .and_then(|rest| rest.iter().position(|byte| *byte == b' '))
            .ok_or_else(|| Error::invalid_output("Git status record has too few fields"))?;
        offset += space + 1;
    }
    record
        .get(offset..)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| Error::invalid_output("Git status record has an empty path"))
}

fn parse_log(bytes: &[u8]) -> Result<Vec<Commit>, Error> {
    let mut fields = bytes.split(|byte| *byte == 0).peekable();
    let mut commits = Vec::new();
    while let Some(id) = fields.next() {
        if id.is_empty() && fields.peek().is_none() {
            break;
        }
        let author = fields
            .next()
            .ok_or_else(|| Error::invalid_output("Git log ended after a commit id"))?;
        let date = fields
            .next()
            .ok_or_else(|| Error::invalid_output("Git log ended before a commit date"))?;
        let subject = fields
            .next()
            .ok_or_else(|| Error::invalid_output("Git log ended before a commit subject"))?;
        commits.push(Commit {
            id: text(id),
            author: text(author),
            date: text(date).parse().map_err(|_| {
                Error::invalid_output("Git log returned a non-numeric commit date")
            })?,
            subject: text(subject),
        });
    }
    Ok(commits)
}

struct RawFile {
    path: String,
    original_path: Option<String>,
    change: StatusCode,
}

const MAX_DIFF_HUNKS: usize = 10_000;
const MAX_DIFF_LINES: usize = 100_000;

#[derive(Default)]
struct DiffBudget {
    hunks: usize,
    lines: usize,
    truncated: bool,
}

fn parse_diff(bytes: &[u8]) -> Result<Diff, Error> {
    if bytes.is_empty() {
        return Ok(Diff {
            files: Vec::new(),
            truncated: false,
        });
    }
    let mut cursor = 0;
    let mut raw_files = Vec::new();
    loop {
        let record = take_nul(bytes, &mut cursor)?;
        if record.is_empty() {
            break;
        }
        if record.first() != Some(&b':') {
            return Err(Error::invalid_output("Git diff raw record does not start with ':'"));
        }
        let separator = record
            .iter()
            .rposition(|byte| *byte == b' ')
            .ok_or_else(|| Error::invalid_output("Git diff raw record has no status"))?;
        let status = record
            .get(separator + 1..)
            .filter(|status| !status.is_empty())
            .ok_or_else(|| Error::invalid_output("Git diff raw record has an empty status"))?;
        let change = StatusCode::from_code(status[0]);
        let first = take_nul(bytes, &mut cursor)?;
        let (path, original_path) = if matches!(status[0], b'R' | b'C') {
            let second = take_nul(bytes, &mut cursor)?;
            (text(second), Some(text(first)))
        } else {
            (text(first), None)
        };
        raw_files.push(RawFile {
            path,
            original_path,
            change,
        });
    }

    let sections = patch_sections(&bytes[cursor..]);
    if sections.len() != raw_files.len() {
        return Err(Error::invalid_output(format!(
            "Git diff returned {} raw files but {} patch sections",
            raw_files.len(),
            sections.len()
        )));
    }
    let mut files = Vec::with_capacity(raw_files.len());
    let mut budget = DiffBudget::default();
    for (raw, section) in raw_files.into_iter().zip(sections) {
        let mut file = FileDiff {
            path: raw.path,
            original_path: raw.original_path,
            change: raw.change,
            binary: false,
            hunks: Vec::new(),
        };
        let cut = parse_patch_section(section, &mut file, &mut budget)?;
        files.push(file);
        if cut {
            return Ok(Diff {
                files,
                truncated: true,
            });
        }
    }
    Ok(Diff {
        files,
        truncated: budget.truncated,
    })
}

fn take_nul<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], Error> {
    let rest = bytes
        .get(*cursor..)
        .ok_or_else(|| Error::invalid_output("Git diff ended outside its output"))?;
    let end = rest
        .iter()
        .position(|byte| *byte == 0)
        .ok_or_else(|| Error::invalid_output("Git diff ended inside a NUL-delimited field"))?;
    *cursor += end + 1;
    Ok(&rest[..end])
}

fn patch_sections(patch: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in patch.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"diff --git ")
            || line.starts_with(b"diff --combined ")
            || line.starts_with(b"diff --cc ")
        {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let end = starts.get(index + 1).copied().unwrap_or(patch.len());
            &patch[*start..end]
        })
        .collect()
}

fn parse_patch_section(
    section: &[u8],
    file: &mut FileDiff,
    budget: &mut DiffBudget,
) -> Result<bool, Error> {
    let mut current: Option<Hunk> = None;
    let mut old_next = 0;
    let mut new_next = 0;
    for raw_line in section.split_inclusive(|byte| *byte == b'\n') {
        let line = strip_line_ending(raw_line);
        if line.starts_with(b"@@ ") {
            if budget.hunks >= MAX_DIFF_HUNKS {
                budget.truncated = true;
                if let Some(hunk) = current.take() {
                    file.hunks.push(hunk);
                }
                return Ok(true);
            }
            if let Some(hunk) = current.take() {
                file.hunks.push(hunk);
            }
            let (old_start, old_lines, new_start, new_lines, heading) = parse_hunk_header(line)?;
            budget.hunks += 1;
            old_next = old_start;
            new_next = new_start;
            current = Some(Hunk {
                old_start,
                old_lines,
                new_start,
                new_lines,
                section: heading,
                lines: Vec::new(),
            });
            continue;
        }
        if line.starts_with(b"Binary files ") || line.starts_with(b"GIT binary patch") {
            file.binary = true;
            continue;
        }
        if current.is_none() {
            continue;
        }
        let Some((&prefix, content)) = line.split_first() else {
            continue;
        };
        if !matches!(prefix, b' ' | b'+' | b'-' | b'\\') {
            continue;
        }
        if budget.lines >= MAX_DIFF_LINES {
            budget.truncated = true;
            if let Some(hunk) = current.take() {
                file.hunks.push(hunk);
            }
            return Ok(true);
        }
        let Some(hunk) = current.as_mut() else {
            continue;
        };
        budget.lines += 1;
        let (kind, old_line, new_line) = match prefix {
            b' ' => {
                let lines = (Some(old_next), Some(new_next));
                old_next += 1;
                new_next += 1;
                (DiffLineKind::Context, lines.0, lines.1)
            }
            b'+' => {
                let line = Some(new_next);
                new_next += 1;
                (DiffLineKind::Addition, None, line)
            }
            b'-' => {
                let line = Some(old_next);
                old_next += 1;
                (DiffLineKind::Deletion, line, None)
            }
            b'\\' => (DiffLineKind::NoNewline, None, None),
            _ => continue,
        };
        hunk.lines.push(DiffLine {
            kind,
            old_line,
            new_line,
            text: if kind == DiffLineKind::NoNewline {
                text(line)
            } else {
                text(content)
            },
        });
    }
    if let Some(hunk) = current {
        file.hunks.push(hunk);
    }
    Ok(false)
}

fn parse_hunk_header(line: &[u8]) -> Result<(u64, u64, u64, u64, String), Error> {
    let line = String::from_utf8_lossy(line);
    let rest = line
        .strip_prefix("@@ -")
        .ok_or_else(|| Error::invalid_output("Git diff returned an invalid hunk header"))?;
    let old_end = rest
        .find(" +")
        .ok_or_else(|| Error::invalid_output("Git diff hunk has no new range"))?;
    let (old_start, old_lines) = parse_hunk_range(&rest[..old_end])?;
    let rest = &rest[old_end + 2..];
    let new_end = rest
        .find(" @@")
        .ok_or_else(|| Error::invalid_output("Git diff hunk has no closing @@"))?;
    let (new_start, new_lines) = parse_hunk_range(&rest[..new_end])?;
    let section = rest[new_end + 3..].strip_prefix(' ').unwrap_or(&rest[new_end + 3..]);
    Ok((old_start, old_lines, new_start, new_lines, section.to_string()))
}

fn parse_hunk_range(range: &str) -> Result<(u64, u64), Error> {
    let (start, count) = range
        .split_once(',')
        .map(|(start, count)| (start, Some(count)))
        .unwrap_or((range, None));
    let start = start
        .parse()
        .map_err(|_| Error::invalid_output("Git diff hunk has an invalid start line"))?;
    let count = count
        .unwrap_or("1")
        .parse()
        .map_err(|_| Error::invalid_output("Git diff hunk has an invalid line count"))?;
    Ok((start, count))
}

fn parse_blame(bytes: &[u8]) -> Result<Vec<BlameLine>, Error> {
    struct Pending {
        commit: String,
        line: u64,
        author: Option<String>,
        date: Option<i64>,
        subject: Option<String>,
    }

    let mut pending: Option<Pending> = None;
    let mut lines = Vec::new();
    for raw_line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let line = strip_line_ending(raw_line);
        if let Some(content) = line.strip_prefix(b"\t") {
            let current = pending
                .take()
                .ok_or_else(|| Error::invalid_output("Git blame line has no commit header"))?;
            lines.push(BlameLine {
                line: current.line,
                commit: current.commit,
                author: current.author.ok_or_else(|| {
                    Error::invalid_output("Git blame line has no author")
                })?,
                date: current.date.ok_or_else(|| {
                    Error::invalid_output("Git blame line has no author date")
                })?,
                subject: current.subject.ok_or_else(|| {
                    Error::invalid_output("Git blame line has no subject")
                })?,
                text: text(content),
            });
            continue;
        }
        if let Some((commit, line_number)) = blame_header(line) {
            if pending.is_some() {
                return Err(Error::invalid_output("Git blame header has no content line"));
            }
            pending = Some(Pending {
                commit,
                line: line_number,
                author: None,
                date: None,
                subject: None,
            });
            continue;
        }
        let Some(current) = pending.as_mut() else {
            if line.is_empty() {
                continue;
            }
            return Err(Error::invalid_output("Git blame returned an unknown record"));
        };
        if let Some(author) = line.strip_prefix(b"author ") {
            current.author = Some(text(author));
        } else if let Some(date) = line.strip_prefix(b"author-time ") {
            current.date = Some(text(date).parse().map_err(|_| {
                Error::invalid_output("Git blame returned a non-numeric author date")
            })?);
        } else if let Some(subject) = line.strip_prefix(b"summary ") {
            current.subject = Some(text(subject));
        }
    }
    if pending.is_some() {
        return Err(Error::invalid_output("Git blame ended before a content line"));
    }
    Ok(lines)
}

fn blame_header(line: &[u8]) -> Option<(String, u64)> {
    let mut fields = line.split(|byte| *byte == b' ').filter(|field| !field.is_empty());
    let id = fields.next()?;
    let id = id.strip_prefix(b"^").unwrap_or(id);
    if !matches!(id.len(), 40 | 64) || !id.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let _original_line = text(fields.next()?).parse::<u64>().ok()?;
    let final_line = text(fields.next()?).parse::<u64>().ok()?;
    Some((text(id), final_line))
}

fn parse_hash(bytes: &[u8]) -> Result<String, Error> {
    let hash = String::from_utf8_lossy(bytes).trim().to_string();
    if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Error::invalid_output(format!(
            "Git returned an invalid commit id: {hash}"
        )));
    }
    Ok(hash)
}

fn strip_line_ending(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(bytes.to_vec())
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> OsString {
    OsString::from(text(bytes))
}
