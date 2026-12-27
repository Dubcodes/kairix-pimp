//! Restore a registered generation into a user-selected empty folder and
//! inspect only those dependencies proven by the independent destination read.
use crate::{
    archive_check::{self, Findings},
    backup::{self, BackupJob, BackupManifest, BACKUP_MANIFEST_NAME},
    backup_discovery,
    file_continuity::{
        create_staging_file, evidence_for_handle, hash_with_protected_evidence_cancellable,
        open_protected_read, require_single_link,
    },
    fs_safe, premiere_index, project_discovery,
};
use chrono::Utc;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const PROJECT_LIMIT: usize = 8;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectCheck {
    project_file: String,
    findings: Findings,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestoreTestResult {
    pub backup_id: String,
    pub restore_path: String,
    pub files_verified: usize,
    pub bytes_verified: u64,
    pub verified_at: String,
    pub project_count: usize,
    pub projects: Vec<ProjectCheck>,
}

fn require_running(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        return Err("Restore test cancelled. Files already written have been retained.".into());
    }
    Ok(())
}

fn confirm_manifest(job: &BackupJob, generation: &Path) -> Result<(), String> {
    if backup::verify_backup_location(job)? != generation {
        return Err("Backup generation changed during the restore test".into());
    }
    let path = archive_check::local_path(generation, BACKUP_MANIFEST_NAME)?
        .ok_or("The backup manifest is missing")?;
    let mut bytes = Vec::new();
    open_protected_read(&path)?
        .take(backup_discovery::MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > backup_discovery::MAX_MANIFEST_BYTES {
        return Err("Backup manifest exceeds the supported size".into());
    }
    let manifest: BackupManifest =
        serde_json::from_slice(&bytes).map_err(|e| format!("Cannot read backup manifest: {e}"))?;
    if manifest != job.manifest
        || manifest.backup_id != job.id
        || manifest.project_id != job.project_id
        || manifest.schema_version != job.schema_version
    {
        return Err("The backup manifest no longer matches this verified generation".into());
    }
    Ok(())
}

fn preflight(job: &BackupJob, root: &Path, protected: &[&str]) -> Result<PathBuf, String> {
    if job.state != "verified" {
        return Err("Only a verified backup can be used for a restore test".into());
    }
    let generation = backup::verify_backup_location(job)?;
    confirm_manifest(job, &generation)?;
    backup_discovery::validate_manifest(&job.manifest)?;
    let mut names = HashSet::new();
    for asset in &job.manifest.assets {
        let path = fs_safe::validate_relative(&asset.relative_path)?;
        let key = path.to_string_lossy().replace('\\', "/").to_lowercase();
        if !names.insert(key) {
            return Err("Duplicate restore paths in the manifest".into());
        }
        if let Some(object) = &asset.object_relative_path {
            let expected = format!(
                "{}/{}/{}",
                crate::incremental_backup::OBJECT_ROOT,
                &asset.sha256[..2],
                asset.sha256
            );
            if job.schema_version != 2 || object != &expected {
                return Err("Unexpected backup object path in the manifest".into());
            }
        }
    }
    for name in &names {
        if Path::new(name)
            .ancestors()
            .skip(1)
            .any(|parent| names.contains(parent.to_string_lossy().as_ref()))
        {
            return Err("A restore path conflicts with a parent file in the manifest".into());
        }
    }
    if !root.is_dir()
        || fs::read_dir(root)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Choose an empty folder for the restore test".into());
    }
    let store = Path::new(&job.destination_root)
        .join("Kairix PIMP Backups")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !fs_safe::within(&store, &generation) || generation == store {
        return Err("Generation is outside the registered backup store".into());
    }
    if crate::paths_overlap(root, &generation) || crate::paths_overlap(root, &store) {
        return Err("Choose a restore folder outside the backup store".into());
    }
    for location in protected
        .iter()
        .copied()
        .chain([job.source_root.as_str()])
        .filter(|s| !s.is_empty())
    {
        archive_check::ensure_separate_root(root, location)
            .map_err(|_|"Choose an empty folder outside the original project, Working Projects, Master Bin and catalogue")?;
    }
    Ok(generation)
}

