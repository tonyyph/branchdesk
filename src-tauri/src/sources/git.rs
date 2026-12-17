//! Read-only Git context through the git CLI.
//!
//! - Structured argv, never a shell. Only the subcommands in `READ_ONLY`
//!   can run; anything else is refused before spawning.
//! - `GIT_OPTIONAL_LOCKS=0` stops `git status` and `diff.autoRefreshIndex=false`
//!   stops `git diff` from refreshing (writing) the index; fsmonitor, external diff drivers and textconv are disabled so no
//!   repository-configured program runs.
//! - Every call has a timeout and an output cap; hitting the cap is reported
//!   as truncation, never silently.
//! - Diff content is sanitized before it leaves this module: files with
//!   sensitive names keep only their path, other lines go through
//!   `sanitize::redact_line`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::domain::sanitize::{is_sensitive_file, redact_line};

/// The only git subcommands this module may run.
const READ_ONLY: &[&str] = &[
    "--version",
    "rev-parse",
    "status",
    "diff",
    "log",
    "rev-list",
    // only `cat-file blob <rev>:<path>` (see `blob_at`): reads one object
    "cat-file",
];

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// Raw patch bytes read per diff (staged or unstaged).
pub const PATCH_LIMIT: usize = 1024 * 1024;
/// Patch bytes kept per file.
pub const FILE_PATCH_LIMIT: usize = 64 * 1024;
pub const MAX_FILES: usize = 300;
pub const MAX_STATUS_ENTRIES: usize = 500;
pub const MAX_COMMITS: usize = 50;
const SMALL_OUTPUT: usize = 256 * 1024;
const STDERR_LIMIT: usize = 8 * 1024;

pub const SNAPSHOT_SCHEMA: u32 = 1;

// ---- errors ------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum GitError {
    /// No git executable found.
    NotFound(String),
    NotARepo(String),
    Timeout {
        command: String,
        after: Duration,
    },
    Failed {
        command: String,
        message: String,
    },
    /// A non-read-only subcommand was requested (programming error).
    Refused(String),
    Io(String),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(m) => write!(f, "git was not found ({m})"),
            Self::NotARepo(p) => write!(f, "{p} is not inside a Git repository"),
            Self::Timeout { command, after } => write!(
                f,
                "`git {command}` did not finish within {} s (is the repository busy or very large?)",
                after.as_secs()
            ),
            Self::Failed { command, message } => write!(f, "`git {command}` failed: {message}"),
            Self::Refused(c) => write!(f, "refused to run `git {c}`: not a read-only command"),
            Self::Io(m) => write!(f, "could not run git: {m}"),
        }
    }
}

impl GitError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "git_not_found",
            Self::NotARepo(_) => "not_a_repo",
            Self::Timeout { .. } => "git_timeout",
            Self::Failed { .. } => "git_failed",
            Self::Refused(_) => "git_refused",
            Self::Io(_) => "git_io",
        }
    }
}

// ---- runner --------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct GitRunner {
    pub git: PathBuf,
    pub timeout: Duration,
}

#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    /// The output cap was hit and the rest was discarded.
    pub truncated: bool,
}

