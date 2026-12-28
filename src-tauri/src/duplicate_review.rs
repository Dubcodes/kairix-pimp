//! Read-only, explicit comparison of distinct Master Bin files. No event writes.
use crate::{
    archive_check, begin_critical_operation, catalogue, catalogue_dir, configure_volume_governor,
    file_continuity::{
        evidence_for_handle, hash_protected_with_progress, open_protected_read, require_single_link,
    },
    load_settings_file,
    premiere_index::source_snapshot,
    relocation_settings_unchanged,
    resource_governor::{Request, VolumeGovernor, VolumeNeed, PRIORITY_EXPLICIT_SCAN},
    volume_resource_id, BackgroundOperation, Catalogue, NativeState,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager, State};

const MAX_FILES: usize = 64;

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    media_id: String,
    relative_path: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Group {
    files: Vec<Selection>,
    sha256: String,
    size_bytes: u64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    media_ids: Vec<String>,
    sha256: String,
    bytes_checked: u64,
    checked_at: String,
}

impl Group {
    fn total(&self) -> Result<u64, String> {
        if !(2..=MAX_FILES).contains(&self.files.len())
            || self.size_bytes == 0
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(
                "Choose 2 to 64 non-empty files with the same catalogue SHA-256 and size.".into(),
            );
        }
        self.size_bytes
            .checked_mul(self.files.len() as u64)
            .ok_or_else(|| "Comparison size exceeds the supported range".into())
    }

    fn validate(&self, catalogue: &Catalogue) -> Result<(), String> {
        self.total()?;
        let mut paths = HashSet::new();
        let mut ids = HashSet::new();
        for expected in &self.files {
            let mut found = catalogue
                .media
                .iter()
                .filter(|item| item.id == expected.media_id);
            let item = found
                .next()
                .ok_or("A selected recording is missing from the catalogue.")?;
            let path = archive_check::normalized(&item.relative_path);
            if found.next().is_some()
                || !ids.insert(&item.id)
                || !paths.insert(path.clone())
                || item.relative_path != expected.relative_path
                || !item.sha256.eq_ignore_ascii_case(&self.sha256)
                || item.technical.size_bytes != self.size_bytes
                || catalogue.media.iter().any(|other| {
                    other.id != item.id && archive_check::normalized(&other.relative_path) == path
                })
                || catalogue
                    .conflicts
                    .iter()
                    .any(|conflict| conflict.entity_id == item.id)
                || crate::ignored(Path::new(&item.relative_path))
                || path
                    .split('/')
                    .any(|part| part.eq_ignore_ascii_case(".pimp"))
            {
                return Err("The selected paths or catalogue identities changed or conflict. Refresh the review.".into());
            }
            crate::fs_safe::validate_relative(&item.relative_path)?;
        }
        Ok(())
    }
}

struct Checked {
    path: PathBuf,
    volume: String,
    handle: File,
    snapshot: String,
}

fn resolve(root: &Path, name: &str) -> Result<PathBuf, String> {
    archive_check::local_path(root, name)?
        .ok_or_else(|| format!("Unavailable on this device: {name}"))
}

