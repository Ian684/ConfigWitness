use crate::workspace::{
    Inventory, MAX_TOTAL_BYTES, WorkspaceFile, compile_ignore, excluded_directory, file_kind,
    ignored,
};
use crate::{RelativePath, Scenario, WorkspaceIssue, WorkspaceIssueKind};
use ignore::gitignore::Gitignore;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitDiffError {
    Repository,
    Revision,
    Object,
    Limit,
    Scenario,
    Analysis,
    Cancelled,
}

pub(crate) fn check_git_cancel(stop: &dyn Fn() -> bool) -> Result<(), GitDiffError> {
    if stop() {
        Err(GitDiffError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct SyntaxChange {
    pub status: String,
    pub path: RelativePath,
    pub previous_path: Option<RelativePath>,
    pub base_mode: String,
    pub head_mode: String,
    pub binary: Option<bool>,
}

pub(crate) struct Git<'a> {
    root: &'a Path,
    program: PathBuf,
}

impl<'a> Git<'a> {
    pub(crate) fn open(root: &'a Path) -> Result<Self, GitDiffError> {
        let canonical_root = root.canonicalize().map_err(|_| GitDiffError::Repository)?;
        let path = std::env::var_os("PATH").ok_or(GitDiffError::Repository)?;
        let executable = if cfg!(windows) { "git.exe" } else { "git" };
        let program = std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .filter_map(|dir| dir.join(executable).canonicalize().ok())
            .find(|path| path.is_file() && !path.starts_with(&canonical_root))
            .ok_or(GitDiffError::Repository)?;
        let git = Self { root, program };
        let output = git
            .read(&["rev-parse", "--show-prefix"], 4096)
            .map_err(|_| GitDiffError::Repository)?;
        if !matches!(output.as_slice(), b"\n" | b"\r\n") {
            return Err(GitDiffError::Repository);
        }
        Ok(git)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command.current_dir(self.root).env_clear();
        for name in ["PATH", "SystemRoot", "WINDIR"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .args([
                "--no-pager",
                "--no-replace-objects",
                "-c",
                "protocol.allow=never",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    }

    fn read(&self, args: &[&str], limit: usize) -> Result<Vec<u8>, GitDiffError> {
        let mut child = self
            .command(args)
            .spawn()
            .map_err(|_| GitDiffError::Object)?;
        let mut bytes = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or(GitDiffError::Object)?
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes);
        if read.is_err() || bytes.len() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if read.is_err() {
                GitDiffError::Object
            } else {
                GitDiffError::Limit
            });
        }
        if !child.wait().map_err(|_| GitDiffError::Object)?.success() {
            return Err(GitDiffError::Object);
        }
        Ok(bytes)
    }

    pub(crate) fn revision(&self, expression: &str) -> Result<String, GitDiffError> {
        if expression.is_empty()
            || expression.len() > 256
            || expression.chars().any(char::is_control)
        {
            return Err(GitDiffError::Revision);
        }
        let expression = format!("{expression}^{{commit}}");
        let response = self
            .read(
                &["rev-parse", "--verify", "--end-of-options", &expression],
                128,
            )
            .map_err(|_| GitDiffError::Revision)?;
        let oid = std::str::from_utf8(&response)
            .map_err(|_| GitDiffError::Revision)?
            .trim_end_matches(['\r', '\n']);
        if !valid_oid(oid) {
            return Err(GitDiffError::Revision);
        }
        Ok(oid.to_owned())
    }

    pub(crate) fn syntax(
        &self,
        base: &str,
        head: &str,
    ) -> Result<(Vec<SyntaxChange>, usize), GitDiffError> {
        let bytes = self.read(
            &[
                "diff-tree",
                "-r",
                "--no-commit-id",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                "--raw",
                "--numstat",
                "-z",
                "-M",
                "-l250",
                base,
                head,
                "--",
            ],
            16 * 1024 * 1024,
        )?;
        let mut fields = nul_fields(&bytes)?;
        let mut changes = Vec::new();
        let mut unsupported = 0;
        while let Some(field) = fields.next() {
            if !field.starts_with(b":") {
                let kinds = syntax_binary(field, fields)?;
                for change in &mut changes {
                    let change: &mut SyntaxChange = change;
                    if change.base_mode != "160000" && change.head_mode != "160000" {
                        change.binary = kinds.get(&change.path).copied();
                    }
                }
                break;
            }
            let header = std::str::from_utf8(&field[1..]).map_err(|_| GitDiffError::Object)?;
            let mut header = header.split_ascii_whitespace();
            let (Some(base_mode), Some(head_mode), Some(_), Some(_), Some(status)) = (
                header.next(),
                header.next(),
                header.next(),
                header.next(),
                header.next(),
            ) else {
                return Err(GitDiffError::Object);
            };
            let first = parse_path(fields.next().ok_or(GitDiffError::Object)?);
            let (path, previous_path) = match status.as_bytes() {
                [b'R' | b'C', score @ ..]
                    if !score.is_empty() && score.iter().all(u8::is_ascii_digit) =>
                {
                    let second = parse_path(fields.next().ok_or(GitDiffError::Object)?);
                    (second, first.map(Some))
                }
                [b'A' | b'D' | b'M' | b'T' | b'U'] => (first, Some(None)),
                _ => return Err(GitDiffError::Object),
            };
            match (path, previous_path) {
                (Some(path), Some(previous_path)) => changes.push(SyntaxChange {
                    status: status.into(),
                    path,
                    previous_path,
                    base_mode: base_mode.into(),
                    head_mode: head_mode.into(),
                    binary: None,
                }),
                _ => unsupported += 1,
            }
        }
        Ok((changes, unsupported))
    }

    pub(crate) fn inventory(
        &self,
        oid: &str,
        scenario: &Scenario,
        stop: &dyn Fn() -> bool,
    ) -> Result<Inventory, GitDiffError> {
        check_git_cancel(stop)?;
        let tree = self.read(
            &["ls-tree", "-r", "-t", "-l", "-z", "--full-tree", oid],
            16 * 1024 * 1024,
        )?;
        let mut inventory = Inventory {
            files: BTreeMap::new(),
            absent_env: BTreeSet::new(),
            issues: Vec::new(),
            max_file_bytes: (scenario.limits.bytes_per_file.get() as usize).min(1024 * 1024),
        };
        let mut entries = BTreeMap::new();
        let mut found_root = scenario.root.is_none();
        for field in nul_fields(&tree)? {
            check_git_cancel(stop)?;
            let (metadata, raw_path) = field.split_at(
                field
                    .iter()
                    .position(|byte| *byte == b'\t')
                    .ok_or(GitDiffError::Object)?,
            );
            let Some(path) = parse_path(&raw_path[1..]) else {
                add_issue(&mut inventory, WorkspaceIssueKind::UnsupportedPath, None);
                continue;
            };
            let entry = Entry::parse(metadata)?;
            let relative = if let Some(root) = &scenario.root {
                if path == *root && entry.mode == "040000" {
                    found_root = true;
                }
                let Some(path) = path
                    .as_str()
                    .strip_prefix(root.as_str())
                    .and_then(|path| path.strip_prefix('/'))
                else {
                    continue;
                };
                RelativePath::new(path).map_err(|_| GitDiffError::Object)?
            } else {
                path
            };
            entries.insert(relative, entry);
            if entries.len() > 100_000 {
                return Err(GitDiffError::Limit);
            }
        }
        if !found_root
            || scenario
                .root
                .as_ref()
                .is_some_and(|root| root.as_str().split('/').any(excluded_directory))
        {
            return Err(GitDiffError::Scenario);
        }
        for path in &scenario.env_files {
            check_git_cancel(stop)?;
            let parents: Vec<_> = path
                .as_str()
                .match_indices('/')
                .map(|(index, _)| index)
                .collect();
            if !entries.contains_key(path)
                && parents.len() <= scenario.limits.depth.get().min(64) as usize
                && parents.iter().all(|&index| {
                    let prefix = &path.as_str()[..index];
                    !excluded_directory(prefix.rsplit('/').next().unwrap_or(prefix))
                        && RelativePath::new(prefix).ok().is_some_and(|parent| {
                            entries
                                .get(&parent)
                                .is_none_or(|entry| entry.mode == "040000")
                        })
                })
            {
                inventory.absent_env.insert(path.clone());
            }
        }
        Snapshot::new(self, entries, inventory, scenario)?.read(stop)
    }
}

fn syntax_binary<'a>(
    first: &'a [u8],
    mut remaining: impl Iterator<Item = &'a [u8]>,
) -> Result<BTreeMap<RelativePath, bool>, GitDiffError> {
    let mut binaries = BTreeMap::new();
    let mut next = Some(first);
    while let Some(field) = next {
        let mut fields = field.splitn(3, |byte| *byte == b'\t');
        let (Some(added), Some(removed), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            return Err(GitDiffError::Object);
        };
        let path = if path.is_empty() {
            remaining.next().ok_or(GitDiffError::Object)?;
            remaining.next().ok_or(GitDiffError::Object)?
        } else {
            path
        };
        if let Some(path) = parse_path(path) {
            binaries.insert(path, added == b"-" && removed == b"-");
        }
        next = remaining.next();
    }
    Ok(binaries)
}

fn valid_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn nul_fields(bytes: &[u8]) -> Result<impl Iterator<Item = &[u8]>, GitDiffError> {
    let body = if bytes.is_empty() {
        bytes
    } else {
        bytes.strip_suffix(&[0]).ok_or(GitDiffError::Object)?
    };
    Ok(body
        .split(|byte| *byte == 0)
        .take(if bytes.is_empty() { 0 } else { usize::MAX }))
}

fn parse_path(bytes: &[u8]) -> Option<RelativePath> {
    RelativePath::new(std::str::from_utf8(bytes).ok()?).ok()
}

struct Entry<'a> {
    mode: &'a str,
    oid: &'a str,
    bytes: Option<usize>,
}

