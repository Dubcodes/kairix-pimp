//! Read-only stream inspection. Container timestamps are comparable only within one file.
use super::{audio, inputs};
#[cfg(test)]
use crate::media_tool_command;
use crate::{
    begin_critical_operation, catalogue, catalogue_dir, desktop_io, fs_safe, load_settings_file,
    media_kind, open_protected_read,
    premiere_index::source_snapshot,
    relocation_settings_unchanged,
    resource_governor::{self, VolumeNeed},
    volume_resource_id, NativeState,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Manager, State};

use audio::CANCELLED;

#[derive(Deserialize, Default)]
struct Disposition {
    #[serde(default)]
    default: u8,
    #[serde(default)]
    attached_pic: u8,
}
#[derive(Deserialize)]
struct Stream {
    index: u32,
    codec_type: String,
    codec_name: Option<String>,
    duration: Option<String>,
    start_time: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u32>,
    #[serde(default)]
    disposition: Disposition,
}
#[derive(Deserialize)]
struct Format {
    start_time: Option<String>,
}
#[derive(Deserialize)]
pub(super) struct Probe {
    format: Option<Format>,
    streams: Vec<Stream>,
}

impl Probe {
    fn select(&self, kind: &str) -> Result<&Stream, String> {
        let mut candidates = self
            .streams
            .iter()
            .filter(|s| s.codec_type == kind && s.disposition.attached_pic == 0);
        let first = candidates
            .next()
            .ok_or_else(|| format!("No {kind} stream found."))?;
        if candidates.next().is_none() {
            return Ok(first);
        }
        let mut defaults = self.streams.iter().filter(|s| {
            s.codec_type == kind && s.disposition.attached_pic == 0 && s.disposition.default == 1
        });
        match (defaults.next(), defaults.next()) {
            (Some(s), None) => Ok(s),
            _ => Err(format!(
                "Multiple {kind} streams with no unique default. Choose another source."
            )),
        }
    }
}

