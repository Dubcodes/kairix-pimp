use chrono::Utc;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

use crate::{backup, fs_safe};

pub(crate) const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_GENERATIONS: usize = 10_000;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryResult {
    pub root: String,
    pub manifests_inspected: usize,
    pub registered: usize,
    pub already_registered: usize,
    pub issues: Vec<String>,
    #[serde(skip)]
    pub jobs: Vec<backup::BackupJob>,
}

pub fn discover(
    selected_root: &Path,
    known_jobs: &[backup::BackupJob],
    project_names: &HashMap<String, String>,
) -> Result<DiscoveryResult, String> {
    let selected_root = selected_root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve selected backup root: {error}"))?;
    if !selected_root.is_dir() {
        return Err("Selected backup root is not a directory".into());
    }
    let (destination_root, generations_root) = if selected_root
        .file_name()
        .and_then(|value| value.to_str())
        == Some("Kairix PIMP Backups")
    {
        let destination = selected_root
            .parent()
            .ok_or("Backup generations root has no destination parent")?
            .canonicalize()
            .map_err(|error| format!("Cannot resolve backup destination parent: {error}"))?;
        (destination, selected_root)
    } else {
        let tree = selected_root.join("Kairix PIMP Backups");
        let tree = tree
            .canonicalize()
            .map_err(|error| format!("No Kairix PIMP backup generations were found: {error}"))?;
        if !fs_safe::within(&selected_root, &tree) || !tree.is_dir() {
            return Err("Backup generations escaped the selected root".into());
        }
        (selected_root, tree)
    };
    let volume_id = backup::destination_volume_identity(&destination_root)?;
    let mut result = DiscoveryResult {
        root: destination_root.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let mut observed = HashMap::<String, (backup::BackupManifest, PathBuf)>::new();
    for entry in WalkDir::new(&generations_root)
        .min_depth(2)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
    {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result
                    .issues
                    .push(format!("Unreadable backup entry: {error}"));
                continue;
            }
        };
        if entry.file_type().is_symlink() {
            result.issues.push(format!(
                "Linked backup path was ignored: {}",
                entry.path().display()
            ));
            continue;
        }
        if !entry.file_type().is_file()
            || entry.file_name().to_str() != Some(backup::BACKUP_MANIFEST_NAME)
        {
            continue;
        }
        if result.manifests_inspected >= MAX_GENERATIONS {
            return Err("Backup discovery exceeded the supported generation limit".into());
        }
        result.manifests_inspected += 1;
        let generation = entry
            .path()
            .parent()
            .ok_or("Backup manifest has no generation directory")?
            .canonicalize()
            .map_err(|error| format!("Cannot resolve backup generation: {error}"))?;
        if !fs_safe::within(&generations_root, &generation) {
            result
                .issues
                .push("A backup generation escaped the selected root".into());
            continue;
        }
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Cannot inspect backup manifest: {error}"))?;
        if metadata.len() == 0 || metadata.len() > MAX_MANIFEST_BYTES {
            result.issues.push(format!(
                "Backup manifest has an unsupported size: {}",
                entry.path().display()
            ));
            continue;
        }
        let manifest: backup::BackupManifest = match fs::read(entry.path())
            .map_err(|error| error.to_string())
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
        {
            Ok(manifest) => manifest,
            Err(error) => {
                result.issues.push(format!(
                    "Invalid backup manifest {}: {error}",
                    entry.path().display()
                ));
                continue;
            }
        };
        if let Err(error) = validate_manifest(&manifest) {
            result.issues.push(format!(
                "Unsupported backup manifest {}: {error}",
                entry.path().display()
            ));
            continue;
        }
        if let Some((other, other_path)) = observed.get(&manifest.backup_id) {
            if other != &manifest || other_path != &generation {
                result.issues.push(format!(
                    "Backup ID {} appears in conflicting generations",
                    manifest.backup_id
                ));
            }
            continue;
        }
        observed.insert(
            manifest.backup_id.clone(),
            (manifest.clone(), generation.clone()),
        );
        let generation_relative_path = generation
            .strip_prefix(&destination_root)
            .map_err(|_| "Backup generation is outside the selected destination")?
            .to_string_lossy()
            .replace('\\', "/");
        let now = Utc::now().to_rfc3339();
        let job = backup::BackupJob {
            schema_version: manifest.schema_version,
            id: manifest.backup_id.clone(),
            project_id: manifest.project_id.clone(),
            project_name: project_names
                .get(&manifest.project_id)
                .cloned()
                .unwrap_or_else(|| manifest.project_id.clone()),
            source_root: String::new(),
            destination_root: destination_root.to_string_lossy().into_owned(),
            generation_path: generation.to_string_lossy().into_owned(),
            generation_relative_path,
            destination_volume_id: volume_id.clone(),
            state: "verified".into(),
            created_at: manifest.created_at.clone(),
            updated_at: now,
            files_completed: manifest.source_file_count,
            bytes_completed: manifest.source_bytes,
            current_file: None,
            error: None,
            files_reused: 0,
            bytes_reused: 0,
            evidence: vec![],
            manifest,
        };
        if let Err(error) = backup::verify_backup(&job) {
            result.issues.push(format!(
                "Generation {} failed independent verification: {error}",
                job.generation_path
            ));
            continue;
        }
        if let Some(existing) = known_jobs.iter().find(|existing| existing.id == job.id) {
            let same_generation = PathBuf::from(&existing.generation_path)
                .canonicalize()
                .is_ok_and(|path| path == generation);
            if existing.manifest == job.manifest && same_generation {
                result.already_registered += 1;
            } else {
                result.issues.push(format!(
                    "Backup ID {} conflicts with existing device-local history",
                    job.id
                ));
            }
            continue;
        }
        result.registered += 1;
        result.jobs.push(job);
    }
    result.issues.sort();
    result.issues.dedup();
    Ok(result)
}

