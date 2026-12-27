use crate::{
    backup::BackupManifest,
    catalogue::{Catalogue, IntegrityEvidence, MediaItem, ProjectRecord, TechnicalMetadata},
    fs_safe,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

pub const PORTABLE_METADATA_FILENAME: &str = ".pimp-project-metadata.json";
pub const PORTABLE_METADATA_SCHEMA_VERSION: u32 = 2;
pub const MAX_PORTABLE_METADATA_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_COLLECTION_CANDIDATES: usize = 4_096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCandidate {
    pub relative_path: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_millis: Option<u64>,
    pub file_identity: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CollectedRecording {
    pub media_id: String,
    pub project_relative_path: String,
    pub master_relative_path: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub project_file_modified_millis: Option<u64>,
    #[serde(default)]
    pub project_file_identity: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedRecording {
    pub media_id: String,
    pub unfinished_project_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCoverage {
    // Only a live check can provide these device-local results.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub archive_check: Option<crate::archive_check::ArchiveCheck>,
    pub main_premiere_project: Option<String>,
    pub uncollected: Vec<UncollectedRecording>,
    pub bytes_hashed: u64,
    pub reused_matches: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UncollectedRecording {
    pub media_id: String,
    pub master_relative_path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFinalizationReport {
    // Absent on older reports. Absence must not be interpreted as zero gaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CollectionCoverage>,
    pub project_id: String,
    pub generated_at: String,
    pub collected_recordings: Vec<CollectedRecording>,
    pub unresolved_dependencies: Vec<String>,
    pub missing_files: Vec<String>,
    pub shared_with_unfinished_projects: Vec<SharedRecording>,
    pub issues: Vec<String>,
    #[serde(default)]
    pub premiere_evidence_state: String,
    pub archive_complete: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortableProjectSnapshot {
    pub id: String,
    pub name: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub reopened_at: Option<String>,
    pub archive_verified_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortableDerivativeReferences {
    pub static_thumbnail: Option<String>,
    pub shared_hover_preview_key: Option<String>,
    #[serde(default)]
    pub archived_static_thumbnail: Option<PortableDerivativeAsset>,
    #[serde(default)]
    pub archived_hover_preview: Vec<PortableDerivativeAsset>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortableDerivativeAsset {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortableMediaSnapshot {
    pub id: String,
    pub relative_path: String,
    pub source_relative_path: Option<String>,
    pub original_filename: String,
    pub sha256: String,
    pub capture_date: Option<String>,
    pub capture_date_provenance: String,
    pub ingest_date: String,
    pub file_type: String,
    pub tags: Vec<String>,
    pub project_ids: Vec<String>,
    pub notes: String,
    pub favourite: bool,
    pub technical: TechnicalMetadata,
    pub attached_audio_id: Option<String>,
    pub verification_evidence: BTreeMap<String, IntegrityEvidence>,
    pub derivatives: PortableDerivativeReferences,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortableProjectMetadata {
    pub schema_version: u32,
    pub generated_at: String,
    pub project: PortableProjectSnapshot,
    pub media: Vec<PortableMediaSnapshot>,
    pub finalization: ProjectFinalizationReport,
    /// Authoritative event-stream vector at the time this projection was
    /// created. Existing records are never enriched from an older vector.
    #[serde(default)]
    pub catalogue_revision: BTreeMap<String, u64>,
    /// Reserved versioned containers keep future transcripts and analysis
    /// additive without changing current media identity fields.
    #[serde(default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorationPatch {
    pub media_id: String,
    pub tags_to_add: Vec<String>,
    pub projects_to_add: Vec<String>,
    pub notes_if_empty: Option<String>,
    pub favourite_if_false: bool,
}

fn is_video_type(file_type: &str) -> bool {
    matches!(
        file_type.to_ascii_lowercase().as_str(),
        "mp4" | "mov" | "mxf" | "mkv" | "avi" | "m4v" | "mts" | "m2ts" | "webm" | "braw"
    )
}

pub fn apply_completion_state(project: &mut ProjectRecord, completed: bool, now: String) {
    if completed {
        project.completed_at = Some(now);
    } else {
        project.completed_at = None;
        project.reopened_at = Some(now);
        project.archive_verified_at = None;
    }
}

pub fn match_collected_recordings(
    candidates: &[CollectionCandidate],
    catalogue: &Catalogue,
    mut hash_file: impl FnMut(&CollectionCandidate) -> Result<String, String>,
) -> (Vec<CollectedRecording>, Vec<String>) {
    let mut by_hash = HashMap::<&str, Vec<&MediaItem>>::new();
    let mut catalogue_sizes = BTreeSet::new();
    for media in &catalogue.media {
        by_hash.entry(&media.sha256).or_default().push(media);
        catalogue_sizes.insert(media.technical.size_bytes);
    }
    let mut matches = Vec::new();
    let mut issues = Vec::new();
    for candidate in candidates.iter().take(MAX_COLLECTION_CANDIDATES) {
        // Size is only a metadata-first rejection filter. It never establishes
        // identity, but avoids reading files that cannot match the catalogue.
        if !catalogue_sizes.contains(&candidate.size_bytes) {
            continue;
        }
        let hash = match hash_file(candidate) {
            Ok(hash) => hash,
            Err(error) => {
                issues.push(format!("{}: {error}", candidate.relative_path));
                continue;
            }
        };
        let known = by_hash.get(hash.as_str()).cloned().unwrap_or_default();
        match known.as_slice() {
            [media] if media.technical.size_bytes != candidate.size_bytes => issues.push(format!(
                "{} matches a hash but the catalogue size disagrees",
                candidate.relative_path
            )),
            [media] => matches.push(CollectedRecording {
                media_id: media.id.clone(),
                project_relative_path: candidate.relative_path.clone(),
                master_relative_path: media.relative_path.clone(),
                sha256: hash,
                size_bytes: candidate.size_bytes,
                project_file_modified_millis: candidate.modified_millis,
                project_file_identity: candidate.file_identity.clone(),
            }),
            [] => issues.push(format!(
                "{} has no content-identical Master Bin recording",
                candidate.relative_path
            )),
            _ => issues.push(format!(
                "{} matches multiple catalogue identities and remains unresolved",
                candidate.relative_path
            )),
        }
    }
    if candidates.len() > MAX_COLLECTION_CANDIDATES {
        issues.push(format!(
            "Collection review stopped at the {}-file safety limit",
            MAX_COLLECTION_CANDIDATES
        ));
    }
    matches.sort_by(|left, right| left.project_relative_path.cmp(&right.project_relative_path));
    issues.sort();
    issues.dedup();
    (matches, issues)
}

/// Include positive current imports and manual assignments. A paired recording
/// needs both physical files even when only one side is assigned.
pub fn uncollected_recordings(
    project_id: &str,
    catalogue: &Catalogue,
    usage: &[crate::project_usage::ProjectUsageEvidence],
    collected: &[CollectedRecording],
) -> Vec<UncollectedRecording> {
    let mut expected = usage
        .iter()
        .filter(|item| item.project_id == project_id && item.category.is_some())
        .map(|item| item.media_id.as_str())
        .collect::<BTreeSet<_>>();
    for media in &catalogue.media {
        if media.project_ids.iter().any(|id| id == project_id) {
            expected.insert(&media.id);
        }
    }
    for media in &catalogue.media {
        if let Some(audio) = media.attached_audio_id.as_deref() {
            if expected.contains(media.id.as_str()) || expected.contains(audio) {
                expected.insert(&media.id);
                expected.insert(audio);
            }
        }
    }
    let matched = collected
        .iter()
        .map(|file| file.media_id.as_str())
        .collect::<BTreeSet<_>>();
    let mut gaps = catalogue
        .media
        .iter()
        .filter(|media| {
            expected.contains(media.id.as_str()) && !matched.contains(media.id.as_str())
        })
        .map(|media| UncollectedRecording {
            media_id: media.id.clone(),
            master_relative_path: media.relative_path.clone(),
        })
        .collect::<Vec<_>>();
    gaps.sort_by(|a, b| {
        a.master_relative_path
            .cmp(&b.master_relative_path)
            .then(a.media_id.cmp(&b.media_id))
    });
    gaps
}

pub fn shared_with_unfinished_projects(
    project_id: &str,
    collected: &[CollectedRecording],
    uncollected: &[UncollectedRecording],
    catalogue: &Catalogue,
) -> Vec<SharedRecording> {
    let reviewed_ids = collected
        .iter()
        .map(|recording| recording.media_id.as_str())
        .chain(
            uncollected
                .iter()
                .map(|recording| recording.media_id.as_str()),
        )
        .collect::<BTreeSet<_>>();
    let project_state = catalogue
        .projects
        .iter()
        .map(|project| (project.id.as_str(), project.completed_at.is_some()))
        .collect::<HashMap<_, _>>();
    let mut shared = catalogue
        .media
        .iter()
        .filter(|media| reviewed_ids.contains(media.id.as_str()))
        .filter_map(|media| {
            let mut unfinished = media
                .project_ids
                .iter()
                .filter(|other| other.as_str() != project_id)
                .filter(|other| project_state.get(other.as_str()) == Some(&false))
                .cloned()
                .collect::<Vec<_>>();
            unfinished.sort();
            unfinished.dedup();
            (!unfinished.is_empty()).then(|| SharedRecording {
                media_id: media.id.clone(),
                unfinished_project_ids: unfinished,
            })
        })
        .collect::<Vec<_>>();
    shared.sort_by(|left, right| left.media_id.cmp(&right.media_id));
    shared
}

pub fn build_portable_metadata(
    project: &ProjectRecord,
    catalogue: &Catalogue,
    report: ProjectFinalizationReport,
    catalogue_revision: BTreeMap<String, u64>,
    extensions: BTreeMap<String, serde_json::Value>,
    derivative_archives: &HashMap<String, PortableDerivativeReferences>,
) -> PortableProjectMetadata {
    let collected_ids = report
        .collected_recordings
        .iter()
        .map(|recording| recording.media_id.as_str())
        .collect::<BTreeSet<_>>();
    let mut media = catalogue
        .media
        .iter()
        .filter(|media| {
            media.project_ids.contains(&project.id) || collected_ids.contains(media.id.as_str())
        })
        .map(|media| PortableMediaSnapshot {
            id: media.id.clone(),
            relative_path: media.relative_path.clone(),
            source_relative_path: media.source_relative_path.clone(),
            original_filename: media.original_filename.clone(),
            sha256: media.sha256.clone(),
            capture_date: media.capture_date.clone(),
            capture_date_provenance: media.capture_date_provenance.clone(),
            ingest_date: media.ingest_date.clone(),
            file_type: media.file_type.clone(),
            tags: media.tags.clone(),
            project_ids: media.project_ids.clone(),
            notes: media.notes.clone(),
            favourite: media.favourite,
            technical: media.technical.clone(),
            attached_audio_id: media.attached_audio_id.clone(),
            verification_evidence: media.integrity_by_device.clone(),
            derivatives: derivative_archives
                .get(&media.id)
                .cloned()
                .unwrap_or_else(|| PortableDerivativeReferences {
                    static_thumbnail: media.thumbnail_path.clone(),
                    shared_hover_preview_key: is_video_type(&media.file_type)
                        .then(|| media.sha256.clone()),
                    archived_static_thumbnail: None,
                    archived_hover_preview: vec![],
                }),
        })
        .collect::<Vec<_>>();
    media.sort_by(|left, right| left.id.cmp(&right.id));
    PortableProjectMetadata {
        schema_version: PORTABLE_METADATA_SCHEMA_VERSION,
        generated_at: report.generated_at.clone(),
        project: PortableProjectSnapshot {
            id: project.id.clone(),
            name: project.name.clone(),
            notes: project.notes.clone(),
            tags: project.tags.clone(),
            created_at: project.created_at.clone(),
            completed_at: project.completed_at.clone(),
            reopened_at: project.reopened_at.clone(),
            archive_verified_at: project.archive_verified_at.clone(),
        },
        media,
        finalization: report,
        catalogue_revision,
        extensions,
    }
}

pub fn restoration_patches(
    metadata: &PortableProjectMetadata,
    catalogue: &Catalogue,
    current_revision: &BTreeMap<String, u64>,
) -> Vec<RestorationPatch> {
    if !portable_metadata_is_current(metadata, current_revision) {
        return vec![];
    }
    metadata
        .media
        .iter()
        .filter_map(|portable| {
            let current = catalogue
                .media
                .iter()
                .find(|media| media.id == portable.id && media.sha256 == portable.sha256)?;
            let tags_to_add = portable
                .tags
                .iter()
                .filter(|tag| {
                    !current
                        .tags
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(tag))
                })
                .cloned()
                .collect::<Vec<_>>();
            let projects_to_add = portable
                .project_ids
                .iter()
                .filter(|project| !current.project_ids.contains(project))
                .cloned()
                .collect::<Vec<_>>();
            let notes_if_empty = (current.notes.is_empty() && !portable.notes.is_empty())
                .then(|| portable.notes.clone());
            let favourite_if_false = !current.favourite && portable.favourite;
            (!tags_to_add.is_empty()
                || !projects_to_add.is_empty()
                || notes_if_empty.is_some()
                || favourite_if_false)
                .then(|| RestorationPatch {
                    media_id: current.id.clone(),
                    tags_to_add,
                    projects_to_add,
                    notes_if_empty,
                    favourite_if_false,
                })
        })
        .collect()
}

/// Explicit recovery may use a portable snapshot when the current event vector
/// is an ancestor of (or equal to) that snapshot. Any event unknown to the
/// snapshot is newer authority and blocks additive metadata recovery.
pub fn explicit_restoration_patches(
    metadata: &PortableProjectMetadata,
    catalogue: &Catalogue,
    current_revision: &BTreeMap<String, u64>,
) -> Vec<RestorationPatch> {
    if !portable_metadata_has_no_newer_authority(metadata, current_revision) {
        return vec![];
    }
    restoration_patches_at_allowed_revision(metadata, catalogue)
}

pub fn portable_metadata_has_no_newer_authority(
    metadata: &PortableProjectMetadata,
    current_revision: &BTreeMap<String, u64>,
) -> bool {
    metadata.schema_version > 0
        && metadata.schema_version <= PORTABLE_METADATA_SCHEMA_VERSION
        && !metadata.catalogue_revision.is_empty()
        && current_revision.iter().all(|(device, sequence)| {
            metadata
                .catalogue_revision
                .get(device)
                .is_some_and(|portable| sequence <= portable)
        })
}

fn restoration_patches_at_allowed_revision(
    metadata: &PortableProjectMetadata,
    catalogue: &Catalogue,
) -> Vec<RestorationPatch> {
    metadata
        .media
        .iter()
        .filter_map(|portable| {
            let current = catalogue
                .media
                .iter()
                .find(|media| media.id == portable.id && media.sha256 == portable.sha256)?;
            let tags_to_add = portable
                .tags
                .iter()
                .filter(|tag| {
                    !current
                        .tags
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(tag))
                })
                .cloned()
                .collect::<Vec<_>>();
            let projects_to_add = portable
                .project_ids
                .iter()
                .filter(|project| !current.project_ids.contains(project))
                .cloned()
                .collect::<Vec<_>>();
            let notes_if_empty = (current.notes.is_empty() && !portable.notes.is_empty())
                .then(|| portable.notes.clone());
            let favourite_if_false = !current.favourite && portable.favourite;
            (!tags_to_add.is_empty()
                || !projects_to_add.is_empty()
                || notes_if_empty.is_some()
                || favourite_if_false)
                .then(|| RestorationPatch {
                    media_id: current.id.clone(),
                    tags_to_add,
                    projects_to_add,
                    notes_if_empty,
                    favourite_if_false,
                })
        })
        .collect()
}

pub fn portable_metadata_is_current(
    metadata: &PortableProjectMetadata,
    current_revision: &BTreeMap<String, u64>,
) -> bool {
    metadata.schema_version > 0
        && metadata.schema_version <= PORTABLE_METADATA_SCHEMA_VERSION
        && !metadata.catalogue_revision.is_empty()
        && metadata.catalogue_revision == *current_revision
}

/// Missing identities are recovered only by an explicit archive action. An
/// existing stable ID or path is never replaced, and content-identical records
/// are reused rather than duplicated.
pub fn recoverable_media<'a>(
    metadata: &'a PortableProjectMetadata,
    catalogue: &Catalogue,
) -> (Vec<&'a PortableMediaSnapshot>, Vec<String>) {
    let mut recoverable = Vec::new();
    let mut issues = Vec::new();
    for portable in &metadata.media {
        if let Some(existing) = catalogue.media.iter().find(|item| item.id == portable.id) {
            if existing.sha256 != portable.sha256 {
                issues.push(format!(
                    "Stable media ID {} already exists with different content",
                    portable.id
                ));
            }
            continue;
        }
        if let Some(existing) = catalogue.media.iter().find(|item| {
            item.relative_path
                .eq_ignore_ascii_case(&portable.relative_path)
        }) {
            if existing.sha256 != portable.sha256 {
                issues.push(format!(
                    "Master Bin path {} is already assigned to different content",
                    portable.relative_path
                ));
            }
            continue;
        }
        if catalogue.media.iter().any(|item| {
            item.sha256 == portable.sha256
                && item
                    .relative_path
                    .eq_ignore_ascii_case(&portable.relative_path)
        }) {
            continue;
        }
        recoverable.push(portable);
    }
    (recoverable, issues)
}

pub fn recovered_media_item(snapshot: &PortableMediaSnapshot) -> MediaItem {
    MediaItem {
        id: snapshot.id.clone(),
        relative_path: snapshot.relative_path.clone(),
        source_relative_path: snapshot.source_relative_path.clone(),
        original_filename: snapshot.original_filename.clone(),
        sha256: snapshot.sha256.clone(),
        capture_date: snapshot.capture_date.clone(),
        capture_date_provenance: snapshot.capture_date_provenance.clone(),
        ingest_date: snapshot.ingest_date.clone(),
        file_type: snapshot.file_type.clone(),
        tags: snapshot.tags.clone(),
        project_ids: snapshot.project_ids.clone(),
        notes: snapshot.notes.clone(),
        favourite: snapshot.favourite,
        technical: snapshot.technical.clone(),
        thumbnail_path: snapshot.derivatives.static_thumbnail.clone(),
        attached_audio_id: snapshot.attached_audio_id.clone(),
        available: false,
        needs_review: false,
        observed_size: None,
        observed_modified_millis: None,
        integrity_by_device: snapshot.verification_evidence.clone(),
    }
}

/// Recover only immutable identity and technical fields when portable metadata
/// is not at the current catalogue revision. This deliberately excludes tags,
/// notes, favourites, projects and derivative references so newer removals or
/// edits cannot be resurrected by identity recovery.
pub fn recovered_identity_item(snapshot: &PortableMediaSnapshot) -> MediaItem {
    let mut media = recovered_media_item(snapshot);
    media.tags.clear();
    media.project_ids.clear();
    media.notes.clear();
    media.favourite = false;
    media.thumbnail_path = None;
    media
}

pub fn verify_recovery_recording(
    metadata: &PortableProjectMetadata,
    portable: &PortableMediaSnapshot,
    project_root: &Path,
    mut hash_file: impl FnMut(&Path) -> Result<String, String>,
) -> Result<PathBuf, String> {
    let recording = metadata
        .finalization
        .collected_recordings
        .iter()
        .find(|recording| recording.media_id == portable.id)
        .ok_or_else(|| format!("{} has no verified project-local recording", portable.id))?;
    let path = fs_safe::resolve_existing(project_root, &recording.project_relative_path)?;
    let before = fs_safe::snapshot(&path)?;
    if before.length != portable.technical.size_bytes {
        return Err(format!(
            "{} changed size since finalization",
            recording.project_relative_path
        ));
    }
    if hash_file(&path)? != portable.sha256
        || fs_safe::snapshot(&path).ok().as_ref() != Some(&before)
    {
        return Err(format!(
            "{} changed since finalization",
            recording.project_relative_path
        ));
    }
    Ok(path)
}

/// A portable identity is externally restorable only when its collected
/// project-local recording is an exact member of the independently verified
/// backup manifest.
pub fn verified_external_media_ids(
    metadata: &PortableProjectMetadata,
    manifest: &BackupManifest,
) -> Vec<String> {
    let assets = manifest
        .assets
        .iter()
        .map(|asset| (asset.relative_path.as_str(), asset))
        .collect::<HashMap<_, _>>();
    let mut ids = metadata
        .media
        .iter()
        .filter_map(|portable| {
            let recording =
                metadata
                    .finalization
                    .collected_recordings
                    .iter()
                    .find(|recording| {
                        recording.media_id == portable.id && recording.sha256 == portable.sha256
                    })?;
            let asset = assets.get(recording.project_relative_path.as_str())?;
            (asset.size_bytes == portable.technical.size_bytes && asset.sha256 == portable.sha256)
                .then(|| portable.id.clone())
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    ids
}

pub fn verified_project_media_ids(metadata: &PortableProjectMetadata) -> Vec<String> {
    let mut ids = metadata
        .media
        .iter()
        .filter(|portable| {
            metadata
                .finalization
                .collected_recordings
                .iter()
                .any(|recording| {
                    recording.media_id == portable.id
                        && recording.sha256 == portable.sha256
                        && recording.size_bytes == portable.technical.size_bytes
                })
        })
        .map(|portable| portable.id.clone())
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::Catalogue;

    fn project(id: &str, completed: bool) -> ProjectRecord {
        ProjectRecord {
            id: id.into(),
            name: id.into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: "now".into(),
            completed_at: completed.then(|| "now".into()),
            reopened_at: None,
            archive_verified_at: None,
        }
    }

    fn report(project_id: &str) -> ProjectFinalizationReport {
        ProjectFinalizationReport {
            project_id: project_id.into(),
            generated_at: "now".into(),
            collected_recordings: vec![],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        }
    }

    fn media(id: &str, hash: &str, projects: &[&str]) -> MediaItem {
        MediaItem {
            id: id.into(),
            relative_path: format!("Master/{id}.mp4"),
            source_relative_path: None,
            original_filename: format!("{id}.mp4"),
            sha256: hash.into(),
            capture_date: None,
            capture_date_provenance: "unknown".into(),
            ingest_date: "now".into(),
            file_type: "video".into(),
            tags: vec!["tag".into()],
            project_ids: projects.iter().map(|value| (*value).into()).collect(),
            notes: "note".into(),
            favourite: true,
            technical: TechnicalMetadata {
                size_bytes: 4,
                ..Default::default()
            },
            thumbnail_path: Some("thumb.jpg".into()),
            attached_audio_id: None,
            available: true,
            needs_review: false,
            observed_size: Some(4),
            observed_modified_millis: None,
            integrity_by_device: BTreeMap::new(),
        }
    }

    #[test]
    fn coverage_counts_each_assigned_or_imported_file_once_and_includes_paired_audio() {
        let mut video = media("v", "v-hash", &["a"]);
        video.attached_audio_id = Some("a1".into());
        let catalogue = Catalogue {
            media: vec![
                video,
                media("a1", "audio", &[]),
                media("i", "imported", &["b"]),
                media("h", "old", &[]),
                media("b", "other", &["b"]),
            ],
            projects: vec![project("a", false), project("b", false)],
            ..Default::default()
        };
        let usage =
            |id: &str, category: Option<String>| crate::project_usage::ProjectUsageEvidence {
                project_id: "a".into(),
                media_id: id.into(),
                historical: category.is_none(),
                category,
                uncertain: true,
            };
        let references = [usage("i", Some("imported".into())), usage("h", None)];
        let collected = CollectedRecording {
            media_id: "v".into(),
            project_relative_path: "video.mp4".into(),
            master_relative_path: "Master/v.mp4".into(),
            sha256: "v-hash".into(),
            size_bytes: 4,
            project_file_modified_millis: None,
            project_file_identity: "v".into(),
        };
        let gaps = uncollected_recordings(
            "a",
            &catalogue,
            &references,
            &[collected.clone(), collected],
        );
        let shared = shared_with_unfinished_projects("a", &[], &gaps, &catalogue);
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].media_id, "i");
        assert_eq!(shared[0].unfinished_project_ids, vec!["b"]);
        assert_eq!(
            gaps.iter()
                .map(|item| item.media_id.as_str())
                .collect::<Vec<_>>(),
            vec!["a1", "i"]
        );
    }

    #[test]
    fn legacy_reports_keep_unknown_coverage_and_new_reports_round_trip() {
        let mut evidence = report("a");
        let old = serde_json::to_value(&evidence).unwrap();
        assert!(old.get("coverage").is_none());
        assert!(serde_json::from_value::<ProjectFinalizationReport>(old)
            .unwrap()
            .coverage
            .is_none());
        evidence.coverage = Some(CollectionCoverage {
            archive_check: None,
            main_premiere_project: Some("Main.prproj".into()),
            uncollected: vec![],
            bytes_hashed: 20,
            reused_matches: 2,
        });
        assert_eq!(
            serde_json::from_value::<ProjectFinalizationReport>(
                serde_json::to_value(&evidence).unwrap()
            )
            .unwrap(),
            evidence
        );
    }

    #[test]
    fn collected_media_requires_content_identity_not_filename() {
        let catalogue = Catalogue {
            media: vec![media("stable", "content-hash", &["project-a"])],
            projects: vec![project("project-a", false)],
            ..Default::default()
        };
        let candidates = vec![CollectionCandidate {
            relative_path: "renamed-anything.mov".into(),
            path: PathBuf::new(),
            size_bytes: 4,
            modified_millis: Some(1),
            file_identity: "fixture-identity".into(),
        }];
        let (matched, issues) =
            match_collected_recordings(&candidates, &catalogue, |_| Ok("content-hash".into()));
        assert!(issues.is_empty());
        assert_eq!(matched[0].media_id, "stable");
    }

    #[test]
    fn metadata_first_selection_does_not_hash_impossible_sizes() {
        let catalogue = Catalogue {
            media: vec![media("stable", "content-hash", &[])],
            ..Default::default()
        };
        let candidates = vec![CollectionCandidate {
            relative_path: "too-large.mov".into(),
            path: PathBuf::new(),
            size_bytes: 99,
            modified_millis: Some(1),
            file_identity: "fixture".into(),
        }];
        let mut hash_calls = 0;
        let (matched, issues) = match_collected_recordings(&candidates, &catalogue, |_| {
            hash_calls += 1;
            Ok("content-hash".into())
        });
        assert!(matched.is_empty());
        assert!(issues.is_empty());
        assert_eq!(hash_calls, 0);
    }

    #[test]
    fn shared_recordings_consider_only_unfinished_other_projects() {
        let catalogue = Catalogue {
            media: vec![media(
                "stable",
                "hash",
                &["project-a", "project-b", "project-c"],
            )],
            projects: vec![
                project("project-a", true),
                project("project-b", false),
                project("project-c", true),
            ],
            ..Default::default()
        };
        let collected = vec![CollectedRecording {
            media_id: "stable".into(),
            project_relative_path: "Collected/clip.mp4".into(),
            master_relative_path: "Master/stable.mp4".into(),
            sha256: "hash".into(),
            size_bytes: 4,
            project_file_modified_millis: Some(1),
            project_file_identity: "fixture-identity".into(),
        }];
        assert_eq!(
            shared_with_unfinished_projects("project-a", &collected, &[], &catalogue)[0]
                .unfinished_project_ids,
            vec!["project-b"]
        );
    }

    #[test]
    fn portable_metadata_restores_only_matching_stable_identity() {
        let source = Catalogue {
            media: vec![media("stable", "hash", &["project-a"])],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let report = ProjectFinalizationReport {
            project_id: "project-a".into(),
            generated_at: "now".into(),
            collected_recordings: vec![],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        };
        let revision = BTreeMap::from([("device-a".into(), 3)]);
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report,
            revision.clone(),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let mut current = media("stable", "hash", &[]);
        current.tags.clear();
        current.notes.clear();
        current.favourite = false;
        let target = Catalogue {
            media: vec![current],
            ..Default::default()
        };
        let patches = restoration_patches(&metadata, &target, &revision);
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].tags_to_add, vec!["tag"]);
        assert_eq!(patches[0].projects_to_add, vec!["project-a"]);
        assert_eq!(patches[0].notes_if_empty.as_deref(), Some("note"));
        assert!(patches[0].favourite_if_false);

        let substituted = Catalogue {
            media: vec![media("stable", "different-hash", &[])],
            ..Default::default()
        };
        assert!(restoration_patches(&metadata, &substituted, &revision).is_empty());

        let newer_revision = BTreeMap::from([("device-a".into(), 4)]);
        assert!(restoration_patches(&metadata, &target, &newer_revision).is_empty());
    }

    #[test]
    fn explicit_recovery_accepts_ancestor_revision_but_rejects_newer_authority() {
        let source = Catalogue {
            media: vec![media("stable", "hash", &["project-a"])],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            ProjectFinalizationReport {
                project_id: "project-a".into(),
                generated_at: "now".into(),
                collected_recordings: vec![],
                unresolved_dependencies: vec![],
                missing_files: vec![],
                shared_with_unfinished_projects: vec![],
                issues: vec![],
                premiere_evidence_state: "current".into(),
                coverage: None,
                archive_complete: false,
            },
            BTreeMap::from([("device-a".into(), 5), ("device-b".into(), 2)]),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let mut current = media("stable", "hash", &[]);
        current.tags.clear();
        current.notes.clear();
        current.favourite = false;
        let target = Catalogue {
            media: vec![current],
            ..Default::default()
        };
        let ancestor = BTreeMap::from([("device-a".into(), 4)]);
        assert_eq!(
            explicit_restoration_patches(&metadata, &target, &ancestor).len(),
            1
        );
        let unrelated_newer = BTreeMap::from([("device-a".into(), 4), ("device-c".into(), 1)]);
        assert!(explicit_restoration_patches(&metadata, &target, &unrelated_newer).is_empty());
        let newer_known = BTreeMap::from([("device-a".into(), 6)]);
        assert!(explicit_restoration_patches(&metadata, &target, &newer_known).is_empty());
    }

    #[test]
    fn portable_metadata_includes_content_collected_unassigned_media() {
        let mut collected_media = media("stable", "hash", &[]);
        collected_media.file_type = "mp4".into();
        let source = Catalogue {
            media: vec![collected_media],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let report = ProjectFinalizationReport {
            project_id: "project-a".into(),
            generated_at: "now".into(),
            collected_recordings: vec![CollectedRecording {
                media_id: "stable".into(),
                project_relative_path: "Collected/renamed.mov".into(),
                master_relative_path: "Master/stable.mp4".into(),
                sha256: "hash".into(),
                size_bytes: 4,
                project_file_modified_millis: Some(1),
                project_file_identity: "fixture-identity".into(),
            }],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        };

        let extensions =
            BTreeMap::from([("transcript.v1".into(), serde_json::json!({"segments": []}))]);
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report,
            BTreeMap::from([("device-a".into(), 1)]),
            extensions.clone(),
            &HashMap::new(),
        );
        assert_eq!(metadata.media.len(), 1);
        assert_eq!(metadata.media[0].id, "stable");
        assert_eq!(
            metadata.media[0]
                .derivatives
                .shared_hover_preview_key
                .as_deref(),
            Some("hash")
        );
        assert!(metadata.media[0]
            .derivatives
            .archived_static_thumbnail
            .is_none());
        assert!(metadata.media[0]
            .derivatives
            .archived_hover_preview
            .is_empty());
        assert_eq!(metadata.extensions, extensions);
    }

    #[test]
    fn completion_and_reopening_never_imply_archive_verification() {
        let mut value = project("project-a", false);
        apply_completion_state(&mut value, true, "completed".into());
        assert_eq!(value.completed_at.as_deref(), Some("completed"));
        assert!(value.archive_verified_at.is_none());

        value.archive_verified_at = Some("separate-evidence".into());
        apply_completion_state(&mut value, false, "reopened".into());
        assert!(value.completed_at.is_none());
        assert_eq!(value.reopened_at.as_deref(), Some("reopened"));
        assert!(value.archive_verified_at.is_none());
    }

    #[test]
    fn archive_recovery_never_duplicates_existing_id_or_path() {
        let source = Catalogue {
            media: vec![media("stable", "hash", &["project-a"])],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let report = ProjectFinalizationReport {
            project_id: "project-a".into(),
            generated_at: "now".into(),
            collected_recordings: vec![],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        };
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report,
            BTreeMap::from([("device-a".into(), 1)]),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let (missing, issues) = recoverable_media(&metadata, &Catalogue::default());
        assert_eq!(missing.len(), 1);
        assert!(issues.is_empty());

        let (duplicate, issues) = recoverable_media(&metadata, &source);
        assert!(duplicate.is_empty());
        assert!(issues.is_empty());

        let mut conflict = media("other", "different", &[]);
        conflict.relative_path = metadata.media[0].relative_path.clone();
        let (duplicate, issues) = recoverable_media(
            &metadata,
            &Catalogue {
                media: vec![conflict],
                ..Default::default()
            },
        );
        assert!(duplicate.is_empty());
        assert_eq!(issues.len(), 1);
    }

    #[test]
    fn missing_identity_remains_recoverable_after_unrelated_catalogue_change() {
        let source = Catalogue {
            media: vec![media("missing", "missing-hash", &["project-a"])],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report("project-a"),
            BTreeMap::from([("device-a".into(), 4)]),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let changed_catalogue = Catalogue {
            media: vec![media("unrelated", "other-hash", &[])],
            ..Default::default()
        };
        let unrelated_revision = BTreeMap::from([("device-b".into(), 1)]);
        assert!(!portable_metadata_is_current(
            &metadata,
            &unrelated_revision
        ));
        let (recoverable, issues) = recoverable_media(&metadata, &changed_catalogue);
        assert_eq!(
            recoverable
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["missing"]
        );
        assert!(issues.is_empty());
    }

    #[test]
    fn archive_recovery_rejects_changed_and_missing_project_bytes() {
        let root = std::env::temp_dir().join(format!("kairix-recovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Collected")).unwrap();
        let path = root.join("Collected/clip.mp4");
        std::fs::write(&path, b"data").unwrap();
        let source = Catalogue {
            media: vec![media("stable", "hash", &["project-a"])],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let report = ProjectFinalizationReport {
            project_id: "project-a".into(),
            generated_at: "now".into(),
            collected_recordings: vec![CollectedRecording {
                media_id: "stable".into(),
                project_relative_path: "Collected/clip.mp4".into(),
                master_relative_path: "Master/stable.mp4".into(),
                sha256: "hash".into(),
                size_bytes: 4,
                project_file_modified_millis: None,
                project_file_identity: "fixture".into(),
            }],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        };
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report,
            BTreeMap::from([("device-a".into(), 1)]),
            BTreeMap::new(),
            &HashMap::new(),
        );
        assert!(
            verify_recovery_recording(&metadata, &metadata.media[0], &root, |_| {
                Ok("hash".into())
            })
            .is_ok()
        );
        assert!(
            verify_recovery_recording(&metadata, &metadata.media[0], &root, |_| {
                Ok("different".into())
            })
            .is_err()
        );
        std::fs::remove_file(&path).unwrap();
        assert!(
            verify_recovery_recording(&metadata, &metadata.media[0], &root, |_| {
                Ok("hash".into())
            })
            .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_registration_includes_only_manifest_verified_recordings() {
        let mut first = media("first", "hash-a", &["project-a"]);
        first.technical.size_bytes = 4;
        let mut second = media("second", "hash-b", &["project-a"]);
        second.technical.size_bytes = 5;
        let source = Catalogue {
            media: vec![first, second],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let report = ProjectFinalizationReport {
            project_id: "project-a".into(),
            generated_at: "now".into(),
            collected_recordings: vec![
                CollectedRecording {
                    media_id: "first".into(),
                    project_relative_path: "Collected/first.mp4".into(),
                    master_relative_path: "Master/first.mp4".into(),
                    sha256: "hash-a".into(),
                    size_bytes: 4,
                    project_file_modified_millis: None,
                    project_file_identity: "first-identity".into(),
                },
                CollectedRecording {
                    media_id: "second".into(),
                    project_relative_path: "Collected/second.mp4".into(),
                    master_relative_path: "Master/second.mp4".into(),
                    sha256: "hash-b".into(),
                    size_bytes: 5,
                    project_file_modified_millis: None,
                    project_file_identity: "second-identity".into(),
                },
            ],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            premiere_evidence_state: "current".into(),
            coverage: None,
            archive_complete: false,
        };
        let metadata = build_portable_metadata(
            &source.projects[0],
            &source,
            report,
            BTreeMap::from([("device-a".into(), 1)]),
            BTreeMap::new(),
            &HashMap::new(),
        );
        let manifest = BackupManifest {
            assets: vec![crate::backup::BackupAsset {
                relative_path: "Collected/first.mp4".into(),
                size_bytes: 4,
                sha256: "hash-a".into(),
                modified_millis: None,
                object_relative_path: None,
            }],
            ..Default::default()
        };
        assert_eq!(
            verified_external_media_ids(&metadata, &manifest),
            vec!["first"]
        );
        assert_eq!(
            verified_project_media_ids(&metadata),
            vec!["first", "second"]
        );
    }

    #[test]
    fn stale_portable_identity_recovery_excludes_mutable_metadata() {
        let mut item = media("first", "hash-a", &["project-a"]);
        item.tags = vec!["portable-tag".into()];
        item.notes = "portable notes".into();
        item.favourite = true;
        item.thumbnail_path = Some("thumb.jpg".into());
        let source = Catalogue {
            media: vec![item.clone()],
            projects: vec![project("project-a", true)],
            ..Default::default()
        };
        let snapshot = build_portable_metadata(
            &source.projects[0],
            &source,
            report("project-a"),
            BTreeMap::new(),
            BTreeMap::new(),
            &HashMap::new(),
        )
        .media
        .remove(0);
        let recovered = recovered_identity_item(&snapshot);
        assert_eq!(recovered.id, item.id);
        assert_eq!(recovered.relative_path, item.relative_path);
        assert_eq!(recovered.sha256, item.sha256);
        assert!(recovered.tags.is_empty());
        assert!(recovered.project_ids.is_empty());
        assert!(recovered.notes.is_empty());
        assert!(!recovered.favourite);
        assert!(recovered.thumbnail_path.is_none());
    }
}