fn millis(value: Option<&str>) -> Result<i64, String> {
    let seconds = value
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && s.abs() <= 1e9)
        .ok_or("Stream timing is missing or invalid.")?;
    Ok((seconds * 1000.).round() as i64)
}
fn length(s: &Stream) -> Result<u64, String> {
    let ms = millis(s.duration.as_deref())?;
    if ms <= 0 {
        return Err("Stream duration must be positive.".into());
    }
    Ok(ms as u64)
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Timeline {
    pub stream_index: u32,
    pub recording_ms: u64,
    pub audio_ms: u64,
    pub offset_ms: i64,
    pub recording_start_ms: u64,
    pub audio_start_ms: u64,
    pub overlap_ms: u64,
}
impl Timeline {
    pub(super) fn new(
        stream_index: u32,
        recording_ms: u64,
        audio_ms: u64,
        offset_ms: i64,
    ) -> Result<Self, String> {
        let recording_start_ms = offset_ms.max(0) as u64;
        let audio_start_ms = offset_ms.min(0).unsigned_abs();
        let overlap_ms = recording_ms
            .saturating_sub(recording_start_ms)
            .min(audio_ms.saturating_sub(audio_start_ms));
        if overlap_ms == 0 {
            return Err(
                "Audio and recording do not overlap. Check the offset or choose another source."
                    .into(),
            );
        }
        Ok(Self {
            stream_index,
            recording_ms,
            audio_ms,
            offset_ms,
            recording_start_ms,
            audio_start_ms,
            overlap_ms,
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub(super) timeline: Timeline,
    codec: String,
    channels: u32,
    sample_rate: u32,
    basis: &'static str,
    token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sample: Option<audio::Sample>,
}

pub(super) fn analyse(
    recording: &Probe,
    wav: Option<&Probe>,
    is_video: bool,
    manual: Option<i64>,
) -> Result<Report, String> {
    let audio = wav.unwrap_or(recording).select("audio")?;
    let main = if is_video {
        recording.select("video")?
    } else {
        audio
    };
    let (offset, basis) = if wav.is_some() {
        match manual {
            Some(ms) => (ms, "manual"),
            None => (0, "assumed"),
        }
    } else if is_video {
        (
            millis(audio.start_time.as_deref())? - millis(main.start_time.as_deref())?,
            "embedded",
        )
    } else {
        (0, "audio")
    };
    Ok(Report {
        token: String::new(),
        sample: None,
        timeline: Timeline::new(audio.index, length(main)?, length(audio)?, offset)?,
        basis,
        codec: audio
            .codec_name
            .clone()
            .filter(|s| !s.trim().is_empty() && s != "unknown")
            .ok_or("Unknown audio codec.")?,
        channels: audio
            .channels
            .filter(|n| *n > 0)
            .ok_or("Unknown channel count.")?,
        sample_rate: audio
            .sample_rate
            .as_ref()
            .and_then(|s| s.parse().ok())
            .filter(|n| *n > 0)
            .ok_or("Unknown audio sample rate.")?,
    })
}

pub(super) fn probe(path: &Path, cancelled: &dyn Fn() -> bool) -> Result<Probe, String> {
    const ENTRIES: &str = concat!(
        "stream=index,codec_type,codec_name,channels,sample_rate,start_time,duration:",
        "stream_disposition=default,attached_pic:format=start_time"
    );
    let output = audio::bounded_output(
        audio::command("ffprobe")
            .args(["-show_entries", ENTRIES, "-of", "json", "-i"])
            .arg(path),
        "FFprobe",
        256 * 1024,
        cancelled,
    )?;
    serde_json::from_slice(&output)
        .map_err(|_| "FFprobe returned incomplete stream information.".into())
}

// FFmpeg input seeks are relative to the container start. The overlap is
// relative to the selected audio stream, which may begin substantially later.
pub(super) fn stream_delay(probe: &Probe) -> Result<u64, String> {
    let stream = probe.select("audio")?;
    let start = stream.start_time.as_deref();
    let origin = probe.format.as_ref().and_then(|f| f.start_time.as_deref());
    if start.is_none() && origin.is_none() && probe.streams.len() == 1 {
        return Ok(0);
    }
    let delta = millis(start)? - millis(origin)?;
    u64::try_from(delta).map_err(|_| "Audio starts before the container timeline.".into())
}

struct Source {
    path: PathBuf,
    file: File,
    snapshot: String,
    relative: String,
    volume: String,
}
impl Source {
    fn open(master: &Path, item: &catalogue::MediaItem) -> Result<Self, String> {
        let path = fs_safe::resolve_existing(master, &item.relative_path)?;
        let file = open_protected_read(&path)?;
        if file
            .metadata()
            .map_err(|_| "Cannot inspect recording.")?
            .len()
            != item.technical.size_bytes
        {
            return Err("Recording size changed. Refresh the Library.".into());
        }
        let snapshot = source_snapshot(&file)?;
        let volume = volume_resource_id(&path)?;
        Ok(Self {
            path,
            file,
            snapshot,
            relative: item.relative_path.clone(),
            volume,
        })
    }
    fn recheck(&self, master: &Path) -> Result<(), String> {
        let path = fs_safe::resolve_existing(master, &self.relative)?;
        if path != self.path
            || self.volume != volume_resource_id(&path)?
            || source_snapshot(&self.file)? != self.snapshot
            || source_snapshot(&open_protected_read(&path)?)? != self.snapshot
        {
            return Err("The recording or audio file changed. Check again.".into());
        }
        Ok(())
    }
}

fn inspect(
    app: &AppHandle,
    state: &NativeState,
    request: inputs::Request,
    sample: Option<audio::SampleRequest>,
    cancelled: impl Fn() -> bool,
) -> Result<Report, String> {
    let _gate = begin_critical_operation(&state.operations, "audio timing check")?;
    let settings = load_settings_file(app)?;
    let root = catalogue_dir(&settings)?;
    let signature = catalogue::event_signature(&root)?;
    let catalogue = catalogue::load(&root)?;
    inputs::validate(std::slice::from_ref(&request), &catalogue, &settings)?;
    let input = request
        .configuration
        .audio_input
        .as_ref()
        .ok_or("Choose a transcript source.")?;
    let master = Path::new(&settings.master_bin_path);
    let open = |id: &str| {
        Source::open(
            master,
            catalogue
                .media
                .iter()
                .find(|m| m.id == id)
                .ok_or("Recording missing.")?,
        )
    };
    let source = open(&request.media_id)?;
    let wav = (input.media_id != request.media_id)
        .then(|| open(&input.media_id))
        .transpose()?;
    let sources = std::iter::once(&source).chain(wav.iter());
    let needs = sources
        .clone()
        .map(|s| VolumeNeed::read(s.volume.clone()))
        .collect();
    let permit = state.volume_governor.acquire(
        resource_governor::Request::new(
            "Inspect audio timing",
            resource_governor::PRIORITY_EXPLICIT_SCAN,
            false,
            needs,
        ),
        &cancelled,
    )?;
    let decoder = state
        .derivative_admission
        .try_background()
        .ok_or("Media tools are busy. Try again after playback or preview preparation.")?;
    for s in sources.clone() {
        s.recheck(master)?;
    }
    let recording = probe(&source.path, &cancelled)?;
    let paired = wav
        .as_ref()
        .map(|s| probe(&s.path, &cancelled))
        .transpose()?;
    let mut report = analyse(
        &recording,
        paired.as_ref(),
        media_kind(&source.path) == "video",
        input.offset_ms,
    )?;
    let selected = wav.as_ref().unwrap_or(&source);
    let audio_probe = paired.as_ref().unwrap_or(&recording);
    let binding = serde_json::to_vec(&(
        &settings.device_id,
        master,
        &request.media_id,
        &request.content_sha256,
        input,
        &source.snapshot,
        &selected.snapshot,
        &source.relative,
        &selected.relative,
        &report,
        audio_probe
            .format
            .as_ref()
            .and_then(|f| f.start_time.as_ref()),
        &audio_probe.select("audio")?.start_time,
    ))
    .map_err(|e| e.to_string())?;
    report.token = format!("{:x}", Sha256::digest(binding));
    if let Some(wanted) = sample {
        report.sample = Some(audio::preview(
            &selected.path,
            report.timeline,
            stream_delay(audio_probe)?,
            &wanted,
            &report.token,
            &cancelled,
        )?);
    }
    drop(decoder);
    for s in sources {
        s.recheck(master)?;
    }
    drop(permit);
    if !relocation_settings_unchanged(&settings, &load_settings_file(app)?)
        || signature != catalogue::event_signature(&root)?
    {
        return Err("Library changed. Check audio timing again.".into());
    }
    Ok(report)
}

#[tauri::command]
pub(crate) async fn check_audio_timing(
    app: AppHandle,
    request: inputs::Request,
    operation_id: String,
    sample: Option<audio::SampleRequest>,
) -> Result<Report, String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let state = app.state::<NativeState>();
        let mut active = state.audio_timing.lock().unwrap();
        if active.is_some() {
            return Err("Another audio check is in progress.".into());
        }
        *active = Some((operation_id, cancelled.clone()));
    }
    let worker = app.clone();
    let result = desktop_io(move || {
        inspect(
            &worker,
            &worker.state::<NativeState>(),
            request,
            sample,
            || cancelled.load(Ordering::Acquire),
        )
    })
    .await;
    let state = app.state::<NativeState>();
    if state
        .audio_timing
        .lock()
        .unwrap()
        .take()
        .is_some_and(|(_, flag)| flag.load(Ordering::Acquire))
    {
        return Err(CANCELLED.into());
    }
    result
}

#[tauri::command]
pub(crate) fn cancel_audio_timing(state: State<'_, NativeState>, operation_id: String) {
    if let Some((id, flag)) = state.audio_timing.lock().unwrap().as_ref() {
        if id == &operation_id {
            flag.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn streams() -> Probe {
        serde_json::from_value(json!({"streams":[
            {"index":0,"codec_type":"video","start_time":"2.000","duration":"10"},
            {"index":1,"codec_type":"audio","start_time":"1.250","duration":"8.5","codec_name":"aac","channels":2,"sample_rate":"48000"}
        ]})).unwrap()
    }

    #[test]
    fn embedded_starts_early_and_ends_short() {
        let report = analyse(&streams(), None, true, None).unwrap();
        assert_eq!(
            report.timeline,
            Timeline::new(1, 10_000, 8500, -750).unwrap()
        );
        assert_eq!(report.timeline.audio_start_ms, 750);
        assert_eq!(report.timeline.overlap_ms, 7750);
        assert_eq!(report.basis, "embedded");
    }

    #[test]
    fn external_clocks_are_independent_and_offsets_must_overlap() {
        let mut wav = streams();
        wav.streams[1].start_time = None;
        let estimate = analyse(&streams(), Some(&wav), true, None).unwrap();
        assert_eq!(estimate.basis, "assumed");
        assert_eq!(estimate.timeline.offset_ms, 0);
        let late = analyse(&streams(), Some(&wav), true, Some(3000)).unwrap();
        assert_eq!(late.basis, "manual");
        assert_eq!(late.timeline.recording_start_ms, 3000);
        assert_eq!(late.timeline.overlap_ms, 7000);
        for offset in [10_000, -8500] {
            assert!(analyse(&streams(), Some(&wav), true, Some(offset)).is_err());
        }
    }

    #[test]
    fn rejects_missing_or_ambiguous_streams_and_invalid_timing() {
        let mut p = streams();
        let mut extra = streams().streams.pop().unwrap();
        extra.index = 2;
        p.streams.push(extra);
        assert!(analyse(&p, None, true, None).is_err());
        p.streams[2].disposition.default = 1;
        assert_eq!(
            analyse(&p, None, true, None).unwrap().timeline.stream_index,
            2
        );
        p.streams[1].disposition.default = 1;
        assert!(analyse(&p, None, true, None).is_err());
        p.streams.pop();
        p.streams[1].sample_rate = Some("0".into());
        assert!(analyse(&p, None, true, None).is_err());
        for value in ["NaN", "inf", "-1", "0", "N/A"] {
            let mut q = streams();
            q.streams[1].duration = Some(value.into());
            assert!(analyse(&q, None, true, None).is_err());
        }
        p.streams.pop();
        assert!(analyse(&p, None, true, None).is_err());
        let mut q = streams();
        q.streams[0].disposition.attached_pic = 1;
        assert!(analyse(&q, None, true, None).is_err());
    }

    #[test]
    fn actual_ffprobe_reads_delayed_mp4_and_separate_wav_without_writing_sources() {
        if crate::tool_version("ffmpeg").is_none() || crate::tool_version("ffprobe").is_none() {
            eprintln!("FFmpeg tools unavailable");
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../.test-tmp")
            .join(format!("timing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let video = root.join("recording.mp4");
        let wav = root.join("recording.wav");
        let generate = |args: &[&str], path: &Path| {
            assert!(media_tool_command("ffmpeg")
                .args(["-nostdin", "-v", "error", "-n"])
                .args(args)
                .arg(path)
                .status()
                .unwrap()
                .success());
        };
        generate(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=64x48:r=10:d=3",
                "-itsoffset",
                "0.5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=300:duration=1:sample_rate=48000",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-c:v",
                "mpeg4",
                "-c:a",
                "aac",
            ],
            &video,
        );
        generate(
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2:sample_rate=44100",
                "-c:a",
                "pcm_s16le",
            ],
            &wav,
        );
        let bytes = || [std::fs::read(&video).unwrap(), std::fs::read(&wav).unwrap()];
        let original = bytes();
        {
            let item:catalogue::MediaItem=serde_json::from_value(json!({
                "id":"r","originalFilename":"recording.mp4","relativePath":"recording.mp4","fileType":"mp4",
                "sha256":"a".repeat(64),"captureDateProvenance":"unknown","ingestDate":"2026-01-01","technical":{"sizeBytes":original[0].len()}
            })).unwrap();
            let source = Source::open(&root, &item).unwrap();
            let recording = probe(&source.path, &|| false).unwrap();
            source.recheck(&root).unwrap();
            let audio = probe(&wav, &|| false).unwrap();
            let embedded = analyse(&recording, None, true, None).unwrap();
            assert!((450..=510).contains(&embedded.timeline.offset_ms));
            assert_eq!(embedded.sample_rate, 48000);
            let paired = analyse(&recording, Some(&audio), true, Some(1250)).unwrap();
            assert_eq!(paired.timeline, Timeline::new(0, 3000, 2000, 1250).unwrap());
            assert_eq!(paired.timeline.overlap_ms, 1750);
            assert_eq!(paired.sample_rate, 44100);
            assert_eq!(
                analyse(&audio, None, false, None)
                    .unwrap()
                    .timeline
                    .overlap_ms,
                2000
            );
            let count = std::cell::Cell::new(0);
            let result = probe(&video, &|| {
                count.set(count.get() + 1);
                count.get() > 1
            });
            assert_eq!(result.err().as_deref(), Some(CANCELLED));
            assert_eq!(original, bytes());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