impl GitRunner {
    /// `$BRANCHDESK_GIT`, else `git` on `PATH`, else the usual macOS locations.
    /// (Apps started from Finder get a short `PATH`.)
    pub fn discover() -> Result<Self, GitError> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = crate::harness::var_os("BRANCHDESK_GIT") {
            candidates.push(PathBuf::from(p));
        }
        if let Some(path) = std::env::var_os("PATH") {
            candidates.extend(std::env::split_paths(&path).map(|d| d.join("git")));
        }
        for p in [
            "/opt/homebrew/bin/git",
            "/usr/local/bin/git",
            "/usr/bin/git",
        ] {
            candidates.push(PathBuf::from(p));
        }
        candidates
            .into_iter()
            .find(|p| p.is_file())
            .map(|git| Self {
                git,
                timeout: DEFAULT_TIMEOUT,
            })
            .ok_or_else(|| {
                GitError::NotFound(
                    "looked in $BRANCHDESK_GIT, PATH, /opt/homebrew/bin, /usr/local/bin, /usr/bin"
                        .into(),
                )
            })
    }

    pub fn with_git(git: impl Into<PathBuf>) -> Self {
        Self {
            git: git.into(),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Runs a read-only git command in `cwd`, reading at most `limit` bytes.
    pub fn run(&self, cwd: &Path, args: &[&str], limit: usize) -> Result<Output, GitError> {
        let sub = args.first().copied().unwrap_or_default();
        let label = args.iter().take(2).copied().collect::<Vec<_>>().join(" ");
        if !READ_ONLY.contains(&sub) {
            return Err(GitError::Refused(sub.to_owned()));
        }
        // these make cat-file run repository-configured programs
        if sub == "cat-file"
            && args
                .iter()
                .any(|a| a.starts_with("--textconv") || a.starts_with("--filters"))
        {
            return Err(GitError::Refused(label));
        }
        let mut cmd = Command::new(&self.git);
        cmd.args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.quotepath=off",
            "-c",
            "color.ui=never",
            "-c",
            "core.pager=cat",
            // `git diff` otherwise rewrites the index to refresh stat info,
            // even with GIT_OPTIONAL_LOCKS=0 (observed with git 2.49)
            "-c",
            "diff.autoRefreshIndex=false",
            "--no-pager",
        ])
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        for v in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_NAMESPACE",
            "GIT_EXTERNAL_DIFF",
        ] {
            cmd.env_remove(v);
        }
        cmd.env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .env("LC_ALL", "C");

        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::NotFound(self.git.display().to_string()),
            _ => GitError::Io(e.to_string()),
        })?;
        let mut out = child.stdout.take().expect("piped");
        let mut err = child.stderr.take().expect("piped");
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 64 * 1024];
            let mut truncated = false;
            loop {
                match out.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let room = limit.saturating_sub(buf.len());
                        buf.extend_from_slice(&chunk[..n.min(room)]);
                        if n > room {
                            truncated = true;
                            break; // dropping the pipe makes git stop (SIGPIPE)
                        }
                    }
                }
            }
            (buf, truncated)
        });
        let err_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut err).take(STDERR_LIMIT as u64).read_to_end(&mut buf);
            // drain the rest so git never blocks on a full stderr pipe
            let _ = std::io::copy(&mut err, &mut std::io::sink());
            buf
        });

        let deadline = Instant::now() + self.timeout;
        let status = loop {
            match child.try_wait().map_err(|e| GitError::Io(e.to_string()))? {
                Some(st) => break st,
                None if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(GitError::Timeout {
                        command: label,
                        after: self.timeout,
                    });
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let (stdout, truncated) = reader.join().unwrap_or_default();
        let stderr = err_reader.join().unwrap_or_default();
        if !status.success() && !truncated {
            let msg = String::from_utf8_lossy(&stderr);
            let first = msg
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("no details")
                .trim();
            if first.contains("not a git repository") {
                return Err(GitError::NotARepo(cwd.display().to_string()));
            }
            return Err(GitError::Failed {
                command: label,
                message: first.chars().take(300).collect(),
            });
        }
        Ok(Output { stdout, truncated })
    }

    fn text(&self, cwd: &Path, args: &[&str]) -> Result<String, GitError> {
        let o = self.run(cwd, args, SMALL_OUTPUT)?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    }

    pub fn version(&self) -> Result<String, GitError> {
        Ok(self
            .text(Path::new("/"), &["--version"])?
            .trim()
            .trim_start_matches("git version ")
            .to_owned())
    }
}

// ---- single objects (change review) -------------------------------------------------

