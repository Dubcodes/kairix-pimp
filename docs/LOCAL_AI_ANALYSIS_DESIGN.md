# Local AI media analysis design

## Status and edition boundary

The schema, persistent queue, reuse boundary, portable preservation and read-only review workspace are implemented as the 0.6 Light-safe foundation. No inference runtime, model or analysis worker ships in PIMP Light. Analysis is opt-in, offline and device-local; ingest, verification, browsing and manual metadata remain usable when the worker is absent, paused or failed. Generated evidence never changes original media or silently replaces manual metadata.

The implemented schema-1 result binds a stable result/media ID to the media content SHA-256 and a canonical processing-configuration SHA-256. It records RFC 3339 start/completion timestamps, pipeline/model/runtime provenance, timestamped transcript segments, timestamped visual observations, a summary and forward-compatible extensions. Unsupported schemas and invalid hashes, timestamps, confidence values or observation ranges are rejected. A result ID is immutable: an identical repeat is idempotent and different evidence with the same ID conflicts.

## Bounded pipeline

1. A persistent device-local job records the stable media ID, relative path, expected SHA-256, worker/model versions and resource policy.
2. FFprobe reads duration, streams and time bases. A bounded scene detector selects scene boundaries plus configurable periodic samples; long recordings are not decoded into an unbounded frame collection.
3. A local speech worker produces timestamped transcript segments. `whisper.cpp` is the initial packaging candidate, subject to current license, model-license and representative Windows benchmark review.
4. A small local vision-language worker captions representative frames or short scene groups. Model selection remains open until licensing, quantization, VRAM/RAM use and accuracy on production footage are measured.
5. A lightweight audio-event worker may add non-speech observations such as machinery, applause or alarms. These are probabilistic labels, not facts.
6. A small quantized local language model combines compact observations into a summary. It receives timestamps, captions, transcript segments and audio labels—not raw video frames.
7. Results are written atomically as versioned, rebuildable analysis records. Jobs are resumable at stage boundaries and yield to ingest, verification and interactive previews.

Scene sampling should include the first and last usable frames, scene-change representatives and a conservative periodic fallback. Sampling density is configurable and capped by both frames per hour and total decoded pixels. Significant long-duration changes therefore remain observable without treating every frame as model input.

## Structured evidence contract

```json
{
  "schemaVersion": 1,
  "mediaId": "stable-catalogue-id",
  "mediaSha256": "hex",
  "createdAt": "2026-10-30T00:00:00Z",
  "pipeline": {
    "workerVersion": "future-full-worker-version",
    "transcriptionModel": { "id": "model-id", "revision": "hash" },
    "visionModel": { "id": "model-id", "revision": "hash" },
    "audioModel": { "id": "model-id", "revision": "hash" },
    "summaryModel": { "id": "model-id", "revision": "hash" }
  },
  "durationSeconds": 1234.5,
  "observations": [
    {
      "id": "observation-id",
      "kind": "transcript|visual|audio-event|scene-boundary",
      "startSeconds": 42.1,
      "endSeconds": 48.7,
      "text": "A person appears to use a cutting power tool.",
      "labels": ["person", "power tool"],
      "confidence": 0.63,
      "uncertainty": "The tool may be a jigsaw; the frame is partially occluded.",
      "source": {
        "sampleTimestampSeconds": 42.1,
        "derivativeIdentity": "content-and-transform-hash",
        "modelId": "model-id",
        "revision": "hash"
      }
    }
  ],
  "summary": {
    "text": "A long recording of workshop activity involving a person and a possible jigsaw.",
    "generatedFromObservationIds": ["observation-id"],
    "modelId": "summary-model-id",
    "revision": "hash"
  }
}
```

Observations are immutable evidence for one pipeline run. Summaries are separate projections and may be regenerated without decoding or transcribing the media again. Search indexes transcript text, visual/audio observations and summaries while retaining media ID plus start/end timecodes for direct playback navigation. Confidence is numeric but never displayed as certainty; ambiguous object/tool names retain explicit uncertainty text.

## Scheduling, storage and safety