fn copy_staged(
    source: &Path,
    staged: &Path,
    asset: &backup::BackupAsset,
    cancelled: &impl Fn() -> bool,
) -> Result<crate::file_continuity::ContinuityEvidence, String> {
    let mut input = open_protected_read(source)?;
    let before = evidence_for_handle(&input)?;
    if before.length != asset.size_bytes {
        return Err(format!("Backup size changed for {}", asset.relative_path));
    }
    let mut output = create_staging_file(staged)?;
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        require_running(cancelled)?;
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        output
            .write_all(&buffer[..count])
            .map_err(|e| e.to_string())?;
    }
    output.sync_all().map_err(|e| e.to_string())?;
    let written = evidence_for_handle(&output)?;
    drop(output);
    let (hash, checked, file) = hash_with_protected_evidence_cancellable(staged, cancelled)?;
    require_single_link(&file)?;
    if written.identity != checked.identity
        || written.length != checked.length
        || checked.length != asset.size_bytes
        || hash != asset.sha256
        || evidence_for_handle(&input)? != before
    {
        return Err(format!(
            "Restore staging verification failed for {}",
            asset.relative_path
        ));
    }
    Ok(checked)
}

fn inspect_project(
    root: &Path,
    asset: &backup::BackupAsset,
    files: &HashMap<String, String>,
    cancelled: &impl Fn() -> bool,
) -> Result<ProjectCheck, String> {
    let name = &asset.relative_path;
    let path = archive_check::local_path(root, name)?.ok_or("Restored project disappeared")?;
    let mut findings = match premiere_index::index_project_cancellable(
        &path,
        name,
        Utc::now().to_rfc3339(),
        cancelled,
    ) {
        Ok(mut index) => {
            if index.source_fingerprint != asset.sha256 {
                return Err(format!(
                    "Restored project changed during inspection: {name}"
                ));
            }
            let mut findings = archive_check::inspect_restored(root, &mut index, files, cancelled)?;
            if index.status != "supported" || !index.current_evidence_complete {
                findings.issues.push(
                    "Saved project evidence is incomplete. Check the restored project in Premiere."
                        .into(),
                );
            }
            findings
        }
        Err(error) => {
            require_running(cancelled)?;
            Findings {
                issues: vec![format!("Cannot inspect this saved project: {error}")],
                ..Default::default()
            }
        }
    };
    findings.issues.sort();
    findings.issues.dedup();
    Ok(ProjectCheck {
        project_file: name.clone(),
        findings,
    })
}