/// The content of `path` at `rev` (a commit id), at most `limit` bytes.
/// `Ok(None)` when the path does not exist at that revision.
pub fn blob_at(
    git: &GitRunner,
    root: &Path,
    rev: &str,
    path: &str,
    limit: usize,
) -> Result<Option<Output>, GitError> {
    if rev.is_empty() || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GitError::Refused(format!("cat-file {rev}")));
    }
    let spec = format!("{rev}:{path}");
    match git.run(root, &["cat-file", "blob", &spec], limit) {
        Ok(o) => Ok(Some(o)),
        // "path ... does not exist in ..." / "Not a valid object name"
        Err(GitError::Failed { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The current HEAD commit id, `None` before the first commit.
pub fn head_oid(git: &GitRunner, root: &Path) -> Result<Option<String>, GitError> {
    match git.text(root, &["rev-parse", "-q", "--verify", "HEAD^{commit}"]) {
        Ok(t) => Ok(Some(t.trim().to_owned()).filter(|s| !s.is_empty())),
        Err(GitError::Failed { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The newest stash entry's id, `None` when there is no stash.
pub fn stash_oid(git: &GitRunner, root: &Path) -> Result<Option<String>, GitError> {
    match git.text(root, &["rev-parse", "-q", "--verify", "refs/stash"]) {
        Ok(t) => Ok(Some(t.trim().to_owned()).filter(|s| !s.is_empty())),
        Err(GitError::Failed { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Every stash entry's id (newest first), from the stash reflog.
pub fn stash_list(git: &GitRunner, root: &Path) -> Result<Vec<String>, GitError> {
    match git.text(
        root,
        &[
            "log",
            "-g",
            "--no-show-signature",
            "--format=%H",
            "refs/stash",
            "--",
        ],
    ) {
        Ok(t) => Ok(t
            .lines()
            .map(str::to_owned)
            .filter(|l| !l.is_empty())
            .collect()),
        Err(GitError::Failed { .. }) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// A commit's subject line, redacted and cut to 200 characters.
pub fn commit_subject(git: &GitRunner, root: &Path, oid: &str) -> Result<String, GitError> {
    let t = git.text(
        root,
        &["log", "-1", "--no-show-signature", "--format=%s", oid, "--"],
    )?;
    let (s, _) = redact_line(t.trim());
    Ok(s.chars().take(200).collect())
}

/// `ancestor` is reachable from `rev` (both commit ids).
pub fn is_ancestor(
    git: &GitRunner,
    root: &Path,
    ancestor: &str,
    rev: &str,
) -> Result<bool, GitError> {
    let range = format!("{rev}..{ancestor}");
    let t = git.text(root, &["rev-list", "--count", &range, "--"])?;
    Ok(t.trim() == "0")
}

/// `git status` entries only (porcelain v2), for the change recorder's tick.
pub fn status_entries(git: &GitRunner, root: &Path) -> Result<ParsedStatus, GitError> {
    let out = git.run(
        root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
        SMALL_OUTPUT * 4,
    )?;
    Ok(parse_status(&out.stdout))
}

// ---- snapshot model ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoInfo {
    /// Top level of the working tree.
    pub root: String,
    /// Folder name, for display.
    pub name: String,
    pub git_dir: String,
    /// A linked worktree (`git worktree add`), not the main checkout.
    pub worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeadInfo {
    /// None before the first commit.
    pub oid: Option<String>,
    pub short: Option<String>,
    /// None when detached.
    pub branch: Option<String>,
    pub detached: bool,
    /// The branch has no commit yet.
    pub unborn: bool,
    pub subject: Option<String>,
    pub committed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Upstream {
    pub name: String,
    pub ahead: i64,
    pub behind: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Busy {
    /// `index.lock` exists: another git process is (or was) writing.
    pub index_lock: bool,
    /// merge | rebase | cherry-pick | revert | bisect
    pub operation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusEntry {
    pub path: String,
    pub old_path: Option<String>,
    /// changed | renamed | unmerged | untracked
    pub kind: String,
    /// Porcelain v2 XY: index then worktree (`.` = unchanged).
    pub index: String,
    pub worktree: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StatusCounts {
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub conflicted: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hunk {
    pub header: String,
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    /// The hunk as in the patch (header line included), sanitized.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    /// added | deleted | modified | renamed | copied | mode
    pub change: String,
    /// None for binary files.
    pub added: Option<u64>,
    pub deleted: Option<u64>,
    pub binary: bool,
    pub hunks: Vec<Hunk>,
    /// Some hunks were cut by the per-file or total limit.
    pub truncated: bool,
    /// Content not stored, with the reason (sensitive file name, private key).
    pub withheld: Option<String>,
    /// Lines whose value was redacted.
    pub redacted_lines: usize,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DiffSnapshot {
    pub files: Vec<FileDiff>,
    /// Files beyond `MAX_FILES` (counted, not listed).
    pub files_omitted: usize,
    /// The raw patch hit `PATCH_LIMIT`; later files have no hunks.
    pub patch_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitSnapshot {
    pub schema: u32,
    pub git_version: String,
    pub repo: RepoInfo,
    pub head: HeadInfo,
    pub upstream: Option<Upstream>,
    pub busy: Busy,
    pub counts: StatusCounts,
    pub status: Vec<StatusEntry>,
    pub status_truncated: bool,
    pub staged: DiffSnapshot,
    pub unstaged: DiffSnapshot,
    /// Things the reader should know (busy repo, limits hit, untracked content).
    pub warnings: Vec<String>,
}

// ---- capture -------------------------------------------------------------------------

/// Resolves `path` to its repository (top level, git dir, worktree?).
pub fn repo_info(git: &GitRunner, path: &Path) -> Result<RepoInfo, GitError> {
    if !path.is_dir() {
        return Err(GitError::NotARepo(path.display().to_string()));
    }
    let out = git.text(
        path,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    let mut lines = out.lines();
    let (Some(root), Some(git_dir), Some(common)) = (lines.next(), lines.next(), lines.next())
    else {
        // bare repositories have no top level
        return Err(GitError::NotARepo(path.display().to_string()));
    };
    let canon = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    let name = Path::new(root)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_owned());
    Ok(RepoInfo {
        root: root.to_owned(),
        name,
        git_dir: git_dir.to_owned(),
        worktree: canon(git_dir) != canon(common),
    })
}

/// Reads branch/HEAD/status and the staged and unstaged diff. Read-only.
pub fn capture(git: &GitRunner, path: &Path) -> Result<GitSnapshot, GitError> {
    let repo = repo_info(git, path)?;
    let root = PathBuf::from(&repo.root);
    let mut warnings = Vec::new();

    let git_dir = PathBuf::from(&repo.git_dir);
    let busy = Busy {
        index_lock: git_dir.join("index.lock").exists(),
        operation: [
            ("MERGE_HEAD", "merge"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
            ("BISECT_LOG", "bisect"),
        ]
        .iter()
        .find(|(f, _)| git_dir.join(f).exists())
        .map(|(_, op)| (*op).to_owned()),
    };
    if busy.index_lock {
        warnings.push(
            "Another Git process holds index.lock; status and the staged diff may be mid-change."
                .into(),
        );
    }
    if let Some(op) = &busy.operation {
        warnings.push(format!("A {op} is in progress in this repository."));
    }

    let status_out = git.run(
        &root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=normal",
        ],
        SMALL_OUTPUT * 4,
    )?;
    let parsed = parse_status(&status_out.stdout);
    let mut status = parsed.entries;
    let status_truncated = status_out.truncated || status.len() > MAX_STATUS_ENTRIES;
    let counts = count(&status);
    status.truncate(MAX_STATUS_ENTRIES);
    if status_truncated {
        warnings.push(format!(
            "Status lists the first {MAX_STATUS_ENTRIES} entries only."
        ));
    }

    let unborn = parsed.oid.is_none();
    let mut head = HeadInfo {
        oid: parsed.oid.clone(),
        short: None,
        branch: parsed.branch.clone(),
        detached: parsed.branch.is_none(),
        unborn,
        subject: None,
        committed_at: None,
    };
    if let Some(oid) = &parsed.oid {
        let log = git.text(
            &root,
            &[
                "log",
                "-1",
                "--no-show-signature",
                "--format=%h%x1f%cI%x1f%s",
                oid,
            ],
        )?;
        let mut f = log.trim_end_matches('\n').splitn(3, '\u{1f}');
        head.short = f.next().map(str::to_owned);
        head.committed_at = f.next().map(str::to_owned);
        head.subject = f.next().map(|s| {
            let (s, _) = redact_line(s);
            s.chars().take(200).collect()
        });
    }

    let staged = diff(git, &root, true, &mut warnings)?;
    let unstaged = diff(git, &root, false, &mut warnings)?;
    if counts.untracked > 0 {
        warnings.push(format!(
            "{} untracked file(s): paths only, their content is not captured.",
            counts.untracked
        ));
    }

    Ok(GitSnapshot {
        schema: SNAPSHOT_SCHEMA,
        git_version: git.version().unwrap_or_default(),
        repo,
        head,
        upstream: parsed.upstream,
        busy,
        counts,
        status,
        status_truncated,
        staged,
        unstaged,
        warnings,
    })
}

fn diff(
    git: &GitRunner,
    root: &Path,
    cached: bool,
    warnings: &mut Vec<String>,
) -> Result<DiffSnapshot, GitError> {
    let mut base: Vec<&str> = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-color", "-M"];
    if cached {
        base.push("--cached");
    }
    let mut numstat_args = base.clone();
    numstat_args.extend(["--numstat", "-z"]);
    let numstat = git.run(root, &numstat_args, SMALL_OUTPUT * 4)?;
    let mut patch_args = base;
    patch_args.extend(["--patch", "--unified=3"]);
    let patch = git.run(root, &patch_args, PATCH_LIMIT)?;
    let label = if cached { "staged" } else { "unstaged" };
    let d = build_diff(&numstat.stdout, &patch.stdout, patch.truncated);
    if d.patch_truncated {
        warnings.push(format!(
            "The {label} diff is larger than {} KB; later files are listed without hunks.",
            PATCH_LIMIT / 1024
        ));
    }
    if d.files_omitted > 0 {
        warnings.push(format!(
            "{} more {label} file(s) not listed (limit {MAX_FILES}).",
            d.files_omitted
        ));
    }
    Ok(d)
}

// ---- parsers (pure) ----------------------------------------------------------------------

#[derive(Debug, Default, PartialEq)]
pub struct ParsedStatus {
    pub oid: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<Upstream>,
    pub entries: Vec<StatusEntry>,
}

/// `git status --porcelain=v2 --branch -z`.
pub fn parse_status(raw: &[u8]) -> ParsedStatus {
    let text = String::from_utf8_lossy(raw);
    let mut recs = text.split('\0').filter(|r| !r.is_empty());
    let mut p = ParsedStatus::default();
    let mut upstream_name = None;
    let mut ab = (0, 0);
    while let Some(r) = recs.next() {
        if let Some(h) = r.strip_prefix("# ") {
            let (k, v) = h.split_once(' ').unwrap_or((h, ""));
            match k {
                "branch.oid" if v != "(initial)" => p.oid = Some(v.to_owned()),
                "branch.head" if v != "(detached)" => p.branch = Some(v.to_owned()),
                "branch.upstream" => upstream_name = Some(v.to_owned()),
                "branch.ab" => {
                    let mut it = v.split(' ');
                    let a = it
                        .next()
                        .and_then(|x| x.trim_start_matches('+').parse().ok())
                        .unwrap_or(0);
                    let b = it
                        .next()
                        .and_then(|x| x.trim_start_matches('-').parse().ok())
                        .unwrap_or(0);
                    ab = (a, b);
                }
                _ => {}
            }
            continue;
        }
        let entry = match r.as_bytes().first() {
            Some(b'1') => r.splitn(9, ' ').collect::<Vec<_>>().get(1..).and_then(|f| {
                Some(StatusEntry {
                    path: f.get(7)?.to_string(),
                    old_path: None,
                    kind: "changed".into(),
                    index: f[0].get(0..1)?.into(),
                    worktree: f[0].get(1..2)?.into(),
                })
            }),
            Some(b'2') => {
                let f: Vec<_> = r.splitn(10, ' ').collect();
                let orig = recs.next().map(str::to_owned);
                f.get(9).map(|path| StatusEntry {
                    path: (*path).to_owned(),
                    old_path: orig,
                    kind: "renamed".into(),
                    index: f[1].get(0..1).unwrap_or(".").into(),
                    worktree: f[1].get(1..2).unwrap_or(".").into(),
                })
            }
            Some(b'u') => {
                let f: Vec<_> = r.splitn(11, ' ').collect();
                f.get(10).map(|path| StatusEntry {
                    path: (*path).to_owned(),
                    old_path: None,
                    kind: "unmerged".into(),
                    index: f[1].get(0..1).unwrap_or("U").into(),
                    worktree: f[1].get(1..2).unwrap_or("U").into(),
                })
            }
            Some(b'?') => Some(StatusEntry {
                path: r[2..].to_owned(),
                old_path: None,
                kind: "untracked".into(),
                index: "?".into(),
                worktree: "?".into(),
            }),
            _ => None, // `!` ignored files and anything unknown
        };
        if let Some(e) = entry {
            p.entries.push(e);
        }
    }
    p.upstream = upstream_name.map(|name| Upstream {
        name,
        ahead: ab.0,
        behind: ab.1,
    });
    p
}

fn count(entries: &[StatusEntry]) -> StatusCounts {
    let mut c = StatusCounts::default();
    for e in entries {
        match e.kind.as_str() {
            "untracked" => c.untracked += 1,
            "unmerged" => c.conflicted += 1,
            _ => {
                if e.index != "." {
                    c.staged += 1;
                }
                if e.worktree != "." {
                    c.unstaged += 1;
                }
            }
        }
    }
    c
}

#[derive(Debug, PartialEq)]
pub struct NumstatEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub added: Option<u64>,
    pub deleted: Option<u64>,
}

/// `git diff --numstat -z`: `A\tD\tpath\0`, renames `A\tD\t\0old\0new\0`, binary `-\t-`.
pub fn parse_numstat(raw: &[u8]) -> Vec<NumstatEntry> {
    let text = String::from_utf8_lossy(raw);
    let mut toks = text.split('\0');
    let mut out = Vec::new();
    while let Some(t) = toks.next() {
        if t.is_empty() {
            continue;
        }
        let mut f = t.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        let (path, old_path) = if path.is_empty() {
            let old = toks.next().unwrap_or_default().to_owned();
            let new = toks.next().unwrap_or_default().to_owned();
            (new, Some(old))
        } else {
            (path.to_owned(), None)
        };
        out.push(NumstatEntry {
            path,
            old_path,
            added: a.parse().ok(),
            deleted: d.parse().ok(),
        });
    }
    out
}

/// Builds the bounded, sanitized diff. Files come from numstat (exact paths);
/// the patch is split at `diff --git` and paired with them in order.
pub fn build_diff(numstat: &[u8], patch: &[u8], patch_truncated: bool) -> DiffSnapshot {
    let entries = parse_numstat(numstat);
    let text = String::from_utf8_lossy(patch);
    let mut sections: Vec<&str> = Vec::new();
    let mut start = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some(s) = start {
                sections.push(&text[s..pos]);
            }
            start = Some(pos);
        }
        pos += line.len();
    }
    if let Some(s) = start {
        sections.push(&text[s..]);
    }
    let files_omitted = entries.len().saturating_sub(MAX_FILES);
    let last_complete = if patch_truncated {
        sections.len().saturating_sub(1)
    } else {
        sections.len()
    };
    let files = entries
        .into_iter()
        .take(MAX_FILES)
        .enumerate()
        .map(|(i, e)| file_diff(e, sections.get(i).copied(), i >= last_complete))
        .collect();
    DiffSnapshot {
        files,
        files_omitted,
        patch_truncated,
    }
}

fn file_diff(e: NumstatEntry, section: Option<&str>, cut: bool) -> FileDiff {
    let binary = e.added.is_none() && e.deleted.is_none();
    let mut f = FileDiff {
        change: if e.old_path.is_some() {
            "renamed".into()
        } else {
            "modified".into()
        },
        path: e.path,
        old_path: e.old_path,
        added: e.added,
        deleted: e.deleted,
        binary,
        hunks: Vec::new(),
        truncated: cut || section.is_none(),
        withheld: None,
        redacted_lines: 0,
    };
    let Some(section) = section else {
        return f;
    };
    for line in section.lines().take_while(|l| !l.starts_with("@@")) {
        if line.starts_with("new file mode") {
            f.change = "added".into();
        } else if line.starts_with("deleted file mode") {
            f.change = "deleted".into();
        } else if line.starts_with("copy from") {
            f.change = "copied".into();
        } else if line.starts_with("old mode") && f.change == "modified" {
            f.change = "mode".into();
        }
    }
    if binary || section.contains("\nBinary files ") || section.contains("\nGIT binary patch") {
        f.binary = true;
        return f;
    }
    if is_sensitive_file(&f.path) || f.old_path.as_deref().is_some_and(is_sensitive_file) {
        f.withheld = Some("sensitive file name; only the path is kept".into());
        return f;
    }
    if section.contains("PRIVATE KEY-----") {
        f.withheld = Some("contains a private key; only the path is kept".into());
        return f;
    }
    let mut used = 0;
    let mut current: Option<Hunk> = None;
    let push = |h: Hunk, f: &mut FileDiff, used: &mut usize| {
        if *used + h.text.len() > FILE_PATCH_LIMIT {
            f.truncated = true;
        } else {
            *used += h.text.len();
            f.hunks.push(h);
        }
    };
    for line in section.split_inclusive('\n') {
        if line.starts_with("@@") {
            if let Some(h) = current.take() {
                push(h, &mut f, &mut used);
            }
            current = Some(hunk_header(line.trim_end_matches(['\n', '\r'])));
            continue;
        }
        if let Some(h) = current.as_mut() {
            let (clean, changed) = redact_line(line);
            if changed {
                f.redacted_lines += 1;
            }
            h.text.push_str(&clean);
        }
    }
    if let Some(h) = current.take() {
        push(h, &mut f, &mut used);
    }
    f
}

fn hunk_header(line: &str) -> Hunk {
    // @@ -a,b +c,d @@ optional context
    let nums = |s: &str| -> (u64, u64) {
        let s = s.trim_start_matches(['-', '+']);
        let (a, b) = s.split_once(',').unwrap_or((s, "1"));
        (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
    };
    let mut parts = line.split(' ');
    parts.next();
    let (old_start, old_lines) = parts.next().map(nums).unwrap_or((0, 0));
    let (new_start, new_lines) = parts.next().map(nums).unwrap_or((0, 0));
    let (header, _) = redact_line(line);
    Hunk {
        text: format!("{header}\n"),
        header,
        old_start,
        old_lines,
        new_start,
        new_lines,
    }
}

// ---- comparing two snapshots ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommitLine {
    pub short: String,
    pub subject: String,
}

/// Committed context between two HEADs, read now from the repository.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommittedContext {
    pub same_head: bool,
    /// Commits in candidate, not in baseline.
    pub ahead: i64,
    /// Commits in baseline, not in candidate.
    pub behind: i64,
    pub commits: Vec<CommitLine>,
    pub commits_truncated: bool,
    pub files: Vec<NumstatEntry>,
    pub files_truncated: bool,
}

impl Serialize for NumstatEntry {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("NumstatEntry", 5)?;
        st.serialize_field("path", &self.path)?;
        st.serialize_field("old_path", &self.old_path)?;
        st.serialize_field("added", &self.added)?;
        st.serialize_field("deleted", &self.deleted)?;
        st.serialize_field("binary", &(self.added.is_none() && self.deleted.is_none()))?;
        st.end()
    }
}

impl Clone for NumstatEntry {
    fn clone(&self) -> Self {
        Self {
            path: self.path.clone(),
            old_path: self.old_path.clone(),
            added: self.added,
            deleted: self.deleted,
        }
    }
}

fn is_oid(s: &str) -> bool {
    (7..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn committed_context(
    git: &GitRunner,
    root: &Path,
    base: &str,
    cand: &str,
) -> Result<CommittedContext, GitError> {
    // only object ids reach argv, so nothing can be read as an option
    if !is_oid(base) || !is_oid(cand) {
        return Err(GitError::Failed {
            command: "rev-list".into(),
            message: "not a commit id".into(),
        });
    }
    if base == cand {
        return Ok(CommittedContext {
            same_head: true,
            ahead: 0,
            behind: 0,
            commits: Vec::new(),
            commits_truncated: false,
            files: Vec::new(),
            files_truncated: false,
        });
    }
    let range = format!("{base}...{cand}");
    let counts = git.text(root, &["rev-list", "--left-right", "--count", &range, "--"])?;
    let mut it = counts.split_whitespace();
    let behind = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let ahead = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let max = format!("--max-count={MAX_COMMITS}");
    let only_cand = format!("{base}..{cand}");
    let log = git.text(
        root,
        &[
            "log",
            &max,
            "--no-show-signature",
            "--format=%h%x1f%s",
            &only_cand,
            "--",
        ],
    )?;
    let commits: Vec<CommitLine> = log
        .lines()
        .filter_map(|l| {
            let (short, subject) = l.split_once('\u{1f}')?;
            Some(CommitLine {
                short: short.to_owned(),
                subject: redact_line(subject).0.chars().take(200).collect(),
            })
        })
        .collect();
    let numstat = git.run(
        root,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "--numstat",
            "-z",
            base,
            cand,
            "--",
        ],
        SMALL_OUTPUT * 4,
    )?;
    let mut files = parse_numstat(&numstat.stdout);
    let files_truncated = numstat.truncated || files.len() > MAX_FILES;
    files.truncate(MAX_FILES);
    Ok(CommittedContext {
        same_head: false,
        ahead,
        behind,
        commits_truncated: (ahead as usize) > commits.len(),
        commits,
        files,
        files_truncated,
    })
}

/// One path's uncommitted state on each side (from stored snapshots).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UncommittedPath {
    pub path: String,
    /// staged | unstaged | both | untracked | conflicted, None = clean on that side
    pub baseline: Option<String>,
    pub candidate: Option<String>,
    /// Both sides changed the path with the same sanitized hunks.
    pub same_change: bool,
}

fn side_state(s: &GitSnapshot, path: &str) -> Option<String> {
    let e = s.status.iter().find(|e| e.path == path)?;
    Some(match e.kind.as_str() {
        "untracked" => "untracked".into(),
        "unmerged" => "conflicted".into(),
        _ => match (e.index != ".", e.worktree != ".") {
            (true, true) => "both".into(),
            (true, false) => "staged".into(),
            _ => "unstaged".into(),
        },
    })
}

fn hunks_of<'a>(s: &'a GitSnapshot, path: &str) -> Vec<&'a str> {
    s.staged
        .files
        .iter()
        .chain(&s.unstaged.files)
        .filter(|f| f.path == path)
        .flat_map(|f| f.hunks.iter().map(|h| h.text.as_str()))
        .collect()
}

/// Paths with uncommitted changes on either side, sorted.
pub fn uncommitted_diff(base: &GitSnapshot, cand: &GitSnapshot) -> Vec<UncommittedPath> {
    let mut paths: Vec<&str> = base
        .status
        .iter()
        .chain(&cand.status)
        .map(|e| e.path.as_str())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
        .into_iter()
        .map(|p| {
            let (b, c) = (side_state(base, p), side_state(cand, p));
            let same_change = b.is_some() && b == c && hunks_of(base, p) == hunks_of(cand, p);
            UncommittedPath {
                path: p.to_owned(),
                baseline: b,
                candidate: c,
                same_change,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
