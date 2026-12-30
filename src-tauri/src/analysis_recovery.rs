//! Explicit, metadata-only recovery from one known Working Projects folder.
use crate::{
    analysis_results_path, archive_check, begin_critical_operation, catalogue, catalogue_dir,
    desktop_io,
    file_continuity::require_single_link,
    load_analysis_results, load_processing_jobs, load_settings_file, open_protected_read,
    premiere_index::source_snapshot,
    processing::{self, AnalysisResult, ProcessingJob},
    processing_jobs_path, project_discovery,
    project_finalization::{PortableProjectMetadata, PORTABLE_METADATA_FILENAME},
    read_portable_metadata, relocation_settings_unchanged, resolve_known_project_directory,
    write_json, Catalogue, DeviceSettings, NativeState,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Emitter, Manager};

const STALE: &str =
    "The project, catalogue or local processing records changed. Review the project again.";

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    project_id: String,
    token: String,
    recoverable: usize,
    already_local: usize,
    missing: usize,
    changed: usize,
    uncollected: usize,
    conflicts: usize,
    matching_jobs: usize,
}

struct Source {
    directory: PathBuf,
    manifest: (File, String),
    portable: (File, String),
    fingerprint: String,
    metadata: PortableProjectMetadata,
}

fn protected(directory: &Path, name: &str) -> Result<(File, String), String> {
    let path = archive_check::local_path(directory, name)?.ok_or_else(|| {
        format!("This folder has no {name}. Check that the project has finished copying.")
    })?;
    let file = open_protected_read(&path)?;
    require_single_link(&file)?;
    let snapshot = source_snapshot(&file)?;
    Ok((file, snapshot))
}

impl Source {
    fn read(settings: &DeviceSettings, id: &str) -> Result<Self, String> {
        let directory = resolve_known_project_directory(settings, id)?;
        let manifest = protected(&directory, ".pimp-project.json")?;
        let (identity, digest) =
            project_discovery::read_identity(&directory.join(".pimp-project.json"))?;
        if identity != id {
            return Err("The associated folder belongs to another project.".into());
        }
        let portable = protected(&directory, PORTABLE_METADATA_FILENAME)?;
        let (metadata, bytes) = read_portable_metadata(&directory)?;
        if metadata.project.id != id || metadata.finalization.project_id != id {
            return Err(
                "The portable metadata and finalization report must both belong to this project."
                    .into(),
            );
        }
        let mut hash = Sha256::new();
        hash.update(
            serde_json::to_vec(&(
                &settings.device_id,
                &settings.working_projects_path,
                catalogue_dir(settings)?,
                &manifest.1,
                &portable.1,
            ))
            .map_err(|e| e.to_string())?,
        );
        hash.update(digest);
        hash.update(bytes);
        Ok(Self {
            directory,
            manifest,
            portable,
            metadata,
            fingerprint: format!("{:x}", hash.finalize()),
        })
    }

    fn recheck(&self, settings: &DeviceSettings) -> Result<(), String> {
        let directory = resolve_known_project_directory(settings, &self.metadata.project.id)?;
        if directory != self.directory {
            return Err(STALE.into());
        }
        for ((file, snapshot), name) in [
            (&self.manifest, ".pimp-project.json"),
            (&self.portable, PORTABLE_METADATA_FILENAME),
        ] {
            if &source_snapshot(file)? != snapshot || &protected(&directory, name)?.1 != snapshot {
                return Err(STALE.into());
            }
        }
        Ok(())
    }
}

type RequestKey<'a> = (&'a str, String, String);
fn key<'a>(id: &'a str, content: &str, configuration: &str) -> RequestKey<'a> {
    (
        id,
        content.to_ascii_lowercase(),
        configuration.to_ascii_lowercase(),
    )
}
fn request(result: &AnalysisResult) -> RequestKey<'_> {
    key(
        &result.media_id,
        &result.content_sha256,
        &result.configuration_hash,
    )
}