pub(crate) fn run(
    job: &BackupJob,
    requested: &Path,
    protected: &[&str],
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(&str, usize, usize),
) -> Result<RestoreTestResult, String> {
    require_running(&cancelled)?;
    let root = requested
        .canonicalize()
        .map_err(|e| format!("Cannot resolve restore destination: {e}"))?;
    let assets = &job.manifest.assets;
    progress(
        "Checking the backup manifest and stored files",
        0,
        assets.len(),
    );
    let generation = preflight(job, &root, protected)?;
    let volume = backup::destination_volume_identity(&root)?;
    let recheck = || -> Result<(), String> {
        require_running(&cancelled)?;
        if requested.canonicalize().map_err(|e| e.to_string())? != root
            || backup::destination_volume_identity(&root)? != volume
        {
            return Err("The restore destination changed during verification".into());
        }
        Ok(())
    };
    backup::verify_backup_cancellable(job, &cancelled, |i| {
        progress("Verifying backup files", i, assets.len())
    })?;
    recheck()?;
    if fs::read_dir(&root)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("Restore destination is no longer empty".into());
    }
    let staging = root.join(format!(".kairix-pimp-restore-{}", Uuid::new_v4()));
    fs::create_dir(&staging).map_err(|e| e.to_string())?;
    for (i, asset) in assets.iter().enumerate() {
        progress("Restoring verified files", i, assets.len());
        recheck()?;
        if staging.canonicalize().map_err(|e| e.to_string())? != staging {
            return Err("Restore staging directory changed".into());
        }
        let source = backup::resolve_backup_asset(job, &generation, asset)?;
        let staged = staging.join(format!("{i}.part"));
        let checked = copy_staged(&source, &staged, asset, &cancelled)?;
        recheck()?;
        let target = fs_safe::resolve_for_create(&root, &asset.relative_path)?;
        if target != root.join(fs_safe::validate_relative(&asset.relative_path)?) {
            return Err("Restore destination was redirected before promotion".into());
        }
        if staging.canonicalize().map_err(|e| e.to_string())? != staging
            || evidence_for_handle(&open_protected_read(&staged)?)? != checked
            || backup::verify_backup_location(job)? != generation
        {
            return Err("Restore staging or backup location changed before promotion".into());
        }
        require_running(&cancelled)?;
        fs_safe::promote_no_overwrite(&staged, &target).map_err(|e| {
            if e == "__destination_exists__" {
                format!(
                    "Restore destination collision left untouched: {}",
                    asset.relative_path
                )
            } else {
                e
            }
        })?;
    }
    recheck()?;
    if staging.canonicalize().map_err(|e| e.to_string())? != staging {
        return Err("Restore staging directory changed".into());
    }
    // Only the empty directory created by this operation is removed.
    fs::remove_dir(&staging).map_err(|e| e.to_string())?;
    let mut files = HashMap::new();
    let mut snapshots = Vec::with_capacity(assets.len());
    let mut projects = Vec::new();
    for (i, asset) in assets.iter().enumerate() {
        progress("Rechecking restored files", i, assets.len());
        require_running(&cancelled)?;
        let name = &asset.relative_path;
        let path = archive_check::local_path(&root, name)?.ok_or("Restored file disappeared")?;
        let (hash, evidence, file) = hash_with_protected_evidence_cancellable(&path, &cancelled)?;
        require_single_link(&file)?;
        if hash != asset.sha256 || evidence.length != asset.size_bytes {
            return Err(format!(
                "Independent restore verification failed for {name}"
            ));
        }
        let relative = path
            .strip_prefix(&root)
            .map_err(|_| "Restored file escaped destination")?;
        let key = archive_check::normalized(&relative.to_string_lossy());
        if files.insert(key, evidence.identity).is_some() {
            return Err("Ambiguous restored path".into());
        }
        snapshots.push(premiere_index::source_snapshot(&file)?);
        if relative.components().count() == 1 && project_discovery::is_primary_project_name(name) {
            projects.push(asset);
        }
    }
    projects.sort_by_key(|asset| &asset.relative_path);
    let project_count = projects.len();
    let mut reports = Vec::new();
    for (i, asset) in projects.into_iter().take(PROJECT_LIMIT).enumerate() {
        progress(
            "Checking restored project dependencies",
            i,
            project_count.min(PROJECT_LIMIT),
        );
        reports.push(inspect_project(&root, asset, &files, &cancelled)?);
    }
    for (i, (asset, snapshot)) in assets.iter().zip(snapshots).enumerate() {
        progress("Confirming file identities", i, assets.len());
        require_running(&cancelled)?;
        let path = archive_check::local_path(&root, &asset.relative_path)?
            .ok_or("Restored file disappeared")?;
        let file = open_protected_read(&path)?;
        require_single_link(&file)?;
        if premiere_index::source_snapshot(&file)? != snapshot {
            return Err(format!(
                "Restored file changed during inspection: {}",
                asset.relative_path
            ));
        }
    }
    confirm_manifest(job, &generation)?;
    recheck()?;
    Ok(RestoreTestResult {
        backup_id: job.id.clone(),
        restore_path: root.to_string_lossy().into_owned(),
        files_verified: assets.len(),
        bytes_verified: job.manifest.source_bytes,
        verified_at: Utc::now().to_rfc3339(),
        project_count,
        projects: reports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn fixture() -> (PathBuf, BackupJob, PathBuf) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.test-tmp")
            .join(format!("restore-check-{}", Uuid::new_v4()));
        let source = root.join("source");
        let backup = root.join("backup");
        let restore = root.join("restore");
        fs::create_dir_all(source.join("Media")).unwrap();
        fs::create_dir(&backup).unwrap();
        fs::create_dir(&restore).unwrap();
        fs::write(source.join("Media/clip.mp4"), b"clip").unwrap();
        let project = |path: &str| {
            format!(
                r#"<PremiereData Version="3"><Project>
        <BinProjectItem ObjectUID="root"><Name>Root</Name><ProjectItemContainer><ClipProjectItem ObjectRef="ps"/></ProjectItemContainer></BinProjectItem>
        <ClipProjectItem ObjectID="ps"><Sequence ObjectURef="s"/></ClipProjectItem>
        <ProjectItemContainer><ClipProjectItem ObjectRef="pm"/></ProjectItemContainer>
        <ClipProjectItem ObjectID="pm"><Media ObjectRef="m"/></ClipProjectItem>
        <Media ObjectID="m"><ActualMediaFilePath>{path}</ActualMediaFilePath></Media>
        <Sequence ObjectUID="s"><Name>Cut</Name><VideoClipTrackItem ObjectUID="t"><Media ObjectRef="m"/></VideoClipTrackItem></Sequence>
        <Sequence ObjectURef="s"/><Sequence ObjectURef="s"/></Project></PremiereData>"#
            )
        };
        fs::write(source.join("Cut.prproj"), project("Media/clip.mp4")).unwrap();
        fs::write(
            source.join("External.prproj"),
            project(
                &source
                    .join("Media/clip.mp4")
                    .canonicalize()
                    .unwrap()
                    .to_string_lossy(),
            ),
        )
        .unwrap();
        fs::write(source.join("Missing.prproj"), project("Elsewhere/clip.mp4")).unwrap();
        fs::write(source.join("Auto-Save.prproj"), b"skip").unwrap();
        fs::write(source.join("Invalid.prproj"), b"unreadable").unwrap();
        let mut job =
            crate::incremental_backup::plan("p", "Project", &source, &backup, None).unwrap();
        crate::incremental_backup::execute(&mut job, None, || false, |_| Ok(())).unwrap();
        fs::rename(&source, root.join("offline")).unwrap();
        (root, job, restore)
    }

    #[test]
    fn restored_project_uses_manifest_when_originals_are_offline() {
        let (root, job, restore) = fixture();
        let result = backup::restore_backup_test(&job, &restore).unwrap();
        assert_eq!(result.backup_id, job.id);
        assert_eq!(result.files_verified, 6);
        assert_eq!(result.project_count, 4);
        let report = |name: &str| {
            &result
                .projects
                .iter()
                .find(|p| p.project_file == name)
                .unwrap()
                .findings
        };
        assert_eq!(
            report("Cut.prproj").check.relative_matches,
            vec!["Media/clip.mp4"]
        );
        assert!(report("Cut.prproj").issues.is_empty());
        assert_eq!(report("External.prproj").check.outside_project.len(), 1);
        assert_eq!(report("Missing.prproj").missing, vec!["Elsewhere/clip.mp4"]);
        assert!(!report("Invalid.prproj").issues.is_empty());
        assert!(!Path::new(&job.source_root).exists());
        assert_eq!(
            fs::read(root.join("offline/Media/clip.mp4")).unwrap(),
            b"clip"
        );
        assert_eq!(fs::read_dir(&restore).unwrap().count(), 6);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_test_rejects_substituted_manifests_and_protected_roots_before_copy() {
        let (root, job, restore) = fixture();
        assert!(run(
            &job,
            &restore,
            &[&root.to_string_lossy()],
            || false,
            |_, _, _| {}
        )
        .is_err());
        let inside = Path::new(&job.generation_path).join("empty");
        fs::create_dir(&inside).unwrap();
        assert!(backup::restore_backup_test(&job, &inside).is_err());
        let mut manifest = job.manifest.clone();
        manifest.backup_id = "different".into();
        fs::write(
            Path::new(&job.generation_path).join(BACKUP_MANIFEST_NAME),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(backup::restore_backup_test(&job, &restore)
            .unwrap_err()
            .contains("no longer matches"));
        assert_eq!(fs::read_dir(&restore).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_test_cancellation_and_late_collision_never_overwrite() {
        let (root, job, restore) = fixture();
        let stop = Cell::new(false);
        let result = run(
            &job,
            &restore,
            &[],
            || stop.get(),
            |stage, _, _| {
                if stage == "Verifying backup files" {
                    stop.set(true);
                }
            },
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert_eq!(fs::read_dir(&restore).unwrap().count(), 0);
        let first = restore.join(&job.manifest.assets[0].relative_path);
        let result = run(
            &job,
            &restore,
            &[],
            || false,
            |stage, i, _| {
                if stage == "Restoring verified files" && i == 0 {
                    fs::write(&first, b"keep").unwrap();
                }
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&first).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_test_reports_project_limit_and_never_uses_extra_files_as_evidence() {
        let (root, _, restore) = fixture();
        let source = root.join("offline");
        for i in 0..6 {
            fs::copy(
                source.join("Cut.prproj"),
                source.join(format!("Version-{i}.prproj")),
            )
            .unwrap();
        }
        let mut job = backup::plan_backup("p", "Test", &source, &root.join("backup")).unwrap();
        backup::execute_backup(&mut job, |_| Ok(())).unwrap();
        let result = run(
            &job,
            &restore,
            &[],
            || false,
            |stage, i, _| {
                if stage == "Rechecking restored files" && i == 0 {
                    fs::create_dir(restore.join("Elsewhere")).unwrap();
                    fs::write(restore.join("Elsewhere/clip.mp4"), b"clip").unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(result.project_count, 10);
        assert_eq!(result.projects.len(), PROJECT_LIMIT);
        let report = result
            .projects
            .iter()
            .find(|p| p.project_file == "Missing.prproj")
            .unwrap();
        assert!(report.findings.check.relative_matches.is_empty());
        assert!(report
            .findings
            .unresolved
            .iter()
            .any(|v| v.contains("no unique verified")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_test_stops_between_files_without_removing_prior_copies() {
        let (root, job, restore) = fixture();
        let stop = Cell::new(false);
        let result = run(
            &job,
            &restore,
            &[],
            || stop.get(),
            |stage, i, _| {
                if stage == "Restoring verified files" && i == 1 {
                    stop.set(true);
                }
            },
        );
        assert!(result.unwrap_err().contains("cancelled"));
        let first = &job.manifest.assets[0];
        assert_eq!(
            crate::sha256(&restore.join(&first.relative_path)).unwrap(),
            first.sha256
        );
        assert!(!restore.join(&job.manifest.assets[1].relative_path).exists());
        assert!(backup::restore_backup_test(&job, &restore).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_test_rechecks_media_after_project_inspection() {
        let (root, job, restore) = fixture();
        let result = run(
            &job,
            &restore,
            &[],
            || false,
            |stage, i, _| {
                if stage == "Confirming file identities" && i == 0 {
                    fs::write(restore.join("Media/clip.mp4"), b"changed").unwrap();
                }
            },
        );
        assert!(result.unwrap_err().contains("changed during inspection"));
        fs::remove_dir_all(root).unwrap();
    }
}
