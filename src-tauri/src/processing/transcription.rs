//! Full worker scheduling contract. No decoder or inference implementation in Light.
#![allow(dead_code)]
use super::{inputs::Input, timing::Timeline, validate_job, ProcessingJob, TranscriptObservation};
use crate::{
    resource_governor::{Request, VolumeGovernor, VolumeNeed},
    DerivativeAdmission,
};

const WINDOW_MS: u64 = 30_000;

#[derive(Debug, PartialEq)]
enum Outcome {
    Yield,
    Ready {
        next_ms: u64,
        transcript: Vec<TranscriptObservation>,
    },
}

struct Window<'a> {
    audio: &'a Input,
    stream_index: u32,
    start_ms: u64,
    end_ms: u64,
}

struct Scheduler<'a> {
    governor: &'a VolumeGovernor,
    decoder: &'a DerivativeAdmission,
    source_volume: &'a str,
    cache_volume: &'a str,
}

impl Scheduler<'_> {
    // Re-enter admission for each window. The host supplies a cheap cancellation
    // flag and validates the source snapshot before and after each worker call.
    fn step(
        &self,
        job: &ProcessingJob,
        start_ms: u64,
        timing: Timeline,
        cancelled: impl Fn() -> bool,
        check_input: impl Fn(&Input) -> Result<(), String>,
        work: impl FnOnce(Window<'_>, &dyn Fn() -> bool) -> Result<Vec<TranscriptObservation>, String>,
    ) -> Result<Outcome, String> {
        validate_job(job)?;
        let audio = job
            .configuration
            .as_ref()
            .and_then(|cfg| cfg.audio_input.as_ref())
            .ok_or("Choose transcript audio before dispatch.")?;
        if !matches!(job.state.as_str(), "queued" | "running")
            || start_ms >= timing.overlap_ms
            || audio.offset_ms.is_some_and(|ms| ms != timing.offset_ms)
            || self.source_volume.trim().is_empty()
            || self.cache_volume.trim().is_empty()
        {
            return Err("Invalid worker state, time range or storage identity.".into());
        }
        let end_ms = start_ms.saturating_add(WINDOW_MS).min(timing.overlap_ms);
        let _volume = self.governor.acquire(
            Request::new(
                "Local transcription",
                7,
                true,
                vec![
                    VolumeNeed::read(self.source_volume),
                    VolumeNeed::write(self.cache_volume),
                ],
            ),
            &cancelled,
        )?;
        let Some(_decode) = self.decoder.try_background() else {
            return Ok(Outcome::Yield);
        };
        let stopped = || {
            let state = self.governor.snapshot();
            cancelled() || state.shutdown || state.background_paused
        };
        if stopped() {
            return Ok(Outcome::Yield);
        }
        check_input(audio)?;
        if stopped() {
            return Ok(Outcome::Yield);
        }
        let mut transcript = work(
            Window {
                audio,
                stream_index: timing.stream_index,
                start_ms: timing.audio_start_ms + start_ms,
                end_ms: timing.audio_start_ms + end_ms,
            },
            &stopped,
        )?;
        if stopped() {
            return Ok(Outcome::Yield);
        }
        check_input(audio)?;
        // Worker times are relative to the current window, in seconds.
        let length = (end_ms - start_ms) as f64 / 1000.;
        let offset = (timing.recording_start_ms + start_ms) as f64 / 1000.;
        let mut previous = 0.;
        for segment in &mut transcript {
            if !segment.valid() || segment.start_seconds < previous || segment.end_seconds > length
            {
                return Err("Invalid transcript window.".into());
            }
            previous = segment.start_seconds;
            segment.start_seconds += offset;
            segment.end_seconds += offset;
        }
        if stopped() {
            return Ok(Outcome::Yield);
        }
        Ok(Outcome::Ready {
            next_ms: end_ms,
            transcript,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{processing::enqueue, resource_governor::Profile};
    use std::{
        cell::Cell,
        sync::Arc,
        time::{Duration, Instant},
    };
    fn aligned(duration: u64) -> Timeline {
        Timeline::new(0, duration, duration, 0).unwrap()
    }
    fn job() -> ProcessingJob {
        enqueue(&mut vec![],&[],"clip",&"a".repeat(64),serde_json::from_value(serde_json::json!({
            "schemaVersion":1,"execution":"local-only","transcript":true,"visualObservations":false,
            "audioInput":{"mediaId":"wav","contentSha256":"b".repeat(64)}
        })).unwrap()).unwrap()
    }
    fn segment() -> TranscriptObservation {
        TranscriptObservation {
            start_seconds: 0.2,
            end_seconds: 0.6,
            text: "Test".into(),
            speaker: None,
            confidence: Some(1.),
        }
    }
    fn scheduler<'a>(
        governor: &'a VolumeGovernor,
        decoder: &'a DerivativeAdmission,
    ) -> Scheduler<'a> {
        governor.configure(Profile::Performance, false, false, false);
        Scheduler {
            governor,
            decoder,
            source_volume: "media",
            cache_volume: "cache",
        }
    }

    #[test]
    fn bounds_windows_maps_timecodes_and_releases_both_volumes() {
        let g = VolumeGovernor::default();
        let d = DerivativeAdmission::default();
        let s = scheduler(&g, &d);
        let calls = Cell::new(0);
        let outcome = s
            .step(
                &job(),
                30_000,
                aligned(91_000),
                || false,
                |input| {
                    assert_eq!(input.media_id, "wav");
                    calls.set(calls.get() + 1);
                    Ok(())
                },
                |window, _| {
                    assert_eq!(window.audio.media_id, "wav");
                    assert_eq!((window.start_ms, window.end_ms), (30_000, 60_000));
                    let state = g.snapshot();
                    assert_eq!(state.active_background_workers, 1);
                    assert!(state
                        .volumes
                        .iter()
                        .any(|v| v.volume_id == "media" && v.active_readers == 1));
                    assert!(state
                        .volumes
                        .iter()
                        .any(|v| v.volume_id == "cache" && v.active_writers == 1));
                    assert!(d.try_background().is_none());
                    Ok(vec![segment()])
                },
            )
            .unwrap();
        let Outcome::Ready {
            next_ms,
            transcript,
        } = outcome
        else {
            panic!()
        };
        assert_eq!(next_ms, 60_000);
        assert_eq!(transcript[0].start_seconds, 30.2);
        assert_eq!(calls.get(), 2);
        assert_eq!(g.snapshot().active_background_workers, 0);
        assert!(d.try_background().is_some());
    }

    #[test]
    fn maps_early_and_late_audio_to_recording_seconds_and_trims_at_the_end() {
        let g = VolumeGovernor::default();
        let d = DerivativeAdmission::default();
        let s = scheduler(&g, &d);
        for (offset, expected_audio, expected_recording, span) in
            [(-500, 500, 0.2, 2000), (500, 0, 0.7, 1500)]
        {
            let timing = Timeline::new(2, 2000, 3000, offset).unwrap();
            let outcome = s
                .step(
                    &job(),
                    0,
                    timing,
                    || false,
                    |_| Ok(()),
                    |window, _| {
                        assert_eq!(window.stream_index, 2);
                        assert_eq!(
                            (window.start_ms, window.end_ms),
                            (expected_audio, expected_audio + span)
                        );
                        Ok(vec![segment()])
                    },
                )
                .unwrap();
            let Outcome::Ready {
                next_ms,
                transcript,
            } = outcome
            else {
                panic!()
            };
            assert_eq!(next_ms, span);
            assert!((transcript[0].start_seconds - expected_recording).abs() < 0.0001);
        }
    }

    #[test]
    fn yields_to_playback_and_discards_cancelled_or_paused_output() {
        let g = VolumeGovernor::default();
        let d = DerivativeAdmission::default();
        let s = scheduler(&g, &d);
        let foreground = d.acquire(0);
        assert_eq!(
            s.step(
                &job(),
                0,
                aligned(1000),
                || false,
                |_| Ok(()),
                |_, _| panic!()
            )
            .unwrap(),
            Outcome::Yield
        );
        drop(foreground);
        for pause in [false, true] {
            let stop = Cell::new(false);
            assert_eq!(
                s.step(
                    &job(),
                    0,
                    aligned(1000),
                    || stop.get(),
                    |_| Ok(()),
                    |_, cancel| {
                        if pause {
                            g.configure(Profile::Balanced, false, true, false)
                        } else {
                            stop.set(true)
                        }
                        assert!(cancel());
                        Ok(vec![segment()])
                    }
                )
                .unwrap(),
                Outcome::Yield
            );
            assert_eq!(g.snapshot().active_background_workers, 0);
        }
    }

    #[test]
    fn rejects_changed_inputs_and_invalid_last_window() {
        let g = VolumeGovernor::default();
        let d = DerivativeAdmission::default();
        let s = scheduler(&g, &d);
        let changed = Cell::new(false);
        assert!(s
            .step(
                &job(),
                0,
                aligned(1000),
                || false,
                |_| if changed.get() {
                    Err("changed".into())
                } else {
                    Ok(())
                },
                |_, _| {
                    changed.set(true);
                    Ok(vec![segment()])
                }
            )
            .is_err());
        assert!(s
            .step(
                &job(),
                30_000,
                aligned(30_500),
                || false,
                |_| Ok(()),
                |w, _| {
                    assert_eq!(w.end_ms, 30_500);
                    Ok(vec![segment()])
                }
            )
            .is_err());
        assert_eq!(g.snapshot().active_background_workers, 0);
        assert!(d.try_background().is_some());
    }

    #[test]
    fn waiting_on_background_pause_supports_cancellation_and_shutdown() {
        use std::sync::atomic::{AtomicBool, Ordering};
        for shutdown in [true, false] {
            let g = Arc::new(VolumeGovernor::default());
            g.configure(Profile::Balanced, false, true, false);
            let stop = Arc::new(AtomicBool::new(false));
            let (other, flag) = (g.clone(), stop.clone());
            let worker = std::thread::spawn(move || {
                Scheduler {
                    governor: &other,
                    decoder: &DerivativeAdmission::default(),
                    source_volume: "source",
                    cache_volume: "cache",
                }
                .step(
                    &job(),
                    0,
                    aligned(1000),
                    || flag.load(Ordering::Relaxed),
                    |_| Ok(()),
                    |_, _| panic!(),
                )
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            while g.snapshot().queued_workers == 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(g.snapshot().waiting[0].priority, 7);
            if shutdown {
                g.shutdown()
            } else {
                stop.store(true, Ordering::Relaxed)
            }
            assert!(worker.join().unwrap().is_err());
            assert_eq!(g.snapshot().queued_workers, 0);
        }
    }
}