struct Plan {
    review: Review,
    additions: Vec<AnalysisResult>,
    // Job index and the result index it will reference after the append.
    completions: Vec<(usize, usize)>,
}

fn plan(
    source: &Source,
    catalogue: &Catalogue,
    local: &[AnalysisResult],
    jobs: &[ProcessingJob],
) -> Result<Plan, String> {
    let metadata = &source.metadata;
    let id = &metadata.project.id;
    let mut conflicts: HashSet<&str> = catalogue
        .conflicts
        .iter()
        .map(|item| item.entity_id.as_str())
        .collect();
    if catalogue
        .projects
        .iter()
        .filter(|project| &project.id == id)
        .count()
        != 1
        || conflicts.contains(id.as_str())
    {
        return Err("A unique, conflict-free catalogue project is required.".into());
    }
    let mut current = HashMap::new();
    for item in &catalogue.media {
        if current.insert(item.id.as_str(), item).is_some() {
            conflicts.insert(&item.id);
        }
    }
    let mut snapshots = HashMap::new();
    for item in &metadata.media {
        if snapshots.insert(item.id.as_str(), item).is_some() {
            conflicts.insert(&item.id);
        }
    }
    let mut collected = HashMap::new();
    for item in &metadata.finalization.collected_recordings {
        if let Some(previous) = collected.insert(item.media_id.as_str(), item) {
            if item.size_bytes != previous.size_bytes
                || !item.sha256.eq_ignore_ascii_case(&previous.sha256)
            {
                conflicts.insert(&item.media_id);
            }
        }
    }

    let mut portable = BTreeMap::new();
    let mut disputed = HashSet::new();
    for item in
        processing::portable_results(metadata.extensions.get(processing::PORTABLE_EXTENSION_KEY))?
    {
        if let Some(previous) = portable.get(&item.id) {
            if previous != &item {
                disputed.insert(item.id.clone());
            }
        } else {
            portable.insert(item.id.clone(), item);
        }
    }
    let mut stored = HashMap::new();
    let mut requests = HashMap::new();
    for (index, item) in local.iter().enumerate() {
        if stored.insert(&item.id, index).is_some() {
            return Err(
                "Duplicate local analysis result identity. Review the saved results.".into(),
            );
        }
    }
    // Different result IDs for one request are ambiguous, even if both are valid.
    for item in local.iter().chain(portable.values()) {
        if let Some(previous) = requests.insert(request(item), &item.id) {
            if previous != &item.id {
                disputed.insert(previous.clone());
                disputed.insert(item.id.clone());
            }
        }
    }

    let mut review = Review {
        project_id: id.clone(),
        ..Default::default()
    };
    let mut additions = Vec::new();
    let mut accepted = HashMap::new();
    for item in portable.values() {
        let media = item.media_id.as_str();
        if conflicts.contains(media)
            || disputed.contains(&item.id)
            || stored
                .get(&item.id)
                .is_some_and(|index| local[*index] != *item)
        {
            review.conflicts += 1;
            continue;
        }
        let (Some(snapshot), Some(recording)) = (snapshots.get(media), collected.get(media)) else {
            review.uncollected += 1;
            continue;
        };
        let Some(found) = current.get(media) else {
            review.missing += 1;
            continue;
        };
        if snapshot.technical.size_bytes == 0
            || snapshot.technical.size_bytes != recording.size_bytes
            || found.technical.size_bytes != recording.size_bytes
            || [&snapshot.sha256, &recording.sha256, &found.sha256]
                .iter()
                .any(|sha| !sha.eq_ignore_ascii_case(&item.content_sha256))
        {
            review.changed += 1;
            continue;
        }
        let index = if let Some(index) = stored.get(&item.id) {
            review.already_local += 1;
            *index
        } else {
            additions.push(item.clone());
            local.len() + additions.len() - 1
        };
        accepted.insert(request(item), (index, &item.id));
    }
    review.recoverable = additions.len();
    let mut completions = Vec::new();
    for (i, job) in jobs.iter().enumerate() {
        if !matches!(job.state.as_str(), "queued" | "interrupted") {
            continue;
        }
        if let Some((index, result_id)) = accepted.get(&key(
            &job.media_id,
            &job.content_sha256,
            &job.configuration_hash,
        )) {
            if job.result_id.as_ref().is_none_or(|id| id == *result_id) {
                completions.push((i, *index));
            }
        }
    }
    review.matching_jobs = completions.len();
    // Bind the exact additions and job updates, not just the counts shown.
    let mut token = Sha256::new();
    token.update(source.fingerprint.as_bytes());
    token.update(serde_json::to_vec(&(&source.directory, &review)).map_err(|e| e.to_string())?);
    for item in &additions {
        token.update(serde_json::to_vec(&item.id).map_err(|e| e.to_string())?);
    }
    for &(i, index) in &completions {
        let result = if index < local.len() {
            &local[index]
        } else {
            &additions[index - local.len()]
        };
        token.update(serde_json::to_vec(&(&jobs[i], &result.id)).map_err(|e| e.to_string())?);
    }
    review.token = format!("{:x}", token.finalize());
    Ok(Plan {
        review,
        additions,
        completions,
    })
}

