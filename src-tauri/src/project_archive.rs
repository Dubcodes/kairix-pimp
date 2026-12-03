use crate::{
    file_continuity::{
        create_staging_file, evidence_for_handle, open_protected_read, verify_staged_handle,
        ContinuityEvidence,
    },
    fs_safe, sha256,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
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
    let project_root = project_root
        .canonicalize()
        .map_err(|error| format!("Cannot resolve portable project root: {error}"))?;
    let source_snapshot = fs_safe::snapshot(source)?;
    let source_hash = sha256(source)?;
    let destination = fs_safe::resolve_for_create(&project_root, relative_path)?;
    let parent = destination.parent().ok_or("Invalid portable asset path")?;
    if destination.exists() {
        let current = fs_safe::resolve_existing(&project_root, relative_path)?;
        let snapshot = fs_safe::snapshot(&current)?;
        if snapshot.length == source_snapshot.length && sha256(&current)? == source_hash {
            return Ok((snapshot.length, source_hash));
        }
        return Err(format!(
            "Portable derivative already exists with different content: {relative_path}"
        ));
    }
    let staged_name = format!(
        ".{}.{}.tmp",
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        Uuid::new_v4()
    );
    let staged_relative = relative
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(&staged_name)
        .to_string_lossy()
        .replace('\\', "/");
    let staged = fs_safe::resolve_for_create(&project_root, &staged_relative)?;
    if staged.parent() != Some(parent) {
        return Err("Portable derivative staging escaped its destination directory".into());
    }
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

pub fn restore_asset(
    portable_root: &Path,
    portable_relative_path: &str,
    expected_size: u64,
    expected_sha256: &str,
    destination_root: &Path,
    destination_relative_path: &str,
) -> Result<(), String> {
    let source = fs_safe::resolve_existing(portable_root, portable_relative_path)?;
    let snapshot = fs_safe::snapshot(&source)?;
    if snapshot.length != expected_size || sha256(&source)? != expected_sha256 {
        return Err("Portable derivative bytes do not match their recorded identity".into());
    }
    let (size, hash) = preserve_asset(destination_root, &source, destination_relative_path)?;
    if size != expected_size || hash != expected_sha256 {
        return Err("Restored derivative identity is inconsistent".into());
    }
    Ok(())
}

pub(crate) struct VerifiedRestoreCopy {
    pub(crate) staged_path: PathBuf,
    staged_handle: Option<File>,
    staged_evidence: ContinuityEvidence,
    pub(crate) bytes: u64,
}

pub(crate) fn stage_verified_recording(
    source: &Path,
    staged_path: &Path,
    expected_size: u64,
    expected_sha256: &str,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(u64) -> Result<(), String>,
) -> Result<VerifiedRestoreCopy, String> {
    let mut input = open_protected_read(source)?;
    let source_before = evidence_for_handle(&input)?;
    if source_before.length != expected_size {
        return Err("Archived recording size no longer matches verified evidence".into());
    }
    let mut output = create_staging_file(staged_path)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut copied = 0_u64;
    loop {
        if cancelled() {
            return Err("__cancelled__".into());
        }
        let read = input
            .read(&mut buffer)
            .map_err(|error| format!("Interrupted archive read: {error}"))?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|error| format!("Interrupted restore staging write: {error}"))?;
        digest.update(&buffer[..read]);
        copied += read as u64;
        progress(copied)?;
    }
    output
        .sync_all()
        .map_err(|error| format!("Cannot flush restored staging bytes: {error}"))?;
    if copied != expected_size || format!("{:x}", digest.finalize()) != expected_sha256 {
        return Err("Archived recording content no longer matches verified evidence".into());
    }
    if evidence_for_handle(&input)? != source_before {
        return Err("Archived recording changed during restoration".into());
    }
    let staged_evidence = evidence_for_handle(&output)?;
    verify_staged_handle(
        &mut output,
        &staged_evidence,
        expected_size,
        expected_sha256,
        "deep",
    )?;
    Ok(VerifiedRestoreCopy {
        staged_path: staged_path.to_path_buf(),
        staged_handle: Some(output),
        staged_evidence,
        bytes: copied,
    })
}

pub(crate) fn promote_verified_recording(
    copy: &mut VerifiedRestoreCopy,
    destination: &Path,
) -> Result<(), String> {
    fs_safe::promote_no_overwrite(&copy.staged_path, destination)?;
    let handle = copy
        .staged_handle
        .take()
        .ok_or("Verified restore staging handle is unavailable")?;
    if evidence_for_handle(&handle)? != copy.staged_evidence {
        return Err("Promoted restore no longer matches verified staging evidence".into());
    }
    drop(handle);
    Ok(())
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

    #[test]
    fn portable_asset_destination_rejects_link_escape() {
        let root = std::env::temp_dir().join(format!("kairix-project-link-{}", Uuid::new_v4()));
        let project = root.join("project");
        let outside = root.join("outside");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let source = root.join("source.jpg");
        fs::write(&source, b"synthetic-thumbnail").unwrap();
        let link = project.join("portable");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&outside, &link);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside, &link);
        if let Err(error) = linked {
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314)
            {
                fs::remove_dir_all(root).unwrap();
                return;
            }
            panic!("cannot create test directory link: {error}");
        }
        assert!(preserve_asset(&project, &source, "portable/thumb.jpg").is_err());
        assert!(!outside.join("thumb.jpg").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn staged_restore_rejects_changed_content_and_cancellation() {
        let root = std::env::temp_dir().join(format!("kairix-restore-stage-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        fs::write(&source, b"synthetic-media").unwrap();
        let staged = root.join("staged.part");
        assert!(
            stage_verified_recording(&source, &staged, 15, "wrong-hash", || false, |_| Ok(()))
                .is_err()
        );
        let _ = fs::remove_file(&staged);
        assert_eq!(
            stage_verified_recording(&source, &staged, 15, "unused", || true, |_| Ok(()))
                .err()
                .as_deref(),
            Some("__cancelled__")
        );
        fs::remove_dir_all(root).unwrap();
    }
}
