use chrono::Utc;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use walkdir::WalkDir;

use crate::{
    backup::{
        self, BackupAsset, BackupAssetEvidence, BackupJob, BackupManifest, BACKUP_MANIFEST_NAME,
        BACKUP_SCHEMA_VERSION,
    },
    file_continuity::{
        create_staging_file, evidence_for_handle, file_identity, open_protected_read,
        sha256_for_handle,
    },
    fs_safe,
};

pub(crate) const OBJECT_ROOT: &str = "Kairix PIMP Backups/objects/sha256";

pub fn plan(
    project_id: &str,
    project_name: &str,
    source_root: &Path,
    destination_root: &Path,
    parent: Option<&BackupJob>,
) -> Result<BackupJob, String> {
    let source_root = source_root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve project source: {error}"))?;
    let destination_root = destination_root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve backup destination: {error}"))?;
    if !destination_root.is_dir() {
        return Err("Backup destination is not a directory".into());
    }
    if fs_safe::within(&source_root, &destination_root)
        || fs_safe::within(&destination_root, &source_root)
    {
        return Err("Backup source and destination must not overlap".into());
    }
    let destination_volume_id = backup::destination_volume_identity(&destination_root)?;
    let parent = parent.filter(|job| {
        job.state == "verified"
            && job.project_id == project_id
            && job.destination_volume_id == destination_volume_id
            && PathBuf::from(&job.destination_root)
                .canonicalize()
                .is_ok_and(|root| root == destination_root)
    });
    let mut assets = Vec::new();
    let mut evidence = Vec::new();
    for entry in WalkDir::new(&source_root).follow_links(false).into_iter() {
        let entry = entry.map_err(|error| format!("Cannot inventory project backup: {error}"))?;
        if entry.file_type().is_symlink() {
            return Err(format!(
                "Project backup refuses symbolic links: {}",
                entry.path().display()
            ));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(&source_root)
            .map_err(|_| "Project backup inventory escaped its source root")?;
        let relative_path = relative.to_string_lossy().replace('\\', "/");
        fs_safe::validate_relative(&relative_path)?;
        let snapshot = fs_safe::snapshot(entry.path())?;
        assets.push(BackupAsset {
            relative_path: relative_path.clone(),
            size_bytes: snapshot.length,
            sha256: String::new(),
            modified_millis: millis(snapshot.modified_millis),
            object_relative_path: None,
        });
        evidence.push(BackupAssetEvidence {
            relative_path,
            source_identity: file_identity(entry.path())?,
            source_modified_millis: millis(snapshot.modified_millis),
            source_modified_nanos: modified_nanos(entry.path())?,
            ..Default::default()
        });
    }
    assets.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    evidence.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    if assets.is_empty() {
        return Err("The project folder contains no files to back up".into());
    }
    let source_bytes = assets.iter().try_fold(0_u64, |total, asset| {
        total
            .checked_add(asset.size_bytes)
            .ok_or_else(|| "Backup size exceeds the supported range".to_string())
    })?;
    let backup_id = Uuid::new_v4().to_string();
    let created_at = Utc::now().to_rfc3339();
    let safe_project_id: String = project_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let generation_relative_path = PathBuf::from("Kairix PIMP Backups")
        .join(safe_project_id)
        .join(format!(
            "{}-{}",
            Utc::now().format("%Y%m%dT%H%M%SZ"),
            &backup_id[..8]
        ));
    let generation_path = destination_root.join(&generation_relative_path);
    Ok(BackupJob {
        schema_version: BACKUP_SCHEMA_VERSION,
        id: backup_id.clone(),
        project_id: project_id.into(),
        project_name: project_name.into(),
        source_root: source_root.to_string_lossy().into_owned(),
        destination_root: destination_root.to_string_lossy().into_owned(),
        generation_path: generation_path.to_string_lossy().into_owned(),
        generation_relative_path: generation_relative_path
            .to_string_lossy()
            .replace('\\', "/"),
        destination_volume_id,
        state: "prepared".into(),
        created_at: created_at.clone(),
        updated_at: created_at.clone(),
        files_completed: 0,
        bytes_completed: 0,
        current_file: None,
        error: None,
        files_reused: 0,
        bytes_reused: 0,
        evidence,
        manifest: BackupManifest {
            schema_version: BACKUP_SCHEMA_VERSION,
            backup_id,
            project_id: project_id.into(),
            created_at,
            source_file_count: assets.len(),
            source_bytes,
            collection_complete: false,
            backup_kind: "incremental-object-store".into(),
            parent_backup_id: parent.map(|job| job.id.clone()),
            assets,
        },
    })
}

pub fn execute(
    job: &mut BackupJob,
    parent: Option<&BackupJob>,
    cancelled: impl Fn() -> bool,
    mut checkpoint: impl FnMut(&BackupJob) -> Result<(), String>,
) -> Result<(), String> {
    if job.schema_version != BACKUP_SCHEMA_VERSION
        || job.manifest.schema_version != BACKUP_SCHEMA_VERSION
    {
        return Err("Incremental execution requires a schema-2 backup job".into());
    }
    let source_root = PathBuf::from(&job.source_root)
        .canonicalize()
        .map_err(|error| format!("Project source is unavailable: {error}"))?;
    let destination_root = PathBuf::from(&job.destination_root)
        .canonicalize()
        .map_err(|error| format!("Backup destination is unavailable: {error}"))?;
    if backup::destination_volume_identity(&destination_root)? != job.destination_volume_id {
        return terminal(
            job,
            "needs-attention",
            "The selected path now resolves to a different destination volume",
            &mut checkpoint,
        );
    }
    let generation_marker = fs_safe::resolve_for_create(
        &destination_root,
        &format!("{}/.pimp-generation-root", job.generation_relative_path),
    )?;
    let generation = generation_marker
        .parent()
        .ok_or("Backup generation has no parent directory")?
        .to_path_buf();
    job.generation_path = generation.to_string_lossy().into_owned();
    let staging_marker = fs_safe::resolve_for_create(
        &destination_root,
        &format!(".kairix-pimp-backup-staging/{}/.pimp-staging-root", job.id),
    )?;
    let staging = staging_marker
        .parent()
        .ok_or("Backup staging path is invalid")?
        .to_path_buf();

    job.state = "copying".into();
    job.error = None;
    job.files_completed = 0;
    job.bytes_completed = 0;
    job.files_reused = 0;
    job.bytes_reused = 0;
    backup::touch(job);
    checkpoint(job)?;

    let mut candidates = HashMap::new();
    if let Some(parent) = parent.filter(|candidate| {
        Some(candidate.id.as_str()) == job.manifest.parent_backup_id.as_deref()
            && candidate.state == "verified"
    }) {
        for evidence in &parent.evidence {
            if !evidence.source_identity.is_empty() {
                candidates.insert(evidence.source_identity.clone(), (parent, evidence));
            }
        }
    }

    for index in 0..job.manifest.assets.len() {
        if cancelled() {
            return terminal(
                job,
                "cancelled",
                "Backup cancelled safely; immutable stored objects remain reusable",
                &mut checkpoint,
            );
        }
        let relative_path = job.manifest.assets[index].relative_path.clone();
        job.current_file = Some(relative_path.clone());
        backup::touch(job);
        checkpoint(job)?;
        let source = fs_safe::resolve_existing(&source_root, &relative_path)?;
        let source_before = evidence_for_handle(&open_protected_read(&source)?)?;
        let source_nanos = modified_nanos(&source)?;
        let planned_evidence = job
            .evidence
            .iter()
            .find(|item| item.relative_path == relative_path)
            .cloned()
            .ok_or("Backup plan lost its file identity evidence")?;
        if source_before.identity != planned_evidence.source_identity
            || source_before.length != job.manifest.assets[index].size_bytes
            || millis(source_before.modified_millis) != planned_evidence.source_modified_millis
            || source_nanos != planned_evidence.source_modified_nanos
        {
            return terminal(
                job,
                "needs-attention",
                &format!("Source changed after metadata inventory: {relative_path}"),
                &mut checkpoint,
            );
        }

        let mut reused = false;
        if !job.manifest.assets[index].sha256.is_empty() {
            reused = stored_evidence_matches(job, index, &destination_root)?;
        }
        if !reused {
            if let Some((parent_job, parent_evidence)) = candidates.get(&source_before.identity) {
                if parent_evidence.source_modified_millis == millis(source_before.modified_millis)
                    && parent_evidence.source_modified_nanos.is_some()
                    && parent_evidence.source_modified_nanos == source_nanos
                    && source_before.length == job.manifest.assets[index].size_bytes
                {
                    if let Some(parent_asset) = parent_job
                        .manifest
                        .assets
                        .iter()
                        .find(|asset| asset.relative_path == parent_evidence.relative_path)
                    {
                        if stored_asset_evidence_matches(parent_job, parent_asset, parent_evidence)?
                        {
                            job.manifest.assets[index].sha256 = parent_asset.sha256.clone();
                            job.manifest.assets[index].object_relative_path =
                                parent_asset.object_relative_path.clone();
                            let stored = backup::resolve_backup_asset(
                                parent_job,
                                &backup::verify_backup_location(parent_job)?,
                                parent_asset,
                            )?;
                            update_stored_evidence(job, &relative_path, &stored)?;
                            reused = true;
                        }
                    }
                }
            }
        }
        if !reused {
            let stored = store_changed_asset(
                job,
                index,
                &source,
                &source_before,
                &destination_root,
                &staging,
                &cancelled,
            );
            if let Err(error) = stored {
                if error == "__cancelled__" {
                    return terminal(
                        job,
                        "cancelled",
                        "Backup cancelled safely during content transfer",
                        &mut checkpoint,
                    );
                }
                return terminal(job, "needs-attention", &error, &mut checkpoint);
            }
        }
        if evidence_for_handle(&open_protected_read(&source)?)? != source_before {
            return terminal(
                job,
                "needs-attention",
                &format!("Source changed during backup: {relative_path}"),
                &mut checkpoint,
            );
        }
        mirror_portable_asset(job, index, &generation)?;
        job.files_completed += 1;
        job.bytes_completed = job
            .bytes_completed
            .saturating_add(job.manifest.assets[index].size_bytes);
        if reused {
            job.files_reused += 1;
            job.bytes_reused = job
                .bytes_reused
                .saturating_add(job.manifest.assets[index].size_bytes);
        }
        backup::touch(job);
        checkpoint(job)?;
    }

    if cancelled() {
        return terminal(
            job,
            "cancelled",
            "Backup cancelled safely before manifest publication",
            &mut checkpoint,
        );
    }
    job.state = "verifying".into();
    job.current_file = None;
    backup::touch(job);
    checkpoint(job)?;
    if let Err(error) = verify_cancellable(job, &cancelled) {
        if error == "__cancelled__" {
            return terminal(
                job,
                "cancelled",
                "Backup cancelled safely during independent verification",
                &mut checkpoint,
            );
        }
        return terminal(job, "needs-attention", &error, &mut checkpoint);
    }
    if let Err(error) = revalidate_source_inventory(job, &source_root, &cancelled) {
        if error == "__cancelled__" {
            return terminal(
                job,
                "cancelled",
                "Backup cancelled safely during final source revalidation",
                &mut checkpoint,
            );
        }
        return terminal(job, "needs-attention", &error, &mut checkpoint);
    }
    let manifest_path = generation.join(BACKUP_MANIFEST_NAME);
    if manifest_path.exists() {
        let bytes = fs::read(&manifest_path)
            .map_err(|error| format!("Cannot read committed backup manifest: {error}"))?;
        let committed: BackupManifest = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Committed backup manifest is invalid: {error}"))?;
        if committed != job.manifest {
            return terminal(
                job,
                "needs-attention",
                "Backup manifest destination contains different evidence and was left untouched",
                &mut checkpoint,
            );
        }
    } else {
        backup::write_new_json(&manifest_path, &job.manifest)?;
    }
    if let Err(error) = revalidate_source_inventory(job, &source_root, &cancelled) {
        if error == "__cancelled__" {
            return terminal(
                job,
                "cancelled",
                "Backup cancelled safely after manifest publication",
                &mut checkpoint,
            );
        }
        return terminal(job, "needs-attention", &error, &mut checkpoint);
    }
    job.state = "verified".into();
    job.error = None;
    backup::touch(job);
    checkpoint(job)
}

fn store_changed_asset(
    job: &mut BackupJob,
    index: usize,
    source: &Path,
    source_before: &crate::file_continuity::ContinuityEvidence,
    destination_root: &Path,
    staging: &Path,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let staged = fs_safe::resolve_for_create(staging, &format!("objects/{}.part", Uuid::new_v4()))?;
    let mut input = open_protected_read(source)?;
    if evidence_for_handle(&input)? != *source_before {
        return Err("Source identity changed before content read".into());
    }
    let mut output = create_staging_file(&staged)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        if cancelled() {
            drop(output);
            let _ = fs::remove_file(&staged);
            return Err("__cancelled__".into());
        }
        let read = input.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        digest.update(&buffer[..read]);
    }
    output.sync_all().map_err(|error| error.to_string())?;
    let hash = format!("{:x}", digest.finalize());
    if evidence_for_handle(&input)? != *source_before {
        let _ = fs::remove_file(&staged);
        return Err("Source identity changed during content read".into());
    }
    let staged_evidence = evidence_for_handle(&output)?;
    if staged_evidence.length != source_before.length || sha256_for_handle(&mut output)? != hash {
        let _ = fs::remove_file(&staged);
        return Err("Independent staged-object verification failed".into());
    }
    drop(output);
    let object_relative = format!("{}/{}/{}", OBJECT_ROOT, &hash[..2], hash);
    let object = fs_safe::resolve_for_create(destination_root, &object_relative)?;
    if object.exists() {
        let existing = fs_safe::resolve_existing(destination_root, &object_relative)?;
        let snapshot = fs_safe::snapshot(&existing)?;
        if snapshot.length != source_before.length || crate::sha256(&existing)? != hash {
            let _ = fs::remove_file(&staged);
            return Err("Immutable backup object is occupied by conflicting bytes".into());
        }
        fs::remove_file(&staged).map_err(|error| error.to_string())?;
    } else if let Err(error) = fs_safe::promote_no_overwrite(&staged, &object) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Cannot publish immutable backup object: {error}"));
    }
    job.manifest.assets[index].sha256 = hash;
    job.manifest.assets[index].object_relative_path = Some(object_relative);
    let relative = job.manifest.assets[index].relative_path.clone();
    update_stored_evidence(job, &relative, &object)
}