fn verify(
    group: &Group,
    governor: &VolumeGovernor,
    reload: impl Fn() -> Result<(PathBuf, Catalogue), String>,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(usize, u64, &str),
) -> Result<Report, String> {
    let running = || {
        if cancelled() {
            Err("Duplicate check cancelled safely.".to_owned())
        } else {
            Ok(())
        }
    };
    running()?;
    let (root, catalogue) = reload()?;
    group.validate(&catalogue)?;
    let mut checked = Vec::new();
    let mut identities = HashSet::new();
    for (i, expected) in group.files.iter().enumerate() {
        running()?;
        let name = &expected.relative_path;
        let base = group.size_bytes * i as u64;
        progress(i, base, "Waiting for storage");
        let path = resolve(&root, name)?;
        let volume = volume_resource_id(&path)?;
        let mut permit = governor.acquire(
            Request::new(
                "Check duplicate files",
                PRIORITY_EXPLICIT_SCAN,
                false,
                vec![VolumeNeed::read(volume.clone())],
            ),
            &cancelled,
        )?;
        running()?;
        if resolve(&root, name)? != path || volume_resource_id(&path)? != volume {
            return Err(format!("Storage changed before checking {name}"));
        }
        let initial = open_protected_read(&path)?;
        require_single_link(&initial)?;
        let before = evidence_for_handle(&initial)?;
        if before.length != group.size_bytes || !identities.insert(before.identity.clone()) {
            return Err(format!("Size changed or file identity is shared: {name}"));
        }
        let snapshot = source_snapshot(&initial)?;
        progress(i, base, "Checking SHA-256");
        let mut last_update = std::time::Instant::now();
        let mut bytes = 0u64;
        let result = hash_protected_with_progress(&path, &cancelled, |count| {
            bytes = bytes.saturating_add(count);
            if last_update.elapsed().as_millis() >= 200 || bytes == before.length {
                progress(i, base.saturating_add(bytes), "Checking SHA-256");
                last_update = std::time::Instant::now();
            }
        });
        permit.add_bytes_for(&volume, bytes, 0);
        let (hash, evidence, handle) = result?;
        if evidence != before
            || source_snapshot(&handle)? != snapshot
            || !hash.eq_ignore_ascii_case(&group.sha256)
        {
            return Err(format!(
                "File changed or SHA-256 did not match the catalogue: {name}"
            ));
        }
        checked.push(Checked {
            path,
            volume,
            handle,
            snapshot,
        });
    }
    running()?;
    progress(checked.len(), group.total()?, "Rechecking file identities");
    let (current, catalogue) = reload()?;
    if current != root {
        return Err("The Master Bin changed during the check.".into());
    }
    group.validate(&catalogue)?;
    for (expected, held) in group.files.iter().zip(&checked) {
        running()?;
        let path = resolve(&current, &expected.relative_path)?;
        if path != held.path || volume_resource_id(&path)? != held.volume {
            return Err("Storage changed during duplicate verification.".into());
        }
        let file = open_protected_read(&path)?;
        require_single_link(&file)?;
        if source_snapshot(&file)? != held.snapshot
            || source_snapshot(&held.handle)? != held.snapshot
        {
            return Err(format!(
                "File changed during verification: {}",
                expected.relative_path
            ));
        }
    }
    running()?;
    Ok(Report {
        media_ids: group
            .files
            .iter()
            .map(|entry| entry.media_id.clone())
            .collect(),
        sha256: group.sha256.clone(),
        bytes_checked: group.total()?,
        checked_at: Utc::now().to_rfc3339(),
    })
}