pub(crate) fn validate_manifest(manifest: &backup::BackupManifest) -> Result<(), String> {
    if !matches!(manifest.schema_version, 1 | 2) {
        return Err(format!(
            "schema {} is not supported",
            manifest.schema_version
        ));
    }
    if manifest.backup_id.trim().is_empty() || manifest.project_id.trim().is_empty() {
        return Err("stable backup and project IDs are required".into());
    }
    if manifest.assets.is_empty() || manifest.source_file_count != manifest.assets.len() {
        return Err("file count does not match the complete asset list".into());
    }
    let mut paths = HashSet::new();
    let mut bytes = 0_u64;
    for asset in &manifest.assets {
        fs_safe::validate_relative(&asset.relative_path)?;
        if !paths.insert(asset.relative_path.to_lowercase()) {
            return Err("asset paths are duplicated".into());
        }
        if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|value| value.is_ascii_hexdigit())
        {
            return Err(format!("{} has an invalid SHA-256", asset.relative_path));
        }
        if manifest.schema_version == 2 && asset.object_relative_path.is_none() {
            return Err(format!(
                "{} has no immutable object reference",
                asset.relative_path
            ));
        }
        if let Some(object) = asset.object_relative_path.as_deref() {
            fs_safe::validate_relative(object)?;
        }
        bytes = bytes
            .checked_add(asset.size_bytes)
            .ok_or("manifest byte count exceeds the supported range")?;
    }
    if bytes != manifest.source_bytes {
        return Err("byte count does not match the complete asset list".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn fixture(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(".test-tmp")
            .join(format!("backup-discovery-{name}-{}", Uuid::new_v4()));
        let source = root.join("source");
        let destination = root.join("external");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        (root, source, destination)
    }

    #[test]
    fn discovers_verified_schema_one_generation_without_local_history() {
        let (root, source, destination) = fixture("schema-one");
        fs::write(source.join("clip.mp4"), b"schema one").unwrap();
        let mut original = backup::plan_backup("project-a", "A", &source, &destination).unwrap();
        backup::execute_backup(&mut original, |_| Ok(())).unwrap();
        let result = discover(&destination, &[], &HashMap::new()).unwrap();
        assert_eq!(result.registered, 1);
        assert_eq!(result.jobs[0].id, original.id);
        assert_eq!(result.jobs[0].manifest.schema_version, 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovers_verified_schema_two_generation_and_is_idempotent() {
        let (root, source, destination) = fixture("schema-two");
        fs::write(source.join("clip.mp4"), b"schema two").unwrap();
        let mut original =
            crate::incremental_backup::plan("project-a", "A", &source, &destination, None).unwrap();
        crate::incremental_backup::execute(&mut original, None, || false, |_| Ok(())).unwrap();
        let result = discover(&destination, &[], &HashMap::new()).unwrap();
        assert_eq!(result.registered, 1);
        let repeated = discover(&destination, &result.jobs, &HashMap::new()).unwrap();
        assert_eq!(repeated.registered, 0);
        assert_eq!(repeated.already_registered, 1);
        fs::remove_dir_all(root).unwrap();
    }
}