- Jobs use the existing device-local persistent-job pattern with queued, running, paused, interrupted, failed and completed states.
- The implemented device-local volume governor and global FFmpeg gate are the required lower scheduling boundary. Future Full workers use the lowest optional-analysis priority, acquire media/cache volume permits and yield at stage/sample boundaries; CPU-thread, RAM and VRAM budgets still require measured worker integration. Interactive ingest, verification and foreground preview work remains higher priority.
- Intermediate sampled frames and model caches are device-local, capacity-limited and rebuildable. Portable results contain relative media identity and model provenance, never absolute paths.
- Before and after each decode stage, the worker verifies the expected media identity/snapshot. A changed or unavailable file pauses for review.
- Cancellation occurs at bounded stage/sample boundaries. Completed transcript or observation shards remain reusable after restart.
- Light may read compatible result JSON but never imports AI runtimes or model dependencies.

## Phased recommendation

1. Define schema validation, persistent jobs, resource governance and timecode search using synthetic result fixtures.
2. Add transcription only, package and benchmark a small quantized model on representative Windows CPU/GPU hardware.
3. Add scene sampling and one licensed small vision model; measure coverage and false certainty before enabling summaries.
4. Add optional non-speech audio events and summary regeneration.
5. Run installed, long-recording, interruption, upgrade and model-migration acceptance before calling Full operational.

Phase 1 is implemented. Jobs are device-local and persist queued, paused, interrupted, failed, cancelled and completed terminal evidence. Restart converts an in-flight job to explicit retryable interruption. Content plus configuration identity reuses a compatible registered result. The future worker entry point must hold the existing governor's background maintenance permit for its entire operation, so ingest, verification, playback and interactive preview admission remain higher priority. The Processing workspace can search compatible synthetic transcript/visual evidence and open the Clip Viewer at its timestamp. Portable project extension `kairix.analysis.v1` merges relevant immutable results without discarding compatible prior evidence; project backup already includes that metadata. No model acquisition, decoding, inference, external API request or automatic metadata mutation is implemented.

Indicative—not measured—resource targets are a 1–3 GB quantized model footprint per enabled worker, 4–8 GB available system RAM for CPU inference, optional 4–8 GB VRAM for accelerated vision, and a default of one decode/inference job at a time. Actual models, sampling intervals, throughput and minimum hardware must be chosen from repository-recorded benchmarks and license review, not these estimates.

## Future optional external multimodal experiment

After the local evidence pipeline is reliable, PIMP Full may run one explicitly authorized external experiment for one user-selected tagged project, initially against the documented Google Gemini API. This is not implemented in Light or in the 0.4 milestone. No API key, paid request or external inference runtime is acquired here.

The provider-independent request bundle will contain only selected reusable evidence: stable media/logical-recording identities, recording durations and technical metadata, paired-audio relationships, timestamped transcript segments, labelled thumbnails, actual recording-relative timestamps for scrub/scene frames, user-authored tags/project associations and local visual/audio observations. Raw full-resolution video is not required for the initial experiment. Frame numbers never substitute for measured source timestamps.

The experiment evaluates project understanding, narrative structure, important moments and timecodes, title/ordering suggestions, repeated information and missing narrative context. Source observations, generated descriptions and inferred summaries remain distinct records with provenance/model versions. A new summary request reuses unchanged transcripts and sampled frames instead of decoding or transcribing unchanged media again. Results are cached outside provider-specific formats so local processing and later providers can reuse the same evidence.

External transmission is off by default and requires a review showing the selected project and data fields. Credentials and refresh tokens belong in Windows credential storage, never manifests, synchronized metadata, command-line arguments, repository files or normal logs. Future integration must enforce request/cost budgets, bounded retries and explicit cancellation. Local browsing, ingest and evidence generation remain fully usable offline without an API key.

## Reusing returned results in Light

Processing can recover validated saved observations and their provenance from a registered project. Reconnect queued or interrupted jobs only when recording, content, configuration hash and any existing result reference agree. Preserve paused and cancelled intent. Light needs no model, external service or media decode to read these records. The queue stores the chosen input. A synthetic worker exercises scheduling and cancellation. On-demand FFprobe inspection identifies one eligible stream or a unique default and excludes attached pictures. The scheduler accepts the resulting overlap, passes a bounded mono PCM window to a synthetic worker and places observations relative to the recording. The Light preview uses the same range calculation and a real FFmpeg decoder. Synthetic markers check placement on the recording clock. Full still needs a host that revalidates inputs around each window and supervises an isolated worker, plus model licensing and measured resource budgets.
