use crate::{RelativePath, ScanLimits};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceFileKind {
    Compose,
    Dockerfile,
    Python,
    EnvExample,
    EnvFile,
    Json,
    Yaml,
    Toml,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceIssueKind {
    Read,
    UnsupportedPath,
    IgnoreRules,
    Limit,
    UnsupportedSource,
    Parse,
    Scenario,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceIssue {
    pub kind: WorkspaceIssueKind,
    pub path: Option<RelativePath>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceError {
    RootUnavailable,
    UnsupportedScenario,
    AnalysisLimit,
    Cancelled,
}

pub(crate) fn check_cancel(stop: &dyn Fn() -> bool) -> Result<(), WorkspaceError> {
    if stop() {
        Err(WorkspaceError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct WorkspaceFile {
    pub(crate) kind: WorkspaceFileKind,
    pub(crate) text: String,
}

#[derive(Clone)]
pub(crate) struct Inventory {
    pub(crate) files: BTreeMap<RelativePath, WorkspaceFile>,
    pub(crate) absent_env: BTreeSet<RelativePath>,
    pub(crate) issues: Vec<WorkspaceIssue>,
    pub(crate) max_file_bytes: usize,
}

pub(crate) const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

pub(crate) fn inventory(
    root: &Path,
    subroot: Option<&RelativePath>,
    explicit_compose: &[RelativePath],
    explicit_env: &[RelativePath],
    limits: &ScanLimits,
    stop: &dyn Fn() -> bool,
) -> Result<Inventory, WorkspaceError> {
    let dir = open_scan_root(root, subroot)?;
    let max_files = (limits.files.get() as usize).min(10000);
    let mut walk = Walk {
        result: Inventory {
            files: BTreeMap::new(),
            absent_env: BTreeSet::new(),
            issues: Vec::new(),
            max_file_bytes: (limits.bytes_per_file.get() as usize).min(1024 * 1024),
        },
        max_depth: limits.depth.get().min(64),
        files_left: max_files,
        entries_left: (max_files * 32 + 1024).min(100000),
        bytes_left: MAX_TOTAL_BYTES,
        explicit_compose: explicit_compose.iter().collect(),
        explicit_env: explicit_env.iter().collect(),
        stop,
    };
    walk.directory(&dir, Path::new(""), 0, &mut Vec::new())?;
    for path in explicit_env {
        check_cancel(stop)?;
        if !walk.result.files.contains_key(path) && confirmed_absent(&dir, path, walk.max_depth) {
            walk.result.absent_env.insert(path.clone());
        }
    }
    Ok(walk.result)
}

fn confirmed_absent(root: &Dir, path: &RelativePath, max_depth: u32) -> bool {
    let mut parts: Vec<_> = path.as_str().split('/').collect();
    let Some(name) = parts.pop() else {
        return false;
    };
    if parts.len() > max_depth as usize || parts.iter().any(|part| excluded_directory(part)) {
        return false;
    }
    let mut parent = None;
    for component in parts {
        let directory = parent.as_ref().unwrap_or(root);
        match directory.symlink_metadata(component) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            _ => return false,
        }
        let Ok(child) = directory.open_dir_nofollow(component) else {
            return false;
        };
        parent = Some(child);
    }
    matches!(
        parent.as_ref().unwrap_or(root).symlink_metadata(name),
        Err(error) if error.kind() == io::ErrorKind::NotFound
    )
}

pub(crate) fn open_scan_root(
    root: &Path,
    subroot: Option<&RelativePath>,
) -> Result<Dir, WorkspaceError> {
    let mut dir = Dir::open_ambient_dir(root, ambient_authority())
        .map_err(|_| WorkspaceError::RootUnavailable)?;
    if let Some(subroot) = subroot {
        for component in subroot.as_str().split('/') {
            if excluded_directory(component) {
                return Err(WorkspaceError::RootUnavailable);
            }
            dir = dir
                .open_dir_nofollow(component)
                .map_err(|_| WorkspaceError::RootUnavailable)?;
        }
    }
    Ok(dir)
}

/// Read an explicitly selected UTF-8 control file without following its final link.
pub fn read_control_file(path: &Path, limit: usize) -> Result<String, WorkspaceIssueKind> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let directory =
        Dir::open_ambient_dir(parent, ambient_authority()).map_err(|_| WorkspaceIssueKind::Read)?;
    let name = path
        .file_name()
        .ok_or(WorkspaceIssueKind::UnsupportedPath)?;
    read_file(&directory, name, limit.min(1024 * 1024))
}

struct Walk<'a> {
    result: Inventory,
    max_depth: u32,
    files_left: usize,
    entries_left: usize,
    bytes_left: usize,
    explicit_compose: BTreeSet<&'a RelativePath>,
    explicit_env: BTreeSet<&'a RelativePath>,
    stop: &'a dyn Fn() -> bool,
}

impl Walk<'_> {
    fn issue(&mut self, kind: WorkspaceIssueKind, path: &Path) {
        if self.result.issues.len() < 4096 {
            self.result.issues.push(WorkspaceIssue {
                kind,
                path: relative(path),
            });
        }
    }

    fn directory(
        &mut self,
        dir: &Dir,
        prefix: &Path,
        depth: u32,
        ignores: &mut Vec<(PathBuf, Gitignore)>,
    ) -> Result<(), WorkspaceError> {
        check_cancel(self.stop)?;
        let Ok(local_ignore) = load_ignore(dir, &mut self.bytes_left) else {
            self.issue(WorkspaceIssueKind::IgnoreRules, prefix);
            return Ok(());
        };
        let added = local_ignore.is_some();
        if let Some(local) = local_ignore {
            ignores.push((prefix.to_path_buf(), local));
        }
        let result = self.visit_entries(dir, prefix, depth, ignores);
        if added {
            ignores.pop();
        }
        result
    }

    fn visit_entries(
        &mut self,
        dir: &Dir,
        prefix: &Path,
        depth: u32,
        ignores: &mut Vec<(PathBuf, Gitignore)>,
    ) -> Result<(), WorkspaceError> {
        let Ok(entries) = dir.entries() else {
            self.issue(WorkspaceIssueKind::Read, prefix);
            return Ok(());
        };
        let mut collected = Vec::new();
        for entry in entries {
            check_cancel(self.stop)?;
            if collected.len() == self.entries_left {
                self.entries_left = 0;
                self.issue(WorkspaceIssueKind::Limit, prefix);
                return Ok(());
            }
            collected.push(entry);
        }
        self.entries_left -= collected.len();
        if collected.iter().any(Result::is_err) {
            self.issue(WorkspaceIssueKind::Read, prefix);
        }
        let mut entries = collected
            .into_iter()
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        entries.sort_by_cached_key(|entry| entry.file_name());
        for entry in entries {
            check_cancel(self.stop)?;
            let name = entry.file_name();
            let path = prefix.join(&name);
            let Ok(kind) = entry.file_type() else {
                self.issue(WorkspaceIssueKind::Read, &path);
                continue;
            };
            if !kind.is_dir() && !kind.is_file() {
                continue;
            }
            if ignored(
                &path,
                kind.is_dir(),
                ignores
                    .iter()
                    .map(|(base, matcher)| (base.as_path(), matcher)),
            ) {
                continue;
            }
            let Some(key) = relative(&path) else {
                self.issue(WorkspaceIssueKind::UnsupportedPath, &path);
                continue;
            };
            if kind.is_dir() {
                if excluded_directory(&name.to_string_lossy()) {
                    continue;
                }
                if depth >= self.max_depth {
                    self.issue(WorkspaceIssueKind::Limit, &path);
                    continue;
                }
                match dir.open_dir_nofollow(&name) {
                    Ok(child) => self.directory(&child, &path, depth + 1, ignores)?,
                    Err(_) => self.issue(WorkspaceIssueKind::Read, &path),
                }
            } else if let Some(file_kind) = file_kind(
                &name,
                self.explicit_compose.contains(&key),
                self.explicit_env.contains(&key),
            ) {
                if self.files_left == 0 || self.bytes_left == 0 {
                    self.issue(WorkspaceIssueKind::Limit, &path);
                    return Ok(());
                }
                self.files_left -= 1;
                let limit = self.result.max_file_bytes.min(self.bytes_left);
                match read_file(dir, &name, limit) {
                    Ok(text) => {
                        self.bytes_left -= text.len();
                        self.result.files.insert(
                            key,
                            WorkspaceFile {
                                kind: file_kind,
                                text,
                            },
                        );
                    }
                    Err(kind) => self.issue(kind, &path),
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn file_kind(
    name: &OsStr,
    explicit_compose: bool,
    explicit_env: bool,
) -> Option<WorkspaceFileKind> {
    let name = name.to_str()?.to_ascii_lowercase();
    if name == ".env.example" {
        return Some(WorkspaceFileKind::EnvExample);
    }
    if explicit_env {
        return Some(WorkspaceFileKind::EnvFile);
    }
    if name == ".env" || (name.starts_with(".env.") && name != ".env.example") {
        return None;
    }
    if explicit_compose
        || matches!(
            name.as_str(),
            "compose.yaml"
                | "compose.yml"
                | "docker-compose.yaml"
                | "docker-compose.yml"
                | "compose.override.yaml"
                | "compose.override.yml"
                | "docker-compose.override.yaml"
                | "docker-compose.override.yml"
        )
    {
        return Some(WorkspaceFileKind::Compose);
    }
    if name == "dockerfile" || name.starts_with("dockerfile.") {
        return Some(WorkspaceFileKind::Dockerfile);
    }
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("py") => Some(WorkspaceFileKind::Python),
        Some("json") => Some(WorkspaceFileKind::Json),
        Some("toml") => Some(WorkspaceFileKind::Toml),
        Some("yml" | "yaml") => Some(WorkspaceFileKind::Yaml),
        _ => None,
    }
}

pub(crate) fn excluded_directory(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git"
            | ".hg"
            | ".svn"
            | ".venv"
            | "venv"
            | "node_modules"
            | "target"
            | "__pycache__"
            | "secrets"
            | ".ssh"
            | ".aws"
    )
}

fn relative(path: &Path) -> Option<RelativePath> {
    let parts: Option<Vec<_>> = path.iter().map(OsStr::to_str).collect();
    RelativePath::new(parts?.join("/")).ok()
}

pub(crate) fn ignored<'a>(
    path: &Path,
    is_dir: bool,
    ignores: impl DoubleEndedIterator<Item = (&'a Path, &'a Gitignore)>,
) -> bool {
    for (base, matcher) in ignores.rev() {
        if let Ok(relative) = path.strip_prefix(base) {
            let rule = matcher.matched(relative, is_dir);
            if !rule.is_none() {
                return rule.is_ignore();
            }
        }
    }
    false
}

fn load_ignore(dir: &Dir, remaining: &mut usize) -> Result<Option<Gitignore>, WorkspaceIssueKind> {
    let name = OsStr::new(".gitignore");
    match dir.symlink_metadata(name) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(info) if info.is_file() => {}
        _ => return Err(WorkspaceIssueKind::IgnoreRules),
    }
    let text = read_file(dir, name, (*remaining).min(65536))?;
    *remaining -= text.len();
    compile_ignore(&text).map(Some)
}

pub(crate) fn compile_ignore(text: &str) -> Result<Gitignore, WorkspaceIssueKind> {
    let mut builder = GitignoreBuilder::new("");
    for line in text.lines() {
        builder
            .add_line(None, line)
            .map_err(|_| WorkspaceIssueKind::IgnoreRules)?;
    }
    builder.build().map_err(|_| WorkspaceIssueKind::IgnoreRules)
}

pub(crate) fn read_file(dir: &Dir, name: &OsStr, max: usize) -> Result<String, WorkspaceIssueKind> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsSyncExt;
        options.nonblock(true);
    }
    let file = dir
        .open_with(name, &options)
        .map_err(|_| WorkspaceIssueKind::Read)?;
    let info = file.metadata().map_err(|_| WorkspaceIssueKind::Read)?;
    if !info.is_file() {
        return Err(WorkspaceIssueKind::Read);
    }
    if info.len() > max as u64 {
        return Err(WorkspaceIssueKind::Limit);
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| WorkspaceIssueKind::Read)?;
    if bytes.len() > max {
        return Err(WorkspaceIssueKind::Limit);
    }
    String::from_utf8(bytes).map_err(|_| WorkspaceIssueKind::UnsupportedSource)
}