fn verify_cancellable(job: &BackupJob, cancelled: &impl Fn() -> bool) -> Result<(), String> {
    let generation = backup::verify_backup_location(job)?;
    for asset in &job.manifest.assets {
        if cancelled() {
            return Err("__cancelled__".into());
        }
        let path = backup::resolve_backup_asset(job, &generation, asset)?;
        if fs_safe::snapshot(&path)?.length != asset.size_bytes
            || hash_cancellable(&path, cancelled)? != asset.sha256
        {
            return Err(format!(
                "Backup verification failed for {}",
                asset.relative_path
            ));
        }
        if asset.relative_path == crate::project_finalization::PORTABLE_METADATA_FILENAME
            || asset.relative_path.starts_with(".pimp-portable/")
        {
            let portable = fs_safe::resolve_existing(&generation, &asset.relative_path)?;
            if fs_safe::snapshot(&portable)?.length != asset.size_bytes
                || hash_cancellable(&portable, cancelled)? != asset.sha256
            {
                return Err(format!(
                    "Portable generation asset verification failed for {}",
                    asset.relative_path
                ));
            }
        }
    }
    Ok(())
}

fn hash_cancellable(path: &Path, cancelled: &impl Fn() -> bool) -> Result<String, String> {
    let mut file = open_protected_read(path)?;
    let before = evidence_for_handle(&file)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        if cancelled() {
            return Err("__cancelled__".into());
        }
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    if evidence_for_handle(&file)? != before {
        return Err("Stored object identity changed during verification".into());
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn stored_evidence_matches(
    job: &BackupJob,
    index: usize,
    destination_root: &Path,
) -> Result<bool, String> {
    let asset = &job.manifest.assets[index];
    let Some(relative) = asset.object_relative_path.as_deref() else {
        return Ok(false);
    };
    let Some(evidence) = job
        .evidence
        .iter()
        .find(|item| item.relative_path == asset.relative_path)
    else {
        return Ok(false);
    };
    let path = match fs_safe::resolve_existing(destination_root, relative) {
        Ok(path) => path,
        Err(_) => return Ok(false),
    };
    evidence_matches(&path, asset, evidence)
}

fn stored_asset_evidence_matches(
    job: &BackupJob,
    asset: &BackupAsset,
    evidence: &BackupAssetEvidence,
) -> Result<bool, String> {
    let generation = backup::verify_backup_location(job)?;
    let path = match backup::resolve_backup_asset(job, &generation, asset) {
        Ok(path) => path,
        Err(_) => return Ok(false),
    };
    evidence_matches(&path, asset, evidence)
}

fn evidence_matches(
    path: &Path,
    asset: &BackupAsset,
    evidence: &BackupAssetEvidence,
) -> Result<bool, String> {
    if evidence.stored_identity.is_empty() || asset.sha256.is_empty() {
        return Ok(false);
    }
    let current = evidence_for_handle(&open_protected_read(path)?)?;
    Ok(current.length == asset.size_bytes
        && current.identity == evidence.stored_identity
        && millis(current.modified_millis) == evidence.stored_modified_millis
        && evidence.stored_modified_nanos.is_some()
        && modified_nanos(path)? == evidence.stored_modified_nanos)
}

fn update_stored_evidence(
    job: &mut BackupJob,
    relative_path: &str,
    path: &Path,
) -> Result<(), String> {
    let current = evidence_for_handle(&open_protected_read(path)?)?;
    let evidence = job
        .evidence
        .iter_mut()
        .find(|item| item.relative_path == relative_path)
        .ok_or("Backup plan lost its local evidence record")?;
    evidence.stored_identity = current.identity;
    evidence.stored_modified_millis = millis(current.modified_millis);
    evidence.stored_modified_nanos = modified_nanos(path)?;
    Ok(())
}

fn revalidate_source_inventory(
    job: &BackupJob,
    source_root: &Path,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let planned = job
        .manifest
        .assets
        .iter()
        .map(|asset| (asset.relative_path.as_str(), asset))
        .collect::<HashMap<_, _>>();
    let evidence = job
        .evidence
        .iter()
        .map(|item| (item.relative_path.as_str(), item))
        .collect::<HashMap<_, _>>();
    let mut observed = 0_usize;
    for entry in WalkDir::new(source_root).follow_links(false).into_iter() {
        if cancelled() {
            return Err("__cancelled__".into());
        }
        let entry = entry.map_err(|error| format!("Cannot revalidate backup source: {error}"))?;
        if entry.file_type().is_symlink() {
            return Err(format!(
                "Project backup source gained a symbolic link: {}",
                entry.path().display()
            ));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(source_root)
            .map_err(|_| "Backup source revalidation escaped its root")?
            .to_string_lossy()
            .replace('\\', "/");
        let Some(asset) = planned.get(relative.as_str()) else {
            return Err(format!(
                "Project source gained a file during backup: {relative}"
            ));
        };
        let Some(expected) = evidence.get(relative.as_str()) else {
            return Err(format!("Backup evidence is missing for {relative}"));
        };
        let current = evidence_for_handle(&open_protected_read(entry.path())?)?;
        if current.length != asset.size_bytes
            || current.identity != expected.source_identity
            || millis(current.modified_millis) != expected.source_modified_millis
            || modified_nanos(entry.path())? != expected.source_modified_nanos
        {
            return Err(format!("Project source changed during backup: {relative}"));
        }
        observed += 1;
    }
    if observed != planned.len() {
        return Err("Project source files were removed during backup".into());
    }
    Ok(())
}

fn mirror_portable_asset(job: &BackupJob, index: usize, generation: &Path) -> Result<(), String> {
    let asset = &job.manifest.assets[index];
    if asset.relative_path != crate::project_finalization::PORTABLE_METADATA_FILENAME
        && !asset.relative_path.starts_with(".pimp-portable/")
    {
        return Ok(());
    }
    let source = backup::resolve_backup_asset(job, generation, asset)?;
    let destination = fs_safe::resolve_for_create(generation, &asset.relative_path)?;
    if destination.exists() {
        let existing = fs_safe::resolve_existing(generation, &asset.relative_path)?;
        if fs_safe::snapshot(&existing)?.length == asset.size_bytes
            && crate::sha256(&existing)? == asset.sha256
        {
            return Ok(());
        }
        return Err(format!(
            "Portable generation asset collision: {}",
            asset.relative_path
        ));
    }
    let staged_relative = format!(".portable-staging/{}.part", Uuid::new_v4());
    let staged = fs_safe::resolve_for_create(generation, &staged_relative)?;
    backup::copy_and_flush(&source, &staged)?;
    if crate::sha256(&staged)? != asset.sha256 {
        let _ = fs::remove_file(&staged);
        return Err("Portable generation asset verification failed".into());
    }
    fs_safe::promote_no_overwrite(&staged, &destination)
        .map_err(|error| format!("Cannot publish portable generation asset: {error}"))
}

fn terminal(
    job: &mut BackupJob,
    state: &str,
    message: &str,
    checkpoint: &mut impl FnMut(&BackupJob) -> Result<(), String>,
) -> Result<(), String> {
    job.state = state.into();
    job.error = Some(message.into());
    backup::touch(job);
    checkpoint(job)?;
    Err(message.into())
}

fn millis(value: Option<u128>) -> Option<u64> {
    value.and_then(|value| u64::try_from(value).ok())
}

fn modified_nanos(path: &Path) -> Result<Option<String>, String> {
    let metadata = path
        .metadata()
        .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?;
    Ok(metadata
        .modified()
        .ok()
        .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|value| value.as_nanos().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(".test-tmp")
            .join(format!("incremental-{name}-{}", Uuid::new_v4()));
        let source = root.join("source");
        let destination = root.join("external");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        (root, source, destination)
    }

    fn run(job: &mut BackupJob, parent: Option<&BackupJob>) {
        execute(job, parent, || false, |_| Ok(())).unwrap();
    }

    #[test]
    fn unchanged_and_renamed_files_reuse_verified_objects() {
        let (root, source, destination) = fixture("reuse");
        fs::write(source.join("clip.mp4"), b"version one").unwrap();
        fs::write(source.join("project.prproj"), b"project").unwrap();
        let mut first = plan("p", "Project", &source, &destination, None).unwrap();
        run(&mut first, None);
        fs::rename(source.join("clip.mp4"), source.join("renamed.mp4")).unwrap();
        let mut second = plan("p", "Project", &source, &destination, Some(&first)).unwrap();
        run(&mut second, Some(&first));
        assert_eq!(second.files_reused, 2);
        assert!(second
            .manifest
            .assets
            .iter()
            .any(|asset| asset.relative_path == "renamed.mp4"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_and_removed_files_preserve_historical_generation() {
        let (root, source, destination) = fixture("history");
        fs::write(source.join("clip.mp4"), b"old").unwrap();
        fs::write(source.join("removed.wav"), b"audio").unwrap();
        let mut first = plan("p", "Project", &source, &destination, None).unwrap();
        run(&mut first, None);
        let old_hash = first.manifest.assets[0].sha256.clone();
        fs::write(source.join("clip.mp4"), b"new content").unwrap();
        fs::remove_file(source.join("removed.wav")).unwrap();
        let mut second = plan("p", "Project", &source, &destination, Some(&first)).unwrap();
        run(&mut second, Some(&first));
        assert_eq!(second.manifest.assets.len(), 1);
        assert_ne!(second.manifest.assets[0].sha256, old_hash);

        fs::rename(&source, root.join("offline")).unwrap();
        backup::verify_backup(&first).unwrap();
        backup::verify_backup(&second).unwrap();
        let old_manifest = Path::new(&first.generation_path).join(backup::BACKUP_MANIFEST_NAME);
        fs::write(&old_manifest, serde_json::to_vec(&second.manifest).unwrap()).unwrap();
        assert!(backup::verify_backup(&first)
            .unwrap_err()
            .contains("no longer matches"));
        backup::verify_backup(&second).unwrap();
        fs::remove_file(old_manifest).unwrap();
        assert!(backup::verify_backup(&first)
            .unwrap_err()
            .contains("missing"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_backup_reuses_published_objects_and_corruption_fails_closed() {
        let (root, source, destination) = fixture("interrupted");
        fs::write(source.join("a.bin"), b"a").unwrap();
        fs::write(source.join("b.bin"), b"b").unwrap();
        let mut job = plan("p", "Project", &source, &destination, None).unwrap();
        let cancelled = std::cell::Cell::new(false);
        assert!(execute(
            &mut job,
            None,
            || cancelled.get(),
            |snapshot| {
                if snapshot.files_completed == 1 {
                    cancelled.set(true);
                }
                Ok(())
            }
        )
        .is_err());
        cancelled.set(false);
        run(&mut job, None);
        assert!(job.files_reused >= 1);
        let generation = backup::verify_backup_location(&job).unwrap();
        let object =
            backup::resolve_backup_asset(&job, &generation, &job.manifest.assets[0]).unwrap();
        fs::write(object, b"corrupt").unwrap();
        assert!(backup::verify_backup(&job).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn historical_generation_restores_portable_metadata_and_extensions() {
        let (root, source, destination) = fixture("restore");
        fs::write(
            source.join(crate::project_finalization::PORTABLE_METADATA_FILENAME),
            br#"{"schemaVersion":2,"extensions":{"futureTranscript":{"version":1}}}"#,
        )
        .unwrap();
        fs::create_dir_all(source.join(".pimp-portable/thumbnails")).unwrap();
        fs::write(source.join(".pimp-portable/thumbnails/frame.jpg"), b"jpeg").unwrap();
        let mut job = plan("p", "Project", &source, &destination, None).unwrap();
        run(&mut job, None);
        let restore = root.join("restore");
        fs::create_dir(&restore).unwrap();
        backup::restore_backup_test(&job, &restore).unwrap();
        assert!(restore
            .join(crate::project_finalization::PORTABLE_METADATA_FILENAME)
            .is_file());
        assert!(restore
            .join(".pimp-portable/thumbnails/frame.jpg")
            .is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn final_inventory_revalidation_detects_added_removed_and_modified_files() {
        for change in ["added", "removed", "modified"] {
            let (root, source, destination) = fixture(change);
            fs::write(source.join("clip.mp4"), b"original").unwrap();
            let mut job = plan("p", "Project", &source, &destination, None).unwrap();
            let result = execute(
                &mut job,
                None,
                || false,
                |snapshot| {
                    if snapshot.state == "verifying" {
                        match change {
                            "added" => fs::write(source.join("late.xml"), b"late").unwrap(),
                            "removed" => fs::remove_file(source.join("clip.mp4")).unwrap(),
                            "modified" => {
                                fs::write(source.join("clip.mp4"), b"changed bytes").unwrap()
                            }
                            _ => unreachable!(),
                        }
                    }
                    Ok(())
                },
            );
            assert!(result.is_err(), "{change} source change was accepted");
            assert_eq!(job.state, "needs-attention");
            assert!(!Path::new(&job.generation_path)
                .join(BACKUP_MANIFEST_NAME)
                .is_file());
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn identical_published_manifest_is_accepted_after_interruption() {
        let (root, source, destination) = fixture("published-manifest");
        fs::write(source.join("clip.mp4"), b"stable").unwrap();
        let mut job = plan("p", "Project", &source, &destination, None).unwrap();
        run(&mut job, None);
        job.state = "interrupted".into();
        job.files_completed = 0;
        job.bytes_completed = 0;
        run(&mut job, None);
        assert_eq!(job.state, "verified");
        backup::verify_backup(&job).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_millisecond_only_evidence_is_rehashed_not_trusted() {
        let (root, source, destination) = fixture("ambiguous-evidence");
        fs::write(source.join("clip.mp4"), b"stable").unwrap();
        let mut job = plan("p", "Project", &source, &destination, None).unwrap();
        run(&mut job, None);
        job.state = "interrupted".into();
        job.files_completed = 0;
        job.bytes_completed = 0;
        for evidence in &mut job.evidence {
            evidence.source_modified_nanos = None;
            evidence.stored_modified_nanos = None;
        }
        // Simulate a compatible older job being retried: the current inventory
        // gains precise source evidence, while the stored-object evidence stays
        // ambiguous and therefore cannot take the metadata-only reuse path.
        for evidence in &mut job.evidence {
            evidence.source_modified_nanos =
                modified_nanos(&source.join(&evidence.relative_path)).unwrap();
        }
        run(&mut job, None);
        assert_eq!(job.files_reused, 0);
        assert_eq!(job.state, "verified");
        fs::remove_dir_all(root).unwrap();
    }
}
