//! Bounded, local PCM extraction for explicit review and the future speech worker.
use super::timing::Timeline;
use crate::{media_tool_command, ManagedChild};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) const CANCELLED: &str = "Audio check cancelled.";
pub(super) const WINDOW_MS: u64 = 30_000;
const PREVIEW_MS: u64 = 10_000;
const SAMPLE_RATE: u32 = 16000;
const BYTES_PER_MS: usize = 32;

pub(super) fn command(program: &str) -> Command {
    let mut cmd = media_tool_command(program);
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,wav,aiff,mp3,mpegts,avi,mxf",
    ])
    .args([
        "-probesize",
        "5242880",
        "-analyzeduration",
        "5000000",
        "-max_alloc",
        "67108864",
    ]);
    cmd
}

pub(super) fn bounded_output(
    cmd: &mut Command,
    tool: &str,
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let mut child = ManagedChild(
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| format!("Could not start {tool}. Check the media tools in Settings."))?,
    );
    let pipe = child
        .0
        .stdout
        .take()
        .ok_or("Audio tool output unavailable.")?;
    let reader = std::thread::spawn(move || {
        let mut bytes = vec![];
        pipe.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let start = Instant::now();
    let status = loop {
        if cancelled() {
            break Err(CANCELLED.to_string());
        }
        if start.elapsed() >= Duration::from_secs(15) {
            break Err(format!("{tool} timed out. Check the drive and try again."));
        }
        match child.0.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break Err(format!("Could not monitor {tool}.")),
        }
    };
    // Drop reaps a live child before we wait on its pipe.
    drop(child);
    let bytes = reader
        .join()
        .map_err(|_| format!("{tool} reader stopped."))?
        .map_err(|_| format!("Cannot read {tool} output."))?;
    if !status?.success() || bytes.len() > limit {
        return Err(format!(
            "{tool} could not read this file within the supported limits."
        ));
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Range {
    pub stream_index: u32,
    pub audio_ms: u64,
    pub recording_ms: u64,
    pub duration_ms: u64,
}

impl Range {
    // The cursor counts time from the start of the reviewed overlap.
    pub(super) fn new(t: Timeline, cursor: u64, limit: u64) -> Result<Self, String> {
        if !(1..=WINDOW_MS).contains(&limit) || cursor >= t.overlap_ms {
            return Err("Choose a position within the audio coverage.".into());
        }
        Ok(Self {
            stream_index: t.stream_index,
            audio_ms: t.audio_start_ms + cursor,
            recording_ms: t.recording_start_ms + cursor,
            duration_ms: (t.overlap_ms - cursor).min(limit),
        })
    }
}

// Only normalized audio and timing cross the worker boundary. No source paths.
pub(super) struct PcmWindow {
    pub range: Range,
    pub sample_rate: u32,
    bytes: Vec<u8>,
}
impl PcmWindow {
    pub(super) fn from_bytes(range: Range, bytes: Vec<u8>) -> Result<Self, String> {
        let expected = range.duration_ms as usize * BYTES_PER_MS;
        // FFprobe durations are rounded to milliseconds. Keep the actual sample
        // count at EOF, never stretch a short decode or invent missing samples.
        if bytes.is_empty()
            || bytes.len() % 2 != 0
            || bytes.len() > expected
            || expected - bytes.len() >= BYTES_PER_MS
        {
            return Err(
                "The decoded audio length differs from the checked range. Check timing again."
                    .into(),
            );
        }
        Ok(Self {
            range,
            sample_rate: SAMPLE_RATE,
            bytes,
        })
    }

    pub(super) fn samples(&self) -> impl ExactSizeIterator<Item = i16> + '_ {
        self.bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
    }

    pub(super) fn seconds(&self) -> f64 {
        self.samples().len() as f64 / self.sample_rate as f64
    }
}

fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

pub(super) fn decode(
    path: &Path,
    stream_delay_ms: u64,
    range: Range,
    cancelled: &dyn Fn() -> bool,
) -> Result<PcmWindow, String> {
    if !(1..=WINDOW_MS).contains(&range.duration_ms) {
        return Err("Invalid decode duration.".into());
    }
    let seek = range
        .audio_ms
        .checked_add(stream_delay_ms)
        .ok_or("Invalid audio time.")?;
    let bytes = bounded_output(
        command("ffmpeg")
            .args([
                "-nostdin",
                "-xerror",
                "-threads",
                "1",
                "-ss",
                &seconds(seek),
                "-i",
            ])
            .arg(path)
            .args([
                "-map",
                &format!("0:{}", range.stream_index),
                "-vn",
                "-sn",
                "-dn",
                "-t",
                &seconds(range.duration_ms),
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
                "-f",
                "s16le",
                "pipe:1",
            ]),
        "FFmpeg",
        range.duration_ms as usize * BYTES_PER_MS,
        cancelled,
    )?;
    PcmWindow::from_bytes(range, bytes)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SampleRequest {
    pub token: String,
    pub cursor_ms: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sample {
    recording_start_ms: u64,
    audio_start_ms: u64,
    sample_rate: u32,
    pcm: String,
}

pub(super) fn preview(
    path: &Path,
    timing: Timeline,
    delay: u64,
    request: &SampleRequest,
    token: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Sample, String> {
    if token.is_empty() || request.token != token {
        return Err("The audio or timing changed. Check audio timing again.".into());
    }
    let range = Range::new(timing, request.cursor_ms, PREVIEW_MS)?;
    let pcm = decode(path, delay, range, cancelled)?;
    Ok(Sample {
        recording_start_ms: pcm.range.recording_ms,
        audio_start_ms: pcm.range.audio_ms,
        sample_rate: pcm.sample_rate,
        pcm: STANDARD.encode(pcm.bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::timing::{analyse, probe, stream_delay};
    use std::fs;
    struct Files(std::path::PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn marker_ms(pcm: &PcmWindow) -> u64 {
        let first = pcm
            .samples()
            .position(|s| s.unsigned_abs() > 2000)
            .expect("missing marker");
        pcm.range.recording_ms + first as u64 * 1000 / pcm.sample_rate as u64
    }

    #[test]
    fn bounded_overlap_rejects_invalid_ranges_and_truncated_samples() {
        let timing = Timeline::new(3, 51000, 62000, -500).unwrap();
        let first = Range::new(timing, 0, WINDOW_MS).unwrap();
        let last = Range::new(timing, 30000, WINDOW_MS).unwrap();
        assert_eq!(first.audio_ms + first.duration_ms, last.audio_ms);
        assert_eq!(last.duration_ms, 21000);
        assert_eq!(last.recording_ms, 30000);
        assert!(Range::new(timing, 0, WINDOW_MS + 1).is_err());
        assert!(Range::new(timing, 51000, 10).is_err());
        assert!(Range::new(timing, u64::MAX, 10).is_err());
        let range = Range::new(timing, 50998, 100).unwrap();
        for size in [0, 2, 32, 63, 66] {
            assert!(PcmWindow::from_bytes(range, vec![0; size]).is_err())
        }
        assert!(PcmWindow::from_bytes(range, vec![0; 64]).is_ok());
    }

    #[test]
    fn stale_preview_and_cancelled_requests_stop_before_launch() {
        let t = Timeline::new(0, 1000, 1000, 0).unwrap();
        let wanted = SampleRequest {
            token: "old".into(),
            cursor_ms: 0,
        };
        let path = Path::new("absent.wav");
        assert!(preview(path, t, 0, &wanted, "new", &|| false)
            .unwrap_err()
            .contains("changed"));
        assert_eq!(
            preview(path, t, 0, &wanted, "old", &|| true).unwrap_err(),
            CANCELLED
        );
    }

    #[test]
    fn extracts_only_the_reviewed_track_and_places_markers_on_recording_time() {
        if crate::tool_version("ffmpeg").is_none() || crate::tool_version("ffprobe").is_none() {
            eprintln!("FFmpeg tools unavailable");
            return;
        }
        let files = Files(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.test-tmp")
                .join(format!("markers-{}", uuid::Uuid::new_v4())),
        );
        fs::create_dir_all(&files.0).unwrap();
        let video = files.0.join("marker.mp4");
        let external = files.0.join("marker.wav");
        let tone = r"aevalsrc=if(between(t\,1.25\,1.35)\,0.6*sin(2*PI*700*t)\,0):s=48000:d=3";
        let generate = |args: &[&str], path: &Path| {
            assert!(media_tool_command("ffmpeg")
                .args(["-v", "error", "-nostdin", "-n"])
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
                "color=c=blue:s=64x48:r=10:d=4",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=mono:d=4",
                "-itsoffset",
                "0.5",
                "-f",
                "lavfi",
                "-i",
                tone,
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-c:v",
                "mpeg4",
                "-c:a",
                "aac",
                "-disposition:a:0",
                "0",
                "-disposition:a:1",
                "default",
            ],
            &video,
        );
        generate(
            &[
                "-f",
                "lavfi",
                "-i",
                tone,
                "-c:a",
                "pcm_s16le",
                "-ar",
                "44100",
            ],
            &external,
        );
        let bytes = || [fs::read(&video).unwrap(), fs::read(&external).unwrap()];
        let original = bytes();
        let _locked = crate::open_protected_read(&video).unwrap();
        let recording = probe(&video, &|| false).unwrap();
        let wav = probe(&external, &|| false).unwrap();
        let embedded = analyse(&recording, None, true, None).unwrap().timeline;
        assert_eq!(embedded.stream_index, 2);
        let range = Range::new(embedded, 1000, 600).unwrap();
        let pcm = decode(&video, stream_delay(&recording).unwrap(), range, &|| false).unwrap();
        assert_eq!(pcm.samples().count(), 9600);
        assert!(marker_ms(&pcm).abs_diff(1750) <= 3);
        let before = decode(
            &video,
            stream_delay(&recording).unwrap(),
            Range::new(embedded, 0, 600).unwrap(),
            &|| false,
        )
        .unwrap();
        assert!(before.samples().all(|s| s.unsigned_abs() < 2000));
        for (offset, expected) in [(-500, 750), (750, 2000)] {
            let t = analyse(&recording, Some(&wav), true, Some(offset))
                .unwrap()
                .timeline;
            let range = Range::new(t, 500, 1000).unwrap();
            let pcm = decode(&external, stream_delay(&wav).unwrap(), range, &|| false).unwrap();
            assert!(marker_ms(&pcm).abs_diff(expected) <= 1);
            let sample = preview(
                &external,
                t,
                0,
                &SampleRequest {
                    token: "same".into(),
                    cursor_ms: t.overlap_ms - 100,
                },
                "same",
                &|| false,
            )
            .unwrap();
            assert_eq!(STANDARD.decode(sample.pcm).unwrap().len(), 3200);
        }
        let calls = std::cell::Cell::new(0);
        assert_eq!(
            decode(&video, 0, range, &|| {
                calls.set(calls.get() + 1);
                calls.get() > 1
            })
            .err()
            .as_deref(),
            Some(CANCELLED)
        );
        assert_eq!(bytes(), original);
        assert_eq!(fs::read_dir(&files.0).unwrap().count(), 2);
    }
}
