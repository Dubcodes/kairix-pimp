use crate::{fs_safe, sha256};
use std::{fs, fs::OpenOptions, io::Write, path::Path};
use uuid::Uuid;

/// Copy a derivative into the project-owned portable area without replacing
/// an existing object. Existing bytes are reusable only when their SHA-256
/// matches the source.
pub fn preserve_asset(
    project_root: &Path,
    source: &Path,
    relative_path: &str,
) -> Result<(u64, String), String> {
    let relative = fs_safe::validate_relative(relative_path)?;
    let source_snapshot = fs_safe::snapshot(source)?;
    let source_hash = sha256(source)?;
    let destination = project_root.join(relative);
    let parent = destination.parent().ok_or("Invalid portable asset path")?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot create portable asset directory: {error}"))?;
    if destination.exists() {
        let current = fs_safe::resolve_existing(project_root, relative_path)?;
        let snapshot = fs_safe::snapshot(&current)?;
        if snapshot.length == source_snapshot.length && sha256(&current)? == source_hash {
            return Ok((snapshot.length, source_hash));
        }
        return Err(format!(
            "Portable derivative already exists with different content: {relative_path}"
        ));
    }
    let staged = parent.join(format!(
        ".{}.{}.tmp",
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        Uuid::new_v4()
    ));
    let bytes = fs::read(source)
        .map_err(|error| format!("Cannot read derivative {}: {error}", source.display()))?;
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .map_err(|error| format!("Cannot stage portable derivative: {error}"))?;
        file.write_all(&bytes)
            .map_err(|error| format!("Cannot write portable derivative: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("Cannot flush portable derivative: {error}"))?;
    }
    if sha256(&staged)? != source_hash {
        let _ = fs::remove_file(&staged);
        return Err("Portable derivative verification failed".into());
    }
    if let Err(error) = fs_safe::promote_no_overwrite(&staged, &destination) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Cannot promote portable derivative: {error}"));
    }
    Ok((source_snapshot.length, source_hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserved_assets_are_verified_and_never_replaced() {
        let root = std::env::temp_dir().join(format!("kairix-project-archive-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.jpg");
        fs::write(&source, b"synthetic-thumbnail").unwrap();
        let (size, hash) = preserve_asset(&root, &source, "portable/thumb.jpg").unwrap();
        assert_eq!(size, 19);
        assert_eq!(hash, sha256(&root.join("portable/thumb.jpg")).unwrap());
        preserve_asset(&root, &source, "portable/thumb.jpg").unwrap();
        fs::write(&source, b"changed").unwrap();
        assert!(preserve_asset(&root, &source, "portable/thumb.jpg").is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
