use serde::Deserialize;
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

const MANIFEST_NAME: &str = ".pimp-project.json";
const MAX_PROJECT_FOLDERS: usize = 5_000;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectCandidate {
    pub project_id: String,
    pub directory: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectDiscoveryScan {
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

fn read_identity(path: &Path) -> Result<String, String> {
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
    match (manifest.id, nested) {
        (Some(top), Some(nested)) if top != nested => {
            Err("Returned project manifest contains conflicting identities".into())
        }
        (Some(id), _) | (_, Some(id)) if !id.trim().is_empty() && id.len() <= 200 => Ok(id),
        _ => Err("Returned project manifest has no compatible identity".into()),
    }
}

pub fn scan_working_projects(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(usize),
) -> Result<ProjectDiscoveryScan, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve Working Projects root: {error}"))?;
    let mut result = ProjectDiscoveryScan::default();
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
            Ok(project_id) => result.candidates.push(ProjectCandidate {
                project_id,
                directory,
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
}
