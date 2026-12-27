//! Read-only checks of saved paths against a freshly hashed Working Project.
//! External references are findings, never alternate locations to read.
use crate::{
    catalogue::Catalogue,
    file_continuity::{open_protected_read, require_single_link},
    fs_safe,
    premiere_index::PremiereProjectIndex,
    project_finalization::CollectedRecording,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ArchiveCheck {
    pub relative_matches: Vec<String>,
    pub outside_project: Vec<String>,
    pub absolute_local: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub(crate) struct Findings {
    pub check: ArchiveCheck,
    pub missing: Vec<String>,
    pub unresolved: Vec<String>,
    pub issues: Vec<String>,
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Check each component before canonical resolution. Never follow a junction
/// (even a link with a target inside the folder can break after a move).
pub(crate) fn local_path(root: &Path, relative: &str) -> Result<Option<PathBuf>, String> {
    let mut path = root.to_path_buf();
    for component in fs_safe::validate_relative(relative)?.components() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(meta) if is_link(&meta) => return Err("link or reparse point".into()),
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        }
    }
    let resolved = fs_safe::resolve_existing(root, relative)?;
    if !resolved.is_file() {
        return Err("not a regular file".into());
    }
    Ok(Some(resolved))
}

// Lexical classification only. No external path is opened or canonicalized.
// A positive local result still requires checked canonical containment.
pub(crate) fn normalized(path: &str) -> String {
    let path = path.replace('\\', "/");
    #[cfg(windows)]
    let path = path.to_lowercase();
    if let Some(unc) = path.strip_prefix("//?/unc/") {
        return format!("//{unc}");
    }
    path.strip_prefix("//?/").unwrap_or(&path).to_owned()
}

fn under<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        return None;
    }
    path.strip_prefix(root.trim_end_matches('/'))?
        .strip_prefix('/')
}

pub(crate) fn ensure_separate_root(directory: &Path, master: &str) -> Result<(), String> {
    let project = normalized(&directory.to_string_lossy());
    let configured = normalized(master);
    if project == configured
        || under(&project, &configured).is_some()
        || under(&configured, &project).is_some()
        || Path::new(master)
            .canonicalize()
            .is_ok_and(|root| crate::paths_overlap(&root, directory))
    {
        return Err("The project and Master Bin folders overlap. Check a separate copy.".into());
    }
    Ok(())
}

pub(crate) fn inspect(
    directory: &Path,
    master: &str,
    index: Option<&mut PremiereProjectIndex>,
    catalogue: &Catalogue,
    copies: &[CollectedRecording],
    cancelled: impl Fn() -> bool,
) -> Result<Findings, String> {
    inspect_paths(
        directory,
        index,
        Scope::Project {
            master,
            catalogue,
            copies,
        },
        cancelled,
    )
}

// A test restore has no authority to use the live catalogue, linked originals
// or the local project's saved index. Its only evidence is the final reread.
pub(crate) fn inspect_restored(
    directory: &Path,
    index: &mut PremiereProjectIndex,
    files: &HashMap<String, String>,
    cancelled: impl Fn() -> bool,
) -> Result<Findings, String> {
    inspect_paths(directory, Some(index), Scope::Restored(files), cancelled)
}

enum Scope<'a> {
    Project {
        master: &'a str,
        catalogue: &'a Catalogue,
        copies: &'a [CollectedRecording],
    },
    Restored(&'a HashMap<String, String>),
}

