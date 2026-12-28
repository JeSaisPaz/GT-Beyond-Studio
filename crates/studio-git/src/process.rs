use crate::{Error, ErrorKind, Problem};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

const MAX_STDOUT: usize = 64 * 1024 * 1024;
const MAX_STDERR: usize = 1024 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const PIPE_TIMEOUT: Duration = Duration::from_secs(2);
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub(crate) struct Runner {
    git: PathBuf,
    hooks: HookDirectory,
    safe_path: OsString,
    worktree: Option<PathBuf>,
}

impl Runner {
    pub(crate) fn new(git: PathBuf) -> Result<Self, Error> {
        let safe_path = safe_path(&git);
        Ok(Self {
            git,
            hooks: HookDirectory::new()?,
            safe_path,
            worktree: None,
        })
    }

    pub(crate) fn pin_worktree(&mut self, worktree: &Path) {
        self.worktree = Some(worktree.to_path_buf());
    }

    /// Run without discovering repository config. This is only for discovery and `git config`.
    pub(crate) fn raw(&self, dir: &Path, args: &[OsString]) -> Result<Output, Error> {
        self.execute(dir, args, &[])
    }

    pub(crate) fn raw_with_config(
        &self,
        dir: &Path,
        args: &[OsString],
        config: &[OsString],
    ) -> Result<Output, Error> {
        self.execute(dir, args, config)
    }

    /// Run with every configured filter and protocol neutralized, plus caller-specific config.
    pub(crate) fn run(
        &self,
        dir: &Path,
        args: &[OsString],
        extra_config: &[OsString],
    ) -> Result<Output, Error> {
        let mut config = self.safe_repository_config(dir)?;
        config.extend_from_slice(extra_config);
        self.execute(dir, args, &config)
    }

    fn safe_repository_config(&self, dir: &Path) -> Result<Vec<OsString>, Error> {
        let output = self.raw(
            dir,
            &strings(&[
                "config",
                "--null",
                "--get-regexp",
                "^(filter|protocol)\\.",
            ]),
        )?;
        if !output.status.success() && output.status.code() != Some(1) {
            return Err(git_failure("read its configuration", &output));
        }

        let mut filters = BTreeSet::new();
        let mut protocols = BTreeSet::new();
        for record in output.stdout.split(|byte| *byte == 0).filter(|r| !r.is_empty()) {
            let Some(newline) = record.iter().position(|byte| *byte == b'\n') else {
                return Err(Error::invalid_output("Git configuration record has no key separator"));
            };
            let key = String::from_utf8_lossy(&record[..newline]);
            let lower = key.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("filter.") {
                for suffix in [".clean", ".smudge", ".process"] {
                    if let Some(driver) = rest.strip_suffix(suffix) {
                        filters.insert(key[7..7 + driver.len()].to_string());
                    }
                }
            } else if let Some(driver) = lower
                .strip_prefix("protocol.")
                .and_then(|rest| rest.strip_suffix(".allow"))
            {
                protocols.insert(key[9..9 + driver.len()].to_string());
            }
        }

        let mut config = Vec::new();
        for driver in filters {
            // Git for Windows supplies cat in its own usr/bin. safe_path excludes the project,
            // so a downloaded cat.exe or a shell startup file cannot be picked up instead.
            config.push(OsString::from(format!("filter.{driver}.clean=cat")));
            config.push(OsString::from(format!("filter.{driver}.smudge=cat")));
            config.push(OsString::from(format!("filter.{driver}.process=")));
            config.push(OsString::from(format!("filter.{driver}.required=false")));
        }
        for protocol in protocols {
            config.push(OsString::from(format!("protocol.{protocol}.allow=never")));
        }
        Ok(config)
    }

