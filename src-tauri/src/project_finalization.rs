use crate::catalogue::{Catalogue, IntegrityEvidence, MediaItem, ProjectRecord, TechnicalMetadata};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
};

pub const PORTABLE_METADATA_FILENAME: &str = ".pimp-project-metadata.json";
pub const PORTABLE_METADATA_SCHEMA_VERSION: u32 = 1;
pub const MAX_PORTABLE_METADATA_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_COLLECTION_CANDIDATES: usize = 4_096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCandidate {
    pub relative_path: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CollectedRecording {
    pub media_id: String,
    pub project_relative_path: String,
    pub master_relative_path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedRecording {
    pub media_id: String,
    pub unfinished_project_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFinalizationReport {
    pub project_id: String,
    pub generated_at: String,
    pub collected_recordings: Vec<CollectedRecording>,
    pub unresolved_dependencies: Vec<String>,
    pub missing_files: Vec<String>,
    pub shared_with_unfinished_projects: Vec<SharedRecording>,
    pub issues: Vec<String>,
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
    for media in &catalogue.media {
        by_hash.entry(&media.sha256).or_default().push(media);
    }
    let mut matches = Vec::new();
    let mut issues = Vec::new();
    for candidate in candidates.iter().take(MAX_COLLECTION_CANDIDATES) {
        let hash = match hash_file(candidate) {
            Ok(hash) => hash,
            Err(error) => {
                issues.push(format!("{}: {error}", candidate.relative_path));
                continue;
            }
        };
        let known = by_hash.get(hash.as_str()).cloned().unwrap_or_default();
        match known.as_slice() {
            [media] => matches.push(CollectedRecording {
                media_id: media.id.clone(),
                project_relative_path: candidate.relative_path.clone(),
                master_relative_path: media.relative_path.clone(),
                sha256: hash,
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

pub fn shared_with_unfinished_projects(
    project_id: &str,
    collected: &[CollectedRecording],
    catalogue: &Catalogue,
) -> Vec<SharedRecording> {
    let collected_ids = collected
        .iter()
        .map(|recording| recording.media_id.as_str())
        .collect::<BTreeSet<_>>();
    let project_state = catalogue
        .projects
        .iter()
        .map(|project| (project.id.as_str(), project.completed_at.is_some()))
        .collect::<HashMap<_, _>>();
    let mut shared = catalogue
        .media
        .iter()
        .filter(|media| collected_ids.contains(media.id.as_str()))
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
            derivatives: PortableDerivativeReferences {
                static_thumbnail: media.thumbnail_path.clone(),
                shared_hover_preview_key: is_video_type(&media.file_type)
                    .then(|| media.sha256.clone()),
            },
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
        extensions: BTreeMap::new(),
    }
}

pub fn restoration_patches(
    metadata: &PortableProjectMetadata,
    catalogue: &Catalogue,
) -> Vec<RestorationPatch> {
    if metadata.schema_version != PORTABLE_METADATA_SCHEMA_VERSION {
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
        }];
        let (matched, issues) =
            match_collected_recordings(&candidates, &catalogue, |_| Ok("content-hash".into()));
        assert!(issues.is_empty());
        assert_eq!(matched[0].media_id, "stable");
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
        }];
        assert_eq!(
            shared_with_unfinished_projects("project-a", &collected, &catalogue)[0]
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
            archive_complete: false,
        };
        let metadata = build_portable_metadata(&source.projects[0], &source, report);
        let mut current = media("stable", "hash", &[]);
        current.tags.clear();
        current.notes.clear();
        current.favourite = false;
        let target = Catalogue {
            media: vec![current],
            ..Default::default()
        };
        let patches = restoration_patches(&metadata, &target);
        assert_eq!(patches.len(), 1);
        assert_eq!(patches[0].tags_to_add, vec!["tag"]);
        assert_eq!(patches[0].projects_to_add, vec!["project-a"]);
        assert_eq!(patches[0].notes_if_empty.as_deref(), Some("note"));
        assert!(patches[0].favourite_if_false);

        let substituted = Catalogue {
            media: vec![media("stable", "different-hash", &[])],
            ..Default::default()
        };
        assert!(restoration_patches(&metadata, &substituted).is_empty());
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
            }],
            unresolved_dependencies: vec![],
            missing_files: vec![],
            shared_with_unfinished_projects: vec![],
            issues: vec![],
            archive_complete: false,
        };

        let metadata = build_portable_metadata(&source.projects[0], &source, report);
        assert_eq!(metadata.media.len(), 1);
        assert_eq!(metadata.media[0].id, "stable");
        assert_eq!(
            metadata.media[0]
                .derivatives
                .shared_hover_preview_key
                .as_deref(),
            Some("hash")
        );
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
}