pub(crate) fn cancel(state: &NativeState, id: &str) -> Result<(), String> {
    let mut guard = state.duplicate_review_status.lock().unwrap();
    if let Some(active) = guard.as_mut().filter(|active| active.id == id) {
        active.state = "cancelling".into();
        active.cancellable = false;
        active.stage = "Stopping duplicate check".into();
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn verify_duplicate_group(
    app: AppHandle,
    state: State<'_, NativeState>,
    operation_id: String,
    group: Group,
) -> Result<Report, String> {
    let _operation = begin_critical_operation(&state.operations, "duplicate verification")?;
    let total = group.total()?;
    if !operation_id.starts_with("duplicate-review:") || operation_id.len() > 80 {
        return Err("Invalid duplicate check identifier".into());
    }
    {
        let mut guard = state.duplicate_review_status.lock().unwrap();
        if guard.is_some() {
            return Err("A duplicate check is already running.".into());
        }
        let now = Utc::now().to_rfc3339();
        *guard = Some(BackgroundOperation {
            id: operation_id.clone(),
            kind: "duplicate-review".into(),
            title: "Check duplicate files".into(),
            state: "running".into(),
            stage: "Checking catalogue".into(),
            current_item: None,
            completed_items: 0,
            total_items: Some(group.files.len()),
            bytes_completed: 0,
            bytes_total: Some(total),
            counts: Default::default(),
            cancellable: true,
            pausable: false,
            retryable: false,
            error: None,
            started_at: now.clone(),
            updated_at: now,
        });
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<NativeState>();
        let settings = load_settings_file(&app)?;
        configure_volume_governor(&state, &settings);
        let reload = || {
            let current = load_settings_file(&app)?;
            if !relocation_settings_unchanged(&settings, &current) {
                return Err("Library settings changed during verification.".into());
            }
            let master = Path::new(&current.master_bin_path);
            if !master.is_absolute() {
                return Err("Configure a Master Bin first.".into());
            }
            let root = master
                .canonicalize()
                .map_err(|e| format!("Cannot resolve Master Bin: {e}"))?;
            Ok((root, catalogue::load(&catalogue_dir(&current)?)?))
        };
        verify(
            &group,
            &state.volume_governor,
            reload,
            || {
                state
                    .duplicate_review_status
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_none_or(|op| op.state == "cancelling")
            },
            |done, bytes, stage| {
                if let Some(op) = state
                    .duplicate_review_status
                    .lock()
                    .unwrap()
                    .as_mut()
                    .filter(|op| op.state == "running")
                {
                    op.stage = stage.into();
                    op.completed_items = done;
                    op.bytes_completed = bytes;
                    op.updated_at = Utc::now().to_rfc3339();
                }
            },
        )
    })
    .await;
    let status = state.duplicate_review_status.lock().unwrap().take();
    if status.is_none_or(|op| op.state == "cancelling") {
        return Err("Duplicate check cancelled safely.".into());
    }
    result.map_err(|e| format!("Duplicate check worker failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs};

    fn fixture() -> (PathBuf, Catalogue, Group) {
        let temp = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../.test-tmp")
            .join(format!("duplicate-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(temp.join("Day")).unwrap();
        let root = temp.canonicalize().unwrap();
        let mut cat = Catalogue::default();
        for name in ["one.mp4", "Day/renamed.mp4", "third.wav"] {
            let path = root.join(name);
            fs::write(&path, b"clip").unwrap();
            let item = crate::new_media(
                &path,
                name.into(),
                None,
                crate::sha256(&path).unwrap(),
                None,
                "unknown".into(),
                false,
            )
            .unwrap();
            cat.media.push(item);
        }
        let group = Group {
            files: cat
                .media
                .iter()
                .take(2)
                .map(|m| Selection {
                    media_id: m.id.clone(),
                    relative_path: m.relative_path.clone(),
                })
                .collect(),
            sha256: cat.media[0].sha256.clone(),
            size_bytes: 4,
        };
        (root, cat, group)
    }

    #[test]
    fn selected_copies_are_hashed_independently_and_no_evidence_is_written() {
        let (root, cat, group) = fixture();
        let governor = VolumeGovernor::default();
        fs::remove_file(root.join("third.wav")).unwrap();
        let read = Cell::new(0);
        let result = verify(
            &group,
            &governor,
            || Ok((root.clone(), cat.clone())),
            || false,
            |_, bytes, _| {
                assert!(bytes >= read.get());
                read.set(bytes)
            },
        )
        .unwrap();
        assert_eq!(result.media_ids.len(), 2);
        assert_eq!(result.bytes_checked, 8);
        assert_eq!(read.get(), 8);
        assert_eq!(result.sha256, group.sha256);
        assert_eq!(governor.snapshot().volumes[0].bytes_read, 8);
        assert_eq!(governor.snapshot().volumes[0].bytes_written, 0);
        assert!(!root.join(".pimp").exists());
        assert_eq!(fs::read(root.join("one.mp4")).unwrap(), b"clip");
        assert_eq!(fs::read(root.join("Day/renamed.mp4")).unwrap(), b"clip");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_hash_missing_file_and_hard_link_are_not_confirmed() {
        let (root, cat, group) = fixture();
        let other = root.join("Day/renamed.mp4");
        let check = || {
            verify(
                &group,
                &VolumeGovernor::default(),
                || Ok((root.clone(), cat.clone())),
                || false,
                |_, _, _| {},
            )
        };
        fs::write(&other, b"else").unwrap();
        assert!(check().unwrap_err().contains("SHA-256"));
        assert_eq!(fs::read(&other).unwrap(), b"else");
        fs::remove_file(&other).unwrap();
        assert!(check().unwrap_err().contains("Unavailable"));
        // Some repository shares cannot create hard links.
        if fs::hard_link(root.join("one.mp4"), &other).is_ok() {
            assert!(check().is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unsafe_ambiguous_and_unbounded_selections_are_refused_before_reads() {
        let (root, mut cat, mut group) = fixture();
        let mut repeated = group.clone();
        repeated.files[1] = repeated.files[0].clone();
        assert!(repeated.validate(&cat).is_err());
        repeated.files = vec![repeated.files[0].clone(); 65];
        assert!(repeated.total().is_err());
        repeated.files.truncate(1);
        assert!(repeated.total().is_err());
        cat.media[2].relative_path = cat.media[0].relative_path.clone();
        assert!(group.validate(&cat).is_err());
        cat.media.pop();
        for bad in [
            "../escaped.mp4",
            ".PIMP/cache.mp4",
            "clip.sync-conflict-test.mp4",
        ] {
            group.files[0].relative_path = bad.into();
            cat.media[0].relative_path = bad.into();
            assert!(group.validate(&cat).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_and_late_catalogue_changes_never_return_a_match() {
        let (root, cat, group) = fixture();
        let governor = VolumeGovernor::default();
        let stop = Cell::new(false);
        let result = verify(
            &group,
            &governor,
            || Ok((root.clone(), cat.clone())),
            || stop.get(),
            |_, bytes, _| {
                if bytes == 4 {
                    stop.set(true)
                }
            },
        );
        assert!(result.unwrap_err().contains("cancel"));
        assert_eq!(governor.snapshot().volumes[0].bytes_read, 4);
        let first = Cell::new(true);
        let result = verify(
            &group,
            &governor,
            || {
                let mut current = cat.clone();
                if !first.replace(false) {
                    current.media[1].relative_path = "moved.mp4".into();
                }
                Ok((root.clone(), current))
            },
            || false,
            |_, _, _| {},
        );
        assert!(result.unwrap_err().contains("changed"));
        fs::remove_dir_all(root).unwrap();
    }
}