impl<'a> Entry<'a> {
    fn parse(metadata: &'a [u8]) -> Result<Self, GitDiffError> {
        let text = std::str::from_utf8(metadata).map_err(|_| GitDiffError::Object)?;
        let fields = text.split_ascii_whitespace().collect::<Vec<_>>();
        let [mode, kind, oid, bytes] = fields.as_slice() else {
            return Err(GitDiffError::Object);
        };
        if !valid_oid(oid) {
            return Err(GitDiffError::Object);
        }
        let bytes = match (*mode, *kind, *bytes) {
            ("040000", "tree", "-") | ("160000", "commit", "-") => None,
            ("100644" | "100755" | "120000", "blob", size) => {
                Some(size.parse().map_err(|_| GitDiffError::Object)?)
            }
            _ => return Err(GitDiffError::Object),
        };
        Ok(Self { mode, oid, bytes })
    }
}

struct BlobReader {
    process: Child,
    requests: ChildStdin,
    responses: BufReader<ChildStdout>,
}

impl BlobReader {
    fn new(git: &Git<'_>) -> Result<Self, GitDiffError> {
        let mut process = git
            .command(&["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| GitDiffError::Object)?;
        let requests = process.stdin.take().ok_or(GitDiffError::Object)?;
        let responses = BufReader::new(process.stdout.take().ok_or(GitDiffError::Object)?);
        Ok(Self {
            process,
            requests,
            responses,
        })
    }

    fn blob(&mut self, entry: &Entry<'_>) -> Result<Vec<u8>, GitDiffError> {
        let size = entry.bytes.ok_or(GitDiffError::Object)?;
        writeln!(self.requests, "{}", entry.oid).map_err(|_| GitDiffError::Object)?;
        self.requests.flush().map_err(|_| GitDiffError::Object)?;
        let mut header = String::new();
        (&mut self.responses)
            .take(128)
            .read_line(&mut header)
            .map_err(|_| GitDiffError::Object)?;
        if header != format!("{} blob {size}\n", entry.oid) {
            return Err(GitDiffError::Object);
        }
        let mut bytes = vec![0; size];
        self.responses
            .read_exact(&mut bytes)
            .map_err(|_| GitDiffError::Object)?;
        let mut delimiter = [0];
        self.responses
            .read_exact(&mut delimiter)
            .map_err(|_| GitDiffError::Object)?;
        if delimiter != *b"\n" {
            return Err(GitDiffError::Object);
        }
        Ok(bytes)
    }
}

impl Drop for BlobReader {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Snapshot<'a> {
    entries: BTreeMap<RelativePath, Entry<'a>>,
    reader: BlobReader,
    result: Inventory,
    remaining: usize,
    files: usize,
    scenario: &'a Scenario,
    ignores: BTreeMap<PathBuf, Option<Gitignore>>,
    blocked: BTreeSet<PathBuf>,
}

impl<'a> Snapshot<'a> {
    fn new(
        git: &Git<'_>,
        entries: BTreeMap<RelativePath, Entry<'a>>,
        result: Inventory,
        scenario: &'a Scenario,
    ) -> Result<Self, GitDiffError> {
        Ok(Self {
            entries,
            reader: BlobReader::new(git)?,
            result,
            remaining: MAX_TOTAL_BYTES,
            files: (scenario.limits.files.get() as usize).min(10000),
            scenario,
            ignores: BTreeMap::new(),
            blocked: BTreeSet::new(),
        })
    }

    fn allow(&mut self, path: &Path, is_dir: bool) -> bool {
        let ancestors = path.ancestors().skip(1).collect::<Vec<_>>();
        let mut matching = Vec::with_capacity(ancestors.len());
        for directory in ancestors.into_iter().rev() {
            if self.blocked.contains(directory) {
                return false;
            }
            if ignored(
                directory,
                true,
                matching.iter().filter_map(|directory| {
                    self.ignores[*directory]
                        .as_ref()
                        .map(|matcher| (*directory, matcher))
                }),
            ) {
                return false;
            }
            if !self.ignores.contains_key(directory) {
                let ignore_path = directory.join(".gitignore");
                let relative =
                    RelativePath::new(ignore_path.to_string_lossy().replace('\\', "/")).ok();
                let local = relative.as_ref().and_then(|path| self.entries.get(path));
                let matcher = match local {
                    Some(entry)
                        if matches!(entry.mode, "100644" | "100755")
                            && entry
                                .bytes
                                .is_some_and(|size| size <= 65536 && size <= self.remaining) =>
                    {
                        self.reader.blob(entry).ok().and_then(|bytes| {
                            self.remaining -= bytes.len();
                            String::from_utf8(bytes)
                                .ok()
                                .and_then(|text| compile_ignore(&text).ok())
                        })
                    }
                    _ => None,
                };
                if local.is_some() && matcher.is_none() {
                    self.blocked.insert(directory.to_owned());
                    add_issue(&mut self.result, WorkspaceIssueKind::IgnoreRules, relative);
                    return false;
                }
                self.ignores.insert(directory.to_owned(), matcher);
            }
            matching.push(directory);
        }
        !ignored(
            path,
            is_dir,
            matching.into_iter().filter_map(|directory| {
                self.ignores[directory]
                    .as_ref()
                    .map(|matcher| (directory, matcher))
            }),
        )
    }

    fn read(mut self, stop: &dyn Fn() -> bool) -> Result<Inventory, GitDiffError> {
        let paths = self.entries.keys().cloned().collect::<Vec<_>>();
        let selected = self.scenario.compose_files.iter().collect::<BTreeSet<_>>();
        let selected_env = self.scenario.env_files.iter().collect::<BTreeSet<_>>();
        for path in paths {
            check_git_cancel(stop)?;
            let (dirs, name) = path
                .as_str()
                .rsplit_once('/')
                .unwrap_or(("", path.as_str()));
            if dirs.split('/').any(excluded_directory) {
                continue;
            }
            let mode = self.entries[&path].mode;
            if mode == "040000" {
                continue;
            }
            let kind = file_kind(
                OsStr::new(name),
                selected.contains(&path),
                selected_env.contains(&path),
            );
            if (kind.is_none() && mode != "160000") || !self.allow(Path::new(path.as_str()), false)
            {
                continue;
            }
            if dirs.split('/').filter(|part| !part.is_empty()).count()
                > self.scenario.limits.depth.get().min(64) as usize
            {
                add_issue(&mut self.result, WorkspaceIssueKind::Limit, Some(path));
                continue;
            }
            if !matches!(mode, "100644" | "100755") {
                add_issue(
                    &mut self.result,
                    WorkspaceIssueKind::UnsupportedSource,
                    Some(path),
                );
                continue;
            }
            let Some(kind) = kind else { continue };
            let entry = &self.entries[&path];
            if self.files == 0
                || entry
                    .bytes
                    .is_none_or(|size| size > self.remaining.min(self.result.max_file_bytes))
            {
                add_issue(&mut self.result, WorkspaceIssueKind::Limit, Some(path));
                continue;
            }
            self.files -= 1;
            let bytes = self.reader.blob(entry)?;
            self.remaining -= bytes.len();
            let text = (!bytes.contains(&0))
                .then(|| String::from_utf8(bytes).ok())
                .flatten();
            match text {
                Some(text) => {
                    self.result.files.insert(path, WorkspaceFile { kind, text });
                }
                None => add_issue(
                    &mut self.result,
                    WorkspaceIssueKind::UnsupportedSource,
                    Some(path),
                ),
            }
        }
        Ok(self.result)
    }
}

fn add_issue(inventory: &mut Inventory, kind: WorkspaceIssueKind, path: Option<RelativePath>) {
    if inventory.issues.len() < 4096 {
        inventory.issues.push(WorkspaceIssue { kind, path });
    }
}