    fn execute(
        &self,
        dir: &Path,
        args: &[OsString],
        extra_config: &[OsString],
    ) -> Result<Output, Error> {
        let mut command = Command::new(&self.git);
        command
            .arg("--no-pager")
            .arg("--no-replace-objects")
            .arg("-C")
            .arg(dir);
        for (key, value) in [
            ("core.fsmonitor", "false"),
            ("core.pager", ""),
            ("diff.external", ""),
            ("gc.auto", "0"),
            ("maintenance.auto", "false"),
            ("commit.gpgSign", "false"),
            ("tag.gpgSign", "false"),
            ("log.showSignature", "false"),
            ("status.submoduleSummary", "false"),
            ("submodule.recurse", "false"),
            ("diff.ignoreSubmodules", "all"),
            ("protocol.allow", "never"),
            ("init.defaultBranch", "main"),
        ] {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(&self.hooks.0);
        command.arg("-c").arg(hooks);
        for setting in extra_config {
            command.arg("-c").arg(setting);
        }
        if let Some(worktree) = &self.worktree {
            let mut setting = OsString::from("core.worktree=");
            setting.push(worktree);
            command.arg("-c").arg(setting);
        }
        command.args(args);
        configure_environment(&mut command, &self.safe_path);

        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| spawn_error(&self.git, error))?;
        read_process(&mut child, args.first())
    }
}

fn configure_environment(command: &mut Command, safe_path: &OsStr) {
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
        "GIT_INTERNAL_SUPER_PREFIX",
        "GIT_CEILING_DIRECTORIES",
        "GIT_DISCOVERY_ACROSS_FILESYSTEM",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_AUTHOR_DATE",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "GIT_COMMITTER_DATE",
        "GIT_EXTERNAL_DIFF",
        "GIT_DIFF_OPTS",
        "GIT_PAGER",
        "PAGER",
        "GIT_EDITOR",
        "EDITOR",
        "VISUAL",
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_EXEC_PATH",
        "GIT_GLOB_PATHSPECS",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_ICASE_PATHSPECS",
        "GIT_ATTR_SOURCE",
        "GIT_TRACE",
        "GIT_TRACE2",
        "GIT_TRACE2_EVENT",
        "GIT_TRACE_PERFORMANCE",
        "GIT_TRACE_SETUP",
        "BASH_ENV",
        "ENV",
    ] {
        command.env_remove(name);
    }
    command
        .env("PATH", safe_path)
        .env("LC_ALL", "C")
        .env("GIT_ADVICE", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_PROTOCOL_FROM_USER", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_REFLOG_ACTION", "GT Beyond Studio");
}

fn read_process(child: &mut Child, command: Option<&OsString>) -> Result<Output, Error> {
    let name = command
        .map(|arg| arg.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_string());
    let stdout = child.stdout.take().ok_or_else(|| {
        Error::invalid_output(format!("Git command '{name}' has no stdout pipe"))
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        Error::invalid_output(format!("Git command '{name}' has no stderr pipe"))
    })?;
    let (out_tx, out_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();
    spawn_reader(stdout, MAX_STDOUT, out_tx).map_err(|error| {
        let _ = child.kill();
        let _ = child.wait();
        Error::io("start a Git output reader", error)
    })?;
    spawn_reader(stderr, MAX_STDERR, err_tx).map_err(|error| {
        let _ = child.kill();
        let _ = child.wait();
        Error::io("start a Git error reader", error)
    })?;

    let deadline = Instant::now() + COMMAND_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::new(
                    ErrorKind::Git,
                    format!("Git command '{name}' took more than 30 seconds and was stopped"),
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::io("wait for Git", error));
            }
        }
    };
    let stdout = receive_pipe(out_rx, &name)?;
    let stderr = receive_pipe(err_rx, &name)?;
    if stdout.1 {
        return Err(Error::invalid_output(format!(
            "Git command '{name}' produced more than 64 MiB of output"
        )));
    }
    if stderr.1 {
        return Err(Error::invalid_output(format!(
            "Git command '{name}' produced more than 1 MiB of errors"
        )));
    }
    Ok(Output {
        status,
        stdout: stdout.0,
        stderr: stderr.0,
    })
}

type ReadResult = io::Result<(Vec<u8>, bool)>;

fn spawn_reader<R: Read + Send + 'static>(
    reader: R,
    limit: usize,
    sender: Sender<ReadResult>,
) -> io::Result<thread::JoinHandle<()>> {
    thread::Builder::new().spawn(move || {
        let _ = sender.send(read_bounded(reader, limit));
    })
}

