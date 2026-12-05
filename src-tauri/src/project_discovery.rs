use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

const MANIFEST_NAME: &str = ".pimp-project.json";
const MAX_PROJECT_FOLDERS: usize = 5_000;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviousPathObservation {
    Present,
    ConfirmedMissing,
    Indeterminate,
}

pub fn observe_previous_path(path: &Path) -> PreviousPathObservation {
    match fs::symlink_metadata(path) {
        Ok(_) => PreviousPathObservation::Present,
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            PreviousPathObservation::Indeterminate
        }
        Err(_) => {
            let mut ancestor = path.parent();
            while let Some(current) = ancestor {
                match fs::symlink_metadata(current) {
                    Ok(metadata) if metadata.is_dir() => {
                        return PreviousPathObservation::ConfirmedMissing;
                    }
                    Ok(_) => return PreviousPathObservation::Indeterminate,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        ancestor = current.parent();
                    }
                    Err(_) => return PreviousPathObservation::Indeterminate,
                }
            }
            PreviousPathObservation::Indeterminate
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectCandidate {
    pub project_id: String,
    pub directory: PathBuf,
    pub manifest_fingerprint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectDiscoveryScan {
    pub authorized_root: PathBuf,
    pub folders_inspected: usize,
    pub candidates: Vec<ProjectCandidate>,
    pub issues: Vec<String>,
    pub cancelled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestIdentity {
    #[serde(default = "default_manifest_schema")]
    schema_version: u32,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    project: Option<NestedProjectIdentity>,
}

fn default_manifest_schema() -> u32 {
    1
}

#[derive(Deserialize)]
struct NestedProjectIdentity {
    id: Option<String>,
}

fn read_identity(path: &Path) -> Result<(String, String), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect returned project manifest: {error}"))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_MANIFEST_BYTES {
        return Err("Returned project manifest is not a bounded regular file".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Cannot read returned project manifest: {error}"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("Returned project manifest exceeds the 1 MiB limit".into());
    }
    let manifest: ManifestIdentity = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Returned project manifest is invalid JSON: {error}"))?;
    if manifest.schema_version == 0 || manifest.schema_version > 2 {
        return Err(format!(
            "Returned project manifest schema {} is unsupported",
            manifest.schema_version
        ));
    }
    let nested = manifest.project.and_then(|project| project.id);
    let project_id = match (manifest.id, nested) {
        (Some(top), Some(nested)) if top != nested => {
            return Err("Returned project manifest contains conflicting identities".into());
        }
        (Some(id), _) | (_, Some(id)) if !id.trim().is_empty() && id.len() <= 200 => id,
        _ => return Err("Returned project manifest has no compatible identity".into()),
    };
    Ok((project_id, format!("{:x}", Sha256::digest(&bytes))))
}

pub fn revalidate_candidate(
    authorized_root: &Path,
    candidate: &ProjectCandidate,
) -> Result<ProjectCandidate, String> {
    let root = authorized_root
        .canonicalize()
        .map_err(|error| format!("Cannot revalidate Working Projects root: {error}"))?;
    let directory = candidate
        .directory
        .canonicalize()
        .map_err(|error| format!("Returned project folder is no longer accessible: {error}"))?;
    if !crate::fs_safe::within(&root, &directory) || directory == root {
        return Err("Returned project folder escaped the authorized Working Projects root".into());
    }
    let manifest = directory.join(MANIFEST_NAME);
    let (project_id, manifest_fingerprint) = read_identity(&manifest)?;
    if project_id != candidate.project_id {
        return Err(format!(
            "Returned project manifest identity changed from {} to {project_id}",
            candidate.project_id
        ));
    }
    if manifest_fingerprint != candidate.manifest_fingerprint {
        return Err(format!(
            "Returned project manifest for {project_id} changed after discovery"
        ));
    }
    Ok(ProjectCandidate {
        project_id,
        directory,
        manifest_fingerprint,
    })
}

pub fn scan_working_projects(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(usize),
) -> Result<ProjectDiscoveryScan, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve Working Projects root: {error}"))?;
    let mut result = ProjectDiscoveryScan {
        authorized_root: root.clone(),
        ..Default::default()
    };
    for entry in WalkDir::new(&root)
        .min_depth(1)
        .max_depth(2)
        .follow_links(false)
    {
        if cancelled() {
            result.cancelled = true;
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result
                    .issues
                    .push(format!("Project discovery entry failed: {error}"));
                continue;
            }
        };
        if entry.depth() == 1 && entry.file_type().is_dir() {
            result.folders_inspected += 1;
            if result.folders_inspected > MAX_PROJECT_FOLDERS {
                return Err(format!(
                    "Working Projects discovery is limited to {MAX_PROJECT_FOLDERS} folders"
                ));
            }
            progress(result.folders_inspected);
            continue;
        }
        if entry.depth() != 2 || entry.file_name() != MANIFEST_NAME {
            continue;
        }
        let Some(directory) = entry.path().parent() else {
            continue;
        };
        let directory = match directory.canonicalize() {
            Ok(directory) if directory.starts_with(&root) => directory,
            _ => {
                result
                    .issues
                    .push("Returned project folder escaped the authorized root".into());
                continue;
            }
        };
        match read_identity(entry.path()) {
            Ok((project_id, manifest_fingerprint)) => result.candidates.push(ProjectCandidate {
                project_id,
                directory,
                manifest_fingerprint,
            }),
            Err(error) => result.issues.push(error),
        }
    }
    result.candidates.sort_by(|left, right| {
        left.project_id
            .cmp(&right.project_id)
            .then_with(|| left.directory.cmp(&right.directory))
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use uuid::Uuid;

    fn temporary(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pimp-project-discovery-{name}-{}", Uuid::new_v4()))
    }

    #[test]
    fn discovers_only_bounded_top_level_project_manifests() {
        let root = temporary("bounded");
        fs::create_dir_all(root.join("Returned Project/assets/deep")).unwrap();
        fs::write(
            root.join("Returned Project/.pimp-project.json"),
            br#"{"id":"project-a"}"#,
        )
        .unwrap();
        fs::write(
            root.join("Returned Project/assets/deep/.pimp-project.json"),
            br#"{"schemaVersion":2,"id":"must-not-be-seen"}"#,
        )
        .unwrap();
        let scan = scan_working_projects(&root, || false, |_| {}).unwrap();
        assert_eq!(scan.folders_inspected, 1);
        assert_eq!(scan.candidates.len(), 1);
        assert_eq!(scan.candidates[0].project_id, "project-a");
        assert_eq!(
            revalidate_candidate(&scan.authorized_root, &scan.candidates[0]).unwrap(),
            scan.candidates[0]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_stops_between_project_folders() {
        let root = temporary("cancel");
        for index in 0..20 {
            fs::create_dir_all(root.join(format!("Project {index}"))).unwrap();
        }
        let cancel = AtomicBool::new(false);
        let scan = scan_working_projects(
            &root,
            || cancel.load(Ordering::Relaxed),
            |folders| {
                if folders == 3 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        )
        .unwrap();
        assert!(scan.cancelled);
        assert_eq!(scan.folders_inspected, 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn substituted_manifest_is_rejected_before_reassociation() {
        let root = temporary("substituted");
        let directory = root.join("Returned Project");
        fs::create_dir_all(&directory).unwrap();
        let manifest = directory.join(MANIFEST_NAME);
        fs::write(&manifest, br#"{"id":"project-a"}"#).unwrap();
        let scan = scan_working_projects(&root, || false, |_| {}).unwrap();
        fs::write(&manifest, br#"{"id":"project-b"}"#).unwrap();
        let error = revalidate_candidate(&scan.authorized_root, &scan.candidates[0]).unwrap_err();
        assert!(error.contains("identity changed"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn previous_path_observation_distinguishes_present_missing_and_indeterminate() {
        let root = temporary("previous-path");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(
            observe_previous_path(&root),
            PreviousPathObservation::Present
        );
        assert_eq!(
            observe_previous_path(&root.join("missing/project")),
            PreviousPathObservation::ConfirmedMissing
        );
        assert_eq!(
            observe_previous_path(Path::new("single-missing-component")),
            PreviousPathObservation::Indeterminate
        );
        fs::remove_dir_all(root).unwrap();
    }
}