fn inspect_paths(
    directory: &Path,
    index: Option<&mut PremiereProjectIndex>,
    scope: Scope<'_>,
    cancelled: impl Fn() -> bool,
) -> Result<Findings, String> {
    let mut result = Findings::default();
    let (master, media, copies, restored) = match scope {
        Scope::Project {
            master,
            catalogue,
            copies,
        } => {
            if !catalogue.issues.is_empty() || !catalogue.conflicts.is_empty() {
                result.issues.push(
                    "Catalogue issues or conflicts need review before relying on file matches."
                        .into(),
                );
            }
            (master, catalogue.media.as_slice(), copies, None)
        }
        Scope::Restored(files) => ("", &[][..], &[][..], Some(files)),
    };
    let Some(index) = index else {
        result.issues.push(
            "No current main project could be checked. Review the selected file and retry.".into(),
        );
        return Ok(result);
    };
    // Time ranges do not affect file resolution.
    result.issues.extend(
        index
            .issues
            .iter()
            .filter(|s| s.as_str() != crate::premiere_index::TIME_RANGE_LIMITATION)
            .cloned(),
    );
    let root = normalized(&directory.to_string_lossy());
    let master_root = normalized(master);
    let mut known = HashMap::new();
    for media in media {
        known
            .entry(normalized(&media.relative_path))
            .and_modify(|value| *value = None)
            .or_insert(Some(&media.id));
    }
    let mut by_path = HashMap::new();
    let mut by_id = HashMap::new();
    for copy in copies {
        by_path
            .entry(normalized(&copy.project_relative_path))
            .and_modify(|entry| *entry = None)
            .or_insert(Some(copy));
        by_id
            .entry(&copy.media_id)
            .or_insert(&copy.project_relative_path);
    }
    const MAX_REFERENCES: usize = 10_000;
    if index.media_references.len() > MAX_REFERENCES {
        result.issues.push(format!(
            "Dependency check limited to {MAX_REFERENCES} references. Coverage is incomplete."
        ));
    }
    for reference in index.media_references.iter_mut().take(MAX_REFERENCES) {
        if cancelled() {
            return Err("Archive check cancelled".into());
        }
        if matches!(
            reference.evidence.as_str(),
            "historical-reference-supported" | "previously-referenced-in-saved-project"
        ) {
            continue;
        }
        reference.media_id = None;
        let raw = &reference.path;
        let path = normalized(raw);
        if path.is_empty() || path.chars().all(|ch| ch.is_ascii_digit()) {
            result
                .unresolved
                .push(format!("{raw} (unrecognized reference)"));
            continue;
        }
        let absolute = raw.starts_with(['/', '\\']) || path.as_bytes().get(1..3) == Some(b":/");
        let relative = if absolute {
            if let Some(local) = under(&path, &root) {
                result.check.absolute_local.push(raw.clone());
                local
            } else {
                let master_path = under(&path, &master_root);
                let id = master_path.and_then(|p| known.get(p).copied().flatten());
                reference.media_id = id.cloned();
                let mut message = match master_path {
                    Some(_) => format!("Master Bin — {raw}"),
                    None => raw.clone(),
                };
                if let Some(copy) = id.and_then(|id| by_id.get(id)) {
                    message.push_str(&format!(" — matching copy in {copy}"));
                }
                result.check.outside_project.push(message);
                continue;
            }
        } else {
            &path
        };
        let resolved = match local_path(directory, relative) {
            Ok(Some(value)) => value,
            Ok(None) => {
                result.missing.push(raw.clone());
                continue;
            }
            Err(error) => {
                result.unresolved.push(format!("{raw} ({error})"));
                continue;
            }
        };
        let relative = resolved
            .strip_prefix(directory)
            .map_err(|_| "Dependency escaped the project folder")?;
        let key = normalized(&relative.to_string_lossy());
        let copy = by_path.get(&key).copied().flatten();
        let identity = if let Some(files) = restored {
            files.get(&key)
        } else {
            copy.map(|copy| &copy.project_file_identity)
        };
        let Some(identity) = identity else {
            let evidence = if restored.is_some() {
                "restored manifest"
            } else {
                "catalogue"
            };
            result.unresolved.push(format!(
                "{raw} (no unique verified {evidence} match at this path)"
            ));
            continue;
        };
        let file = open_protected_read(&resolved)?;
        require_single_link(&file)?;
        if crate::file_continuity::evidence_for_handle(&file)?.identity != *identity {
            return Err("Dependency changed during verification. Run the check again.".into());
        }
        if !matches!(
            reference.evidence.as_str(),
            "used-in-saved-timeline" | "imported-into-saved-project"
        ) {
            result.unresolved.push(format!("{raw} (usage unknown)"));
            continue;
        }
        reference.media_id = copy.map(|copy| copy.media_id.clone());
        if !absolute {
            result.check.relative_matches.push(raw.clone());
        }
    }
    if result.check.relative_matches.is_empty() {
        result
            .issues
            .push("No relative references with verified project copies were found.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::premiere_index::PremiereMediaReference;

    fn reference(path: &str) -> PremiereMediaReference {
        PremiereMediaReference {
            path: path.into(),
            evidence: "imported-into-saved-project".into(),
            ..Default::default()
        }
    }

    #[test]
    fn archive_check_rejects_overlap_and_never_follows_external_names() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .canonicalize()
            .unwrap();
        assert!(ensure_separate_root(&root, &root.to_string_lossy()).is_err());
        assert!(ensure_separate_root(&root, &root.join("nested").to_string_lossy()).is_err());
        assert!(ensure_separate_root(&root.join("nested"), &root.to_string_lossy()).is_err());
        let sibling = format!("{}-other", root.display());
        assert!(ensure_separate_root(&root, &sibling).is_ok());
        let mut index = PremiereProjectIndex {
            media_references: vec![
                reference(&format!("{sibling}/audio.wav")),
                reference("//unconfigured/share/clip.mov"),
                reference("../outside.mov"),
                reference("11898"),
                PremiereMediaReference {
                    evidence: "historical-reference-supported".into(),
                    ..reference("old.mov")
                },
            ],
            ..Default::default()
        };
        let findings = inspect(
            &root,
            "",
            Some(&mut index),
            &Catalogue::default(),
            &[],
            || false,
        )
        .unwrap();
        assert_eq!(findings.check.outside_project.len(), 2);
        assert_eq!(findings.unresolved.len(), 2);
        assert!(findings.missing.is_empty());
        assert!(findings.check.relative_matches.is_empty());
        assert!(inspect(
            &root,
            "",
            Some(&mut index),
            &Catalogue::default(),
            &[],
            || true
        )
        .is_err());
    }

    #[test]
    fn archive_check_never_treats_truncated_or_conflicted_evidence_as_complete() {
        let mut index = PremiereProjectIndex {
            media_references: vec![reference("1"); 10_001],
            ..Default::default()
        };
        let mut catalogue = Catalogue::default();
        catalogue.issues.push(crate::catalogue::CatalogueIssue {
            code: "conflict".into(),
            source: "log".into(),
            detail: "synthetic".into(),
        });
        let findings = inspect(
            Path::new("."),
            "",
            Some(&mut index),
            &catalogue,
            &[],
            || false,
        )
        .unwrap();
        assert_eq!(findings.unresolved.len(), 10_000);
        assert!(findings
            .issues
            .iter()
            .any(|issue| issue.contains("incomplete")));
        assert!(findings
            .issues
            .iter()
            .any(|issue| issue.contains("conflicts")));
    }

    #[test]
    fn archive_check_rejects_linked_files_on_supported_volumes() {
        let root = std::env::temp_dir().join(format!("pimp-check-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let original = root.join("original.wav");
        fs::write(&original, b"recording").unwrap();
        let alias = root.join("linked.wav");
        if fs::hard_link(&original, &alias).is_ok() {
            assert!(require_single_link(&open_protected_read(&alias).unwrap()).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&original, root.join("alias.wav")).unwrap();
            assert!(local_path(&root, "alias.wav").is_err());
        }
        assert_eq!(fs::read(&original).unwrap(), b"recording");
        fs::remove_dir_all(root).unwrap();
    }
}