fn read_bounded<R: Read>(mut reader: R, limit: usize) -> ReadResult {
    let mut bytes = Vec::with_capacity(8192.min(limit));
    let mut buffer = [0_u8; 8192];
    let mut overflow = false;
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok((bytes, overflow)),
            Ok(count) => {
                let remaining = limit.saturating_sub(bytes.len());
                let kept = remaining.min(count);
                bytes.extend_from_slice(&buffer[..kept]);
                if kept != count {
                    overflow = true;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

fn receive_pipe(
    receiver: mpsc::Receiver<ReadResult>,
    command: &str,
) -> Result<(Vec<u8>, bool), Error> {
    match receiver.recv_timeout(PIPE_TIMEOUT) {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(error)) => Err(Error::io("read Git output", error)),
        Err(RecvTimeoutError::Timeout) => Err(Error::new(
            ErrorKind::Git,
            format!("Git command '{command}' left an output pipe open"),
        )),
        Err(RecvTimeoutError::Disconnected) => Err(Error::invalid_output(format!(
            "Git command '{command}' output reader stopped unexpectedly"
        ))),
    }
}

pub(crate) fn expect_success(output: Output, operation: &str) -> Result<Vec<u8>, Error> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(git_failure(operation, &output))
    }
}

pub(crate) fn git_failure(operation: &str, output: &Output) -> Error {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let message = if detail.is_empty() {
        format!("Git could not {operation} ({})", output.status)
    } else {
        format!("Git could not {operation}: {detail}")
    };
    Error::new(ErrorKind::Git, message)
}

fn spawn_error(git: &Path, error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::NotFound {
        Error::new(ErrorKind::GitNotFound, git_not_found_message())
    } else {
        Error::new(
            ErrorKind::Io,
            format!("Could not start Git at {}: {error}", git.display()),
        )
    }
}

pub(crate) fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

struct HookDirectory(PathBuf);

impl HookDirectory {
    fn new() -> Result<Self, Error> {
        for _ in 0..100 {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "studio-git-no-hooks-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(Error::io("create an empty hook directory", error)),
            }
        }
        Err(Error::io(
            "create an empty hook directory",
            io::Error::new(io::ErrorKind::AlreadyExists, "too many temporary directories"),
        ))
    }
}

impl Drop for HookDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn find_git() -> Result<PathBuf, Problem> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            #[cfg(windows)]
            for name in ["git.exe", "git.cmd", "git.bat"] {
                candidates.push(directory.join(name));
            }
            #[cfg(not(windows))]
            candidates.push(directory.join("git"));
        }
    }
    #[cfg(windows)]
    {
        for variable in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
            if let Some(base) = std::env::var_os(variable) {
                let base = PathBuf::from(base).join("Git");
                candidates.push(base.join("cmd/git.exe"));
                candidates.push(base.join("bin/git.exe"));
            }
        }
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(base).join("Programs/Git");
            candidates.push(base.join("cmd/git.exe"));
            candidates.push(base.join("bin/git.exe"));
        }
    }
    locate_git(&candidates)
}

pub(crate) fn locate_git(candidates: &[PathBuf]) -> Result<PathBuf, Error> {
    for candidate in candidates {
        if !candidate.is_file() || !is_executable(candidate) {
            continue;
        }
        let works = Command::new(candidate)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if works {
            return Ok(candidate.clone());
        }
    }
    Err(Error::new(ErrorKind::GitNotFound, git_not_found_message()))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

fn git_not_found_message() -> String {
    "Git was not found. Install Git and make sure 'git' is on PATH, then try again.".to_string()
}

#[cfg(not(windows))]
fn safe_path(_git: &Path) -> OsString {
    OsString::from("/usr/bin:/bin")
}

#[cfg(windows)]
fn safe_path(git: &Path) -> OsString {
    let mut directories = Vec::new();
    if let Some(parent) = git.parent() {
        let root = if matches!(parent.file_name().and_then(OsStr::to_str), Some("cmd" | "bin")) {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        };
        for suffix in ["usr/bin", "mingw64/bin", "mingw32/bin", "cmd", "bin"] {
            directories.push(root.join(suffix));
        }
    }
    if let Some(system) = std::env::var_os("SystemRoot") {
        let system = PathBuf::from(system);
        directories.push(system.join("System32"));
        directories.push(system);
    }
    std::env::join_paths(directories).unwrap_or_else(|_| OsString::from("C:\\Windows\\System32"))
}
