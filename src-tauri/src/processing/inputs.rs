//! Bind the reviewed audio source before caching or retrying a transcript.
use super::{valid_hash, ProcessingConfiguration, ProcessingJob};
use crate::{
    catalogue::{Catalogue, MediaItem},
    fs_safe, DeviceSettings,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Input {
    pub media_id: String,
    pub content_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_ms: Option<i64>,
}

impl Input {
    pub(super) fn valid(&self) -> bool {
        !self.media_id.trim().is_empty()
            && valid_hash(&self.content_sha256)
            && self
                .offset_ms
                .is_none_or(|ms| ms.unsigned_abs() <= 86_400_000)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub media_id: String,
    pub content_sha256: String,
    pub configuration: ProcessingConfiguration,
}

impl Request {
    pub(crate) fn for_retry(job: &ProcessingJob) -> Result<Self, String> {
        Ok(Self {
            media_id: job.media_id.clone(),
            content_sha256: job.content_sha256.clone(),
            configuration: job
                .configuration
                .clone()
                .ok_or("Queue the recording again to select its settings.")?,
        })
    }
}

pub(crate) fn validate(
    requests: &[Request],
    catalogue: &Catalogue,
    settings: &DeviceSettings,
) -> Result<(), String> {
    if requests.is_empty() {
        return Err("Select at least one recording.".into());
    }
    let mut conflicts: HashSet<_> = catalogue
        .conflicts
        .iter()
        .map(|c| c.entity_id.as_str())
        .collect();
    let mut by_id = HashMap::new();
    for item in &catalogue.media {
        if by_id.insert(item.id.as_str(), item).is_some() {
            conflicts.insert(&item.id);
        }
    }
    let master = Path::new(&settings.master_bin_path);
    if !master.is_absolute() {
        return Err("Choose an absolute Master Bin path.".into());
    }
    let check = |id: &str, hash: &str| -> Result<&MediaItem, String> {
        let item = *by_id
            .get(id)
            .ok_or("A selected recording or audio source is missing. Refresh the Library.")?;
        if conflicts.contains(id)
            || item
                .integrity_by_device
                .get(&settings.device_id)
                .map_or(item.needs_review, |e| e.needs_review)
        {
            return Err(format!(
                "Review {} in the Library first.",
                item.original_filename
            ));
        }
        if !valid_hash(hash) || !item.sha256.eq_ignore_ascii_case(hash) {
            return Err(format!(
                "{} changed. Queue the current version instead.",
                item.original_filename
            ));
        }
        let path = fs_safe::resolve_existing(master, &item.relative_path).map_err(|_| {
            format!(
                "{} is offline or outside the Master Bin.",
                item.original_filename
            )
        })?;
        let meta = path
            .metadata()
            .map_err(|_| format!("Cannot inspect {}.", item.original_filename))?;
        if !meta.is_file() || meta.len() == 0 || meta.len() != item.technical.size_bytes {
            return Err(format!(
                "Check the size and availability of {}.",
                item.original_filename
            ));
        }
        Ok(item)
    };
    let mut selected = HashSet::new();
    for request in requests {
        if !selected.insert(&request.media_id) {
            return Err("Duplicate recording in selection.".into());
        }
        request.configuration.hash()?;
        let video = check(&request.media_id, &request.content_sha256)?;
        if !request.configuration.transcript {
            continue;
        }
        let input = request
            .configuration
            .audio_input
            .as_ref()
            .ok_or("Queue the recording again to choose the transcript audio.")?;
        let audio = if input.media_id == video.id {
            if input.offset_ms.is_some() {
                return Err("A manual offset requires a paired WAV.".into());
            }
            if !video.sha256.eq_ignore_ascii_case(&input.content_sha256) {
                return Err("The recording audio changed.".into());
            }
            video
        } else {
            let wav = check(&input.media_id, &input.content_sha256)?;
            if !matches!(
                video.file_type.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "m4v"
            ) || video.attached_audio_id.as_deref() != Some(wav.id.as_str())
                || !wav.file_type.eq_ignore_ascii_case("wav")
            {
                return Err(
                    "The selected WAV is no longer paired. Review the transcript audio.".into(),
                );
            }
            wav
        };
        if audio.technical.has_audio == Some(false) {
            return Err(format!(
                "{} has no audio stream. Choose another input or turn off Transcript.",
                audio.original_filename
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalogue::pair_audio, processing::enqueue};
    use serde_json::json;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn setup() -> (Fixture, Catalogue, DeviceSettings, Request) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.test-tmp")
            .join(format!("audio-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let f = Fixture(dir);
        let mut catalogue = Catalogue::default();
        for (id, name, ext, byte) in [
            ("clip", "scene.mp4", "mp4", "a"),
            ("sound", "scene.wav", "wav", "b"),
            ("other", "other.wav", "wav", "c"),
        ] {
            fs::write(f.0.join(name), b"data").unwrap();
            catalogue.media.push(serde_json::from_value(json!({
                "id":id,"originalFilename":name,"relativePath":name,"fileType":ext,"sha256":byte.repeat(64),
                "captureDateProvenance":"unknown","ingestDate":"2026-01-01","technical":{"sizeBytes":4,"hasAudio":true}
            })).unwrap());
        }
        pair_audio(&mut catalogue);
        let settings = DeviceSettings {
            master_bin_path: f.0.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let req = serde_json::from_value(json!({
            "mediaId":"clip","contentSha256":"a".repeat(64),"configuration":{"schemaVersion":1,
            "execution":"local-only","transcript":true,"visualObservations":false,
            "audioInput":{"mediaId":"sound","contentSha256":"b".repeat(64)}}
        }))
        .unwrap();
        (f, catalogue, settings, req)
    }

    #[test]
    fn input_choice_and_content_are_part_of_the_request_identity() {
        let (_f, mut cat, s, mut req) = setup();
        let mut jobs = vec![];
        let mut queue = |cat: &Catalogue, r: &Request| {
            validate(std::slice::from_ref(r), cat, &s).unwrap();
            enqueue(
                &mut jobs,
                &[],
                &r.media_id,
                &r.content_sha256,
                r.configuration.clone(),
            )
            .unwrap()
        };
        let paired = queue(&cat, &req);
        assert_eq!(queue(&cat, &req).id, paired.id);
        let saved: ProcessingJob =
            serde_json::from_slice(&serde_json::to_vec(&paired).unwrap()).unwrap();
        assert_eq!(
            Request::for_retry(&saved).unwrap().configuration,
            req.configuration
        );
        cat.media[1].sha256 = "d".repeat(64);
        assert!(validate(&[Request::for_retry(&saved).unwrap()], &cat, &s).is_err());
        req.configuration
            .audio_input
            .as_mut()
            .unwrap()
            .content_sha256 = "d".repeat(64);
        let changed = queue(&cat, &req);
        assert_ne!(changed.configuration_hash, paired.configuration_hash);
        req.configuration.audio_input = Some(Input {
            media_id: "clip".into(),
            offset_ms: None,
            content_sha256: req.content_sha256.clone(),
        });
        let embedded = queue(&cat, &req);
        assert_ne!(embedded.configuration_hash, paired.configuration_hash);
        assert_eq!(jobs.len(), 3);
        req.configuration.audio_input.as_mut().unwrap().offset_ms = Some(200);
        assert!(validate(&[req], &cat, &s).is_err());
    }

    #[test]
    fn paired_offsets_survive_retry_and_change_request_identity() {
        let (_f, cat, s, mut req) = setup();
        let mut jobs = vec![];
        for offset in [None, Some(0), Some(-500), Some(500)] {
            req.configuration.audio_input.as_mut().unwrap().offset_ms = offset;
            validate(std::slice::from_ref(&req), &cat, &s).unwrap();
            let job = enqueue(
                &mut jobs,
                &[],
                &req.media_id,
                &req.content_sha256,
                req.configuration.clone(),
            )
            .unwrap();
            assert_eq!(
                Request::for_retry(&job).unwrap().configuration,
                req.configuration
            );
        }
        assert_eq!(jobs.len(), 4);
        req.configuration.audio_input.as_mut().unwrap().offset_ms = Some(i64::MIN);
        assert!(validate(&[req], &cat, &s).is_err());
    }

    #[test]
    fn rejects_unrelated_ambiguous_or_missing_audio_without_fallback() {
        let (f, mut cat, s, mut req) = setup();
        let original = req.configuration.audio_input.take();
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        req.configuration.audio_input = Some(Input {
            media_id: "other".into(),
            offset_ms: None,
            content_sha256: "c".repeat(64),
        });
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        req.configuration.audio_input = original;
        cat.media[2].relative_path = "SCENE.wav".into();
        pair_audio(&mut cat);
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        cat.media.pop();
        pair_audio(&mut cat);
        fs::remove_file(f.0.join("scene.wav")).unwrap();
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        req.configuration.transcript = false;
        req.configuration.visual_observations = true;
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        req.configuration.audio_input = None;
        validate(&[req], &cat, &s).unwrap();
    }

    #[test]
    fn refuses_stale_recordings_silent_streams_and_unsafe_paths() {
        let (_f, mut cat, s, mut req) = setup();
        req.content_sha256 = "f".repeat(64);
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        req.content_sha256 = "a".repeat(64);
        cat.media[1].technical.has_audio = Some(false);
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        cat.media[1].technical.has_audio = None;
        validate(std::slice::from_ref(&req), &cat, &s).unwrap();
        cat.media[1].technical.size_bytes = 5;
        assert!(validate(std::slice::from_ref(&req), &cat, &s).is_err());
        cat.media[1].technical.size_bytes = 4;
        cat.media[1].relative_path = "../scene.wav".into();
        assert!(validate(&[req], &cat, &s).is_err());
    }
}