impl Plan {
    fn commit(
        self,
        token: &str,
        results: &mut Vec<AnalysisResult>,
        jobs: &mut [ProcessingJob],
        result_path: &Path,
        job_path: &Path,
    ) -> Result<Review, String> {
        if self.review.token != token {
            return Err(STALE.into());
        }
        if !self.additions.is_empty() {
            results.extend(self.additions);
            write_json(result_path, results)?;
        }
        if !self.completions.is_empty() {
            for (job, result) in self.completions {
                processing::complete(
                    &mut jobs[job],
                    &results[result],
                    "Recovered from project metadata",
                );
            }
            write_json(job_path, &jobs).map_err(|e| {
                format!("Results are saved. Review again to reconnect the jobs. {e}")
            })?;
        }
        Ok(self.review)
    }
}

fn run(app: AppHandle, project_id: String, token: Option<String>) -> Result<Review, String> {
    let state = app.state::<NativeState>();
    let _permit = begin_critical_operation(&state.operations, "project analysis recovery")?;
    let settings = load_settings_file(&app)?;
    let source = Source::read(&settings, &project_id)?;
    let root = catalogue_dir(&settings)?;
    let signature = catalogue::event_signature(&root)?;
    let catalogue = catalogue::load(&root)?;
    let _guard = state.processing_store.lock().unwrap();
    let mut results = load_analysis_results(&app)?;
    let mut jobs = load_processing_jobs(&app)?;
    let planned = plan(&source, &catalogue, &results, &jobs)?;
    let current = load_settings_file(&app)?;
    if !relocation_settings_unchanged(&settings, &current)
        || current.working_projects_path != settings.working_projects_path
        || catalogue::event_signature(&root)? != signature
    {
        return Err(STALE.into());
    }
    source.recheck(&current)?;
    let Some(token) = token else {
        return Ok(planned.review);
    };
    let report = planned.commit(
        &token,
        &mut results,
        &mut jobs,
        &analysis_results_path(&app)?,
        &processing_jobs_path(&app)?,
    )?;
    if report.recoverable + report.matching_jobs > 0 {
        let _ = app.emit("processing-state-changed", &jobs);
    }
    Ok(report)
}

#[tauri::command]
pub(crate) async fn review_project_analysis(
    app: AppHandle,
    project_id: String,
) -> Result<Review, String> {
    desktop_io(move || run(app, project_id, None)).await
}

