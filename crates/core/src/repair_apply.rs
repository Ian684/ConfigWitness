use crate::{
    RelativePath, RepairError, RepairRequest, Scenario,
    repair::build_repair,
    workspace::{open_scan_root, read_file},
};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, File, OpenOptions};
use serde::Serialize;
use std::{ffi::OsStr, io::Write, path::Path};

#[derive(Debug, Serialize)]
pub struct AppliedRepair {
    pub schema_version: &'static str,
    pub candidate_id: String,
    pub path: RelativePath,
    pub backup: RelativePath,
    pub after_analysis_id: String,
}

/// Recheck an explicitly selected preview before replacing its one allowed file.
pub fn apply_repair(
    root: &Path,
    scenario: &Scenario,
    request: RepairRequest<'_>,
    candidate_id: &str,
) -> Result<AppliedRepair, RepairError> {
    if candidate_id.len() != 64 || !candidate_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(RepairError::Input);
    }
    let root_dir = open_scan_root(root, scenario.root.as_ref()).map_err(|_| RepairError::Write)?;
    let (summary, prepared) = build_repair(root, scenario, request)?;
    let candidate = summary
        .candidates
        .into_iter()
        .find(|candidate| candidate.id == candidate_id)
        .ok_or(RepairError::Stale)?;
    let prepared = prepared.ok_or(RepairError::Stale)?;
    if !prepared.eligible_for_backup {
        return Err(RepairError::Input);
    }
    let (_, range, replacement) = prepared
        .edits
        .into_iter()
        .find(|(id, ..)| id == candidate_id)
        .ok_or(RepairError::Stale)?;

    let (parent, base) = prepared
        .path
        .as_str()
        .rsplit_once('/')
        .unwrap_or(("", prepared.path.as_str()));
    let mut directory = root_dir.try_clone().map_err(|_| RepairError::Write)?;
    for component in parent.split('/').filter(|component| !component.is_empty()) {
        directory = directory
            .open_dir_nofollow(component)
            .map_err(|_| RepairError::Stale)?;
    }
    let (lock, handle) = Created::open(&directory, ".configwitness-repair.lock".to_owned())?;
    drop(handle);
    let metadata = directory
        .symlink_metadata(base)
        .map_err(|_| RepairError::Stale)?;
    if !metadata.is_file() || metadata.permissions().readonly() {
        return Err(RepairError::Stale);
    }
    check_source(&directory, base, &prepared.source)?;
    let mut replacement_file = prepared.source.clone();
    replacement_file.replace_range(range, &replacement);

    let temporary_name = format!(".configwitness-{}.tmp", &candidate_id[..16]);
    let backup_name = format!(".configwitness-{}.bak", &candidate_id[..16]);
    let path_for = |name: &str| {
        RelativePath::new(if parent.is_empty() {
            name.to_owned()
        } else {
            format!("{parent}/{name}")
        })
        .map_err(|_| RepairError::Input)
    };
    let backup_path = path_for(&backup_name)?;
    let (temporary, mut replacement_handle) = Created::open(&directory, temporary_name)?;
    replacement_handle
        .write_all(replacement_file.as_bytes())
        .map_err(|_| RepairError::Write)?;
    replacement_handle
        .set_permissions(metadata.permissions())
        .map_err(|_| RepairError::Write)?;
    replacement_handle
        .sync_all()
        .map_err(|_| RepairError::Write)?;
    drop(replacement_handle);

    let (backup, mut backup_handle) = Created::open(&directory, backup_name)?;
    backup_handle
        .write_all(prepared.source.as_bytes())
        .map_err(|_| RepairError::Write)?;
    backup_handle.sync_all().map_err(|_| RepairError::Write)?;
    drop(backup_handle);
    check_source(&directory, base, &prepared.source)?;
    directory
        .rename(&temporary.name, &directory, base)
        .map_err(|_| RepairError::Write)?;
    temporary.keep();
    backup.keep();
    drop(lock);
    Ok(AppliedRepair {
        schema_version: "configwitness-repair-apply/1",
        candidate_id: candidate.id,
        path: prepared.path,
        backup: backup_path,
        after_analysis_id: candidate.after_analysis_id,
    })
}

fn check_source(directory: &Dir, name: &str, expected: &str) -> Result<(), RepairError> {
    let actual =
        read_file(directory, OsStr::new(name), expected.len()).map_err(|_| RepairError::Stale)?;
    if actual != expected {
        return Err(RepairError::Stale);
    }
    Ok(())
}

struct Created<'a> {
    directory: &'a Dir,
    name: String,
    retained: bool,
}

impl<'a> Created<'a> {
    fn open(directory: &'a Dir, name: String) -> Result<(Self, File), RepairError> {
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = directory
            .open_with(&name, &options)
            .map_err(|_| RepairError::Write)?;
        Ok((
            Self {
                directory,
                name,
                retained: false,
            },
            file,
        ))
    }

    fn keep(mut self) {
        self.retained = true;
    }
}

impl Drop for Created<'_> {
    fn drop(&mut self) {
        if !self.retained {
            let _ = self.directory.remove_file(&self.name);
        }
    }
}
