use crate::{catalogue::Catalogue, premiere_index::PremiereProjectIndex};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
pub struct ProjectUsageIndex {
    pub index: PremiereProjectIndex,
    pub current_snapshot: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUsageEvidence {
    pub project_id: String,
    pub media_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub historical: bool,
    pub uncertain: bool,
}

#[derive(Default)]
struct AccumulatedEvidence {
    current_rank: u8,
    historical: bool,
    uncertain: bool,
}

fn category_rank(category: &str) -> u8 {
    match category {
        "timeline" => 3,
        "imported" => 2,
        "unverified" => 1,
        _ => 0,
    }
}

fn ranked_category(rank: u8) -> Option<String> {
    match rank {
        3 => Some("timeline".into()),
        2 => Some("imported".into()),
        1 => Some("unverified".into()),
        _ => None,
    }
}

pub fn classify_project_usage(
    catalogue: &Catalogue,
    indexes: &HashMap<String, ProjectUsageIndex>,
) -> Vec<ProjectUsageEvidence> {
    classify_for_projects(catalogue, indexes, &catalogue.projects)
}

pub fn classify_for_projects(
    catalogue: &Catalogue,
    indexes: &HashMap<String, ProjectUsageIndex>,
    projects: &[crate::catalogue::ProjectRecord],
) -> Vec<ProjectUsageEvidence> {
    let mut evidence = BTreeMap::<(String, String), AccumulatedEvidence>::new();
    for project in projects {
        if let Some(saved) = indexes.get(&project.id) {
            let current_snapshot = saved.current_snapshot;
            let timeline_supported = current_snapshot
                && saved.index.current_evidence_complete
                && saved.index.status == "supported";
            for reference in &saved.index.media_references {
                let Some(media_id) = reference.media_id.as_ref() else {
                    continue;
                };
                let accumulated = evidence
                    .entry((project.id.clone(), media_id.clone()))
                    .or_default();
                match reference.evidence.as_str() {
                    "used-in-saved-timeline" if timeline_supported => {
                        accumulated.current_rank = accumulated.current_rank.max(3);
                    }
                    // A structurally parsed, identity-matched import is positive
                    // membership evidence even when unsupported graph relations
                    // prevent a complete timeline classification.
                    "imported-into-saved-project" | "used-in-saved-timeline"
                        if current_snapshot
                            && (reference.saved_import
                                || reference.evidence == "imported-into-saved-project") =>
                    {
                        accumulated.current_rank = accumulated.current_rank.max(2);
                        accumulated.uncertain |= !timeline_supported;
                    }
                    "used-in-saved-timeline"
                    | "imported-into-saved-project"
                    | "historical-reference-supported"
                    | "previously-referenced-in-saved-project" => {
                        accumulated.historical = true;
                        if !timeline_supported {
                            accumulated.uncertain = true;
                        }
                    }
                    "unclassified-project-reference" => accumulated.uncertain = true,
                    _ => {}
                }
            }
        }
        for media in catalogue
            .media
            .iter()
            .filter(|media| media.project_ids.contains(&project.id))
        {
            let accumulated = evidence
                .entry((project.id.clone(), media.id.clone()))
                .or_default();
            accumulated.current_rank = accumulated.current_rank.max(category_rank("unverified"));
        }
    }
    evidence
        .into_iter()
        .map(
            |((project_id, media_id), accumulated)| ProjectUsageEvidence {
                project_id,
                media_id,
                category: ranked_category(accumulated.current_rank),
                historical: accumulated.historical,
                uncertain: accumulated.uncertain,
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{MediaItem, ProjectRecord};

    fn media(id: &str, projects: &[&str]) -> MediaItem {
        MediaItem {
            id: id.into(),
            relative_path: format!("20261201/{id}.mp4"),
            source_relative_path: None,
            original_filename: format!("{id}.mp4"),
            sha256: format!("hash-{id}"),
            capture_date: None,
            capture_date_provenance: "unknown".into(),
            ingest_date: "2026-12-01".into(),
            file_type: "mp4".into(),
            tags: vec![],
            project_ids: projects.iter().map(|id| (*id).into()).collect(),
            notes: String::new(),
            favourite: false,
            technical: Default::default(),
            thumbnail_path: None,
            attached_audio_id: None,
            available: true,
            needs_review: false,
            observed_size: None,
            observed_modified_millis: None,
            integrity_by_device: Default::default(),
        }
    }

    fn project(id: &str) -> ProjectRecord {
        ProjectRecord {
            id: id.into(),
            name: id.into(),
            working_directory: ".".into(),
            media_ids: vec![],
            notes: String::new(),
            tags: vec![],
            created_at: String::new(),
            completed_at: None,
            reopened_at: None,
            archive_verified_at: None,
        }
    }

    fn saved(references: &[(&str, &str)], complete: bool, current: bool) -> ProjectUsageIndex {
        ProjectUsageIndex {
            current_snapshot: current,
            index: PremiereProjectIndex {
                parser_version: crate::premiere_index::PARSER_VERSION.into(),
                status: if complete { "supported" } else { "partial" }.into(),
                current_evidence_complete: complete,
                media_references: references
                    .iter()
                    .map(
                        |(id, evidence)| crate::premiere_index::PremiereMediaReference {
                            path: format!("{id}.mp4"),
                            media_id: Some((*id).into()),
                            evidence: (*evidence).into(),
                            ..Default::default()
                        },
                    )
                    .collect(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn precedence_is_order_independent_and_project_specific() {
        let catalogue = Catalogue {
            media: vec![media("video", &["project-a"]), media("audio", &[])],
            projects: vec![project("project-a"), project("project-b")],
            ..Default::default()
        };
        for references in [
            vec![
                ("video", "imported-into-saved-project"),
                ("video", "used-in-saved-timeline"),
            ],
            vec![
                ("video", "used-in-saved-timeline"),
                ("video", "imported-into-saved-project"),
            ],
        ] {
            let indexes = HashMap::from([
                ("project-a".into(), saved(&references, true, true)),
                (
                    "project-b".into(),
                    saved(&[("audio", "imported-into-saved-project")], true, true),
                ),
            ]);
            let usage = classify_project_usage(&catalogue, &indexes);
            assert!(usage.iter().any(|entry| entry.project_id == "project-a"
                && entry.media_id == "video"
                && entry.category.as_deref() == Some("timeline")));
            assert!(usage.iter().any(|entry| entry.project_id == "project-b"
                && entry.media_id == "audio"
                && entry.category.as_deref() == Some("imported")));
        }
    }

    #[test]
    fn historical_incomplete_and_stale_indexes_never_become_current() {
        let catalogue = Catalogue {
            media: vec![media("manual", &["project-a"]), media("old", &[])],
            projects: vec![project("project-a")],
            ..Default::default()
        };
        for mut index in [
            saved(&[("old", "used-in-saved-timeline")], false, true),
            saved(&[("old", "imported-into-saved-project")], true, false),
        ] {
            index
                .index
                .media_references
                .push(crate::premiere_index::PremiereMediaReference {
                    path: "history.mp4".into(),
                    media_id: Some("history".into()),
                    evidence: "historical-reference-supported".into(),
                    ..Default::default()
                });
            let usage =
                classify_project_usage(&catalogue, &HashMap::from([("project-a".into(), index)]));
            assert!(usage.iter().any(|entry| entry.media_id == "manual"
                && entry.category.as_deref() == Some("unverified")));
            assert!(usage.iter().any(|entry| entry.media_id == "old"
                && entry.category.is_none()
                && entry.historical
                && entry.uncertain));
            assert!(usage.iter().any(|entry| entry.media_id == "history"
                && entry.category.is_none()
                && entry.historical));
        }
    }

    #[test]
    fn project_without_index_or_manual_association_has_no_current_evidence() {
        let catalogue = Catalogue {
            media: vec![media("unassociated", &[])],
            projects: vec![project("project-a")],
            ..Default::default()
        };
        assert!(classify_project_usage(&catalogue, &HashMap::new()).is_empty());
    }

    #[test]
    fn current_import_membership_survives_incomplete_timeline_evidence() {
        let catalogue = Catalogue {
            media: vec![media("imported", &[])],
            projects: vec![project("project-a")],
            ..Default::default()
        };
        let usage = classify_project_usage(
            &catalogue,
            &HashMap::from([(
                "project-a".into(),
                saved(&[("imported", "imported-into-saved-project")], false, true),
            )]),
        );
        assert!(usage.iter().any(|entry| entry.media_id == "imported"
            && entry.category.as_deref() == Some("imported")
            && entry.uncertain));
    }
}