#[tauri::command]
pub(crate) async fn recover_project_analysis(
    app: AppHandle,
    project_id: String,
    token: String,
) -> Result<Review, String> {
    desktop_io(move || run(app, project_id, Some(token))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        project_finalization::{self, CollectedRecording, ProjectFinalizationReport},
        read_json,
    };
    use serde_json::json;
    use std::fs;

    struct Fixture {
        root: PathBuf,
        dir: PathBuf,
        settings: DeviceSettings,
        catalogue: Catalogue,
        portable: PortableProjectMetadata,
        job: ProcessingJob,
        result: AnalysisResult,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    impl Fixture {
        fn new() -> Self {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../.test-tmp")
                .join(format!("analysis-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(root.join("Work/Return")).unwrap();
            let root = root.canonicalize().unwrap();
            let dir = root.join("Work/Return");
            let mut settings = DeviceSettings {
                working_projects_path: root.join("Work").to_string_lossy().into(),
                master_bin_path: root.join("Master").to_string_lossy().into(),
                catalogue_in_master_bin: true,
                ..Default::default()
            };
            settings
                .project_paths
                .insert("p".into(), dir.to_string_lossy().into());
            write_json(
                &dir.join(".pimp-project.json"),
                &json!({"schemaVersion":2,"project":{"id":"p"}}),
            )
            .unwrap();
            let sha = "a".repeat(64);
            // No recording actually exists. Recovery uses recorded metadata only.
            let catalogue:Catalogue=serde_json::from_value(json!({
                "projects":[{"id":"p","name":"Survey","workingDirectory":".","createdAt":"2026-01-01T00:00:00Z"}],
                "media":[{"id":"m","relativePath":"day/clip.mp4","originalFilename":"clip.mp4","sha256":sha,
                    "captureDateProvenance":"unknown","ingestDate":"2026-01-01","technical":{"sizeBytes":120}}]
            })).unwrap();
            let job=processing::enqueue(&mut vec![],&[],"m",&sha,serde_json::from_value(json!({"schemaVersion":1,"execution":"local-only","transcript":true,"visualObservations":false})).unwrap()).unwrap();
            let result:AnalysisResult=serde_json::from_value(json!({
                "schemaVersion":1, "id":"res","mediaId":"m","contentSha256":sha,"configurationHash":job.configuration_hash,
                "startedAt":"2026-01-01T00:00:00Z","completedAt":"2026-01-01T00:02:00Z",
                "provenance":{"modelId":"demo","modelVersion":"1","pipeline":"fixture","pipelineVersion":"1","runtime":"none"},
                "transcript":[{"text":"Test words","startSeconds":1.5,"endSeconds":3.2}],
                "extensions":{"fixture":{"sample":1}}
            })).unwrap();
            let report = ProjectFinalizationReport {
                project_id: "p".into(),
                generated_at: "2026-01-02T00:00:00Z".into(),
                collected_recordings: vec![CollectedRecording {
                    media_id: "m".into(),
                    master_relative_path: "old/clip.mp4".into(),
                    project_relative_path: "media/clip.mp4".into(),
                    sha256: sha,
                    size_bytes: 120,
                    project_file_modified_millis: None,
                    project_file_identity: String::new(),
                }],
                coverage: None,
                unresolved_dependencies: vec![],
                missing_files: vec![],
                shared_with_unfinished_projects: vec![],
                issues: vec![],
                premiere_evidence_state: "unknown".into(),
                archive_complete: false,
            };
            let ext = processing::merge_portable_extension(
                None,
                std::slice::from_ref(&result),
                &HashSet::from(["m".into()]),
            )
            .unwrap()
            .unwrap();
            let portable = project_finalization::build_portable_metadata(
                &catalogue.projects[0],
                &catalogue,
                report,
                BTreeMap::new(),
                BTreeMap::from([(processing::PORTABLE_EXTENSION_KEY.into(), ext)]),
                &HashMap::new(),
            );
            write_json(&dir.join(PORTABLE_METADATA_FILENAME), &portable).unwrap();
            Self {
                root,
                dir,
                settings,
                catalogue,
                portable,
                job,
                result,
            }
        }
        fn read(&self) -> Source {
            Source::read(&self.settings, "p").unwrap()
        }
    }

    #[test]
    fn recovers_offline_results_once_and_completes_only_matching_work() {
        let f = Fixture::new();
        let path = f.root.join("analysis.json");
        let queue = f.root.join("jobs.json");
        let original = fs::read(f.dir.join(PORTABLE_METADATA_FILENAME)).unwrap();
        let mut jobs = Vec::new();
        for state in [
            "queued",
            "interrupted",
            "paused",
            "cancelled",
            "failed",
            "running",
        ] {
            let mut job = f.job.clone();
            job.id = state.into();
            job.state = state.into();
            jobs.push(job);
        }
        let mut other = f.job.clone();
        other.configuration_hash = "b".repeat(64);
        other.configuration = None;
        jobs.push(other);
        let mut results = vec![];
        let preview = plan(&f.read(), &f.catalogue, &results, &jobs)
            .unwrap()
            .review;
        assert_eq!((preview.recoverable, preview.matching_jobs), (1, 2));
        assert!(!path.exists() && !queue.exists());
        let source = f.read();
        source.recheck(&f.settings).unwrap();
        plan(&source, &f.catalogue, &results, &jobs)
            .unwrap()
            .commit(&preview.token, &mut results, &mut jobs, &path, &queue)
            .unwrap();
        assert_eq!(
            read_json::<Vec<AnalysisResult>>(&path).unwrap(),
            vec![f.result.clone()]
        );
        let saved = read_json::<Vec<ProcessingJob>>(&queue).unwrap();
        assert_eq!(
            saved
                .iter()
                .map(|job| job.state.as_str())
                .collect::<Vec<_>>(),
            [
                "completed",
                "completed",
                "paused",
                "cancelled",
                "failed",
                "running",
                "queued"
            ]
        );
        let repeated = plan(&source, &f.catalogue, &results, &jobs).unwrap();
        assert_eq!(
            (
                repeated.review.already_local,
                repeated.review.recoverable,
                repeated.review.matching_jobs
            ),
            (1, 0, 0)
        );
        let token = repeated.review.token.clone();
        repeated
            .commit(&token, &mut results, &mut jobs, &path, &queue)
            .unwrap();
        assert!(!f.root.join("analysis.json.backup").exists());
        assert!(!f.root.join("jobs.json.backup").exists());
        assert_eq!(
            fs::read(f.dir.join(PORTABLE_METADATA_FILENAME)).unwrap(),
            original
        );
        assert!(!f.root.join("Master").exists());
    }

    #[test]
    fn changed_missing_uncollected_and_conflicted_evidence_is_skipped() {
        let f = Fixture::new();
        let mut source = f.read();
        let mut cat = f.catalogue.clone();
        cat.media[0].technical.size_bytes += 1;
        assert_eq!(plan(&source, &cat, &[], &[]).unwrap().review.changed, 1);
        cat.media[0].technical.size_bytes -= 1;
        cat.media[0].sha256 = "b".repeat(64);
        assert_eq!(plan(&source, &cat, &[], &[]).unwrap().review.changed, 1);
        cat.media.clear();
        assert_eq!(plan(&source, &cat, &[], &[]).unwrap().review.missing, 1);
        source.metadata.finalization.collected_recordings.clear();
        assert_eq!(
            plan(&source, &f.catalogue, &[], &[])
                .unwrap()
                .review
                .uncollected,
            1
        );
        let source = f.read();
        let mut other = f.result.clone();
        other.summary = "conflicting summary".into();
        assert_eq!(
            plan(&source, &f.catalogue, &[other.clone()], &[])
                .unwrap()
                .review
                .conflicts,
            1
        );
        other.id = "other".into();
        assert_eq!(
            plan(&source, &f.catalogue, &[other], &[])
                .unwrap()
                .review
                .conflicts,
            1
        );
    }

    #[test]
    fn rejects_malformed_records_and_ambiguous_duplicates_but_allows_exact_repeats() {
        let f = Fixture::new();
        let mut source = f.read();
        let mut changed = f.result.clone();
        changed.summary = "different".into();
        for (value, expected) in [
            (
                json!({"schemaVersion":1,"results":[f.result,f.result]}),
                Some((1, 0)),
            ),
            (
                json!({"schemaVersion":1,"results":[f.result,changed]}),
                Some((0, 1)),
            ),
            (json!({"schemaVersion":8,"results":[]}), None),
            (json!({"schemaVersion":1,"results":[{"id":"broken"}]}), None),
        ] {
            source
                .metadata
                .extensions
                .insert(processing::PORTABLE_EXTENSION_KEY.into(), value);
            assert_eq!(
                plan(&source, &f.catalogue, &[], &[])
                    .ok()
                    .map(|p| (p.review.recoverable, p.review.conflicts)),
                expected
            );
        }
        source.metadata.extensions.clear();
        assert_eq!(
            plan(&source, &f.catalogue, &[], &[])
                .unwrap()
                .review
                .recoverable,
            0
        );
    }

    #[test]
    fn wrong_folder_and_manifest_or_finalization_mismatch_are_blocked() {
        let mut f = Fixture::new();
        f.portable.finalization.project_id = "other".into();
        write_json(&f.dir.join(PORTABLE_METADATA_FILENAME), &f.portable).unwrap();
        assert!(Source::read(&f.settings, "p").is_err());
        write_json(
            &f.dir.join(".pimp-project.json"),
            &json!({"schemaVersion":2,"id":"other"}),
        )
        .unwrap();
        assert!(Source::read(&f.settings, "p")
            .err()
            .unwrap()
            .contains("another project"));
        f.settings.working_projects_path = f.root.join("Work/Return").to_string_lossy().into();
        f.settings
            .project_paths
            .insert("p".into(), f.root.to_string_lossy().into());
        assert!(Source::read(&f.settings, "p")
            .err()
            .unwrap()
            .contains("escapes"));
    }

    #[test]
    fn stale_review_and_partial_job_write_are_safe_to_repeat() {
        let mut f = Fixture::new();
        let mut results = vec![];
        let mut jobs = vec![f.job.clone()];
        let path = f.root.join("local.json");
        let queue = f.root.join("queue.json");
        let token = plan(&f.read(), &f.catalogue, &results, &jobs)
            .unwrap()
            .review
            .token;
        f.portable.project.notes = "changed".into();
        write_json(&f.dir.join(PORTABLE_METADATA_FILENAME), &f.portable).unwrap();
        let source = f.read();
        let review = plan(&source, &f.catalogue, &results, &jobs).unwrap();
        assert!(review
            .commit(&token, &mut results, &mut jobs, &path, &queue)
            .is_err());
        assert!(!path.exists() && !queue.exists());
        let reviewed = plan(&source, &f.catalogue, &results, &jobs).unwrap();
        let token = reviewed.review.token.clone();
        let blocked = f.root.join("blocked");
        fs::write(&blocked, b"file").unwrap();
        let err = reviewed
            .commit(
                &token,
                &mut results,
                &mut jobs,
                &path,
                &blocked.join("queue.json"),
            )
            .unwrap_err();
        assert!(err.contains("Results are saved"));
        let saved = read_json::<Vec<AnalysisResult>>(&path).unwrap();
        let retry = plan(&source, &f.catalogue, &saved, std::slice::from_ref(&f.job)).unwrap();
        assert_eq!(
            (
                retry.review.already_local,
                retry.review.matching_jobs,
                retry.review.recoverable
            ),
            (1, 1, 0)
        );
    }
}
