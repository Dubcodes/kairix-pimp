# Resource-aware media processing

This design governs future external-drive inventory, verification and deep analysis. It does not authorize cleanup, archive mutation or automatic source deletion.

## Inspection levels

### Quick inventory

Quick inventory reads directory entries and file metadata: canonical relative path, filename, size, modification time, volume identity where available, and already-cached technical evidence. It does not open complete media content, calculate a new SHA-256, start FFmpeg/FFprobe merely to populate the listing, or treat metadata equality as content identity.

An unchanged quick observation may reuse prior verified evidence for display, but the UI must label the evidence age and strength. A path/size/time match is only a candidate match.

### Content verification

Content verification reads every byte and calculates SHA-256 only when verified ingest requires it, a possible duplicate must become a content-identity decision, the user explicitly requests integrity verification, or a safety-critical transition lacks current evidence. Verification records the volume and file snapshot before and after the read. Changed, disconnected, unreadable or throttled sources remain unresolved and retryable.

Verified evidence is not cleanup authorization. Source cleanup additionally requires the complete state machine in `SOURCE_CLEANUP_DESIGN.md`, exact review and explicit confirmation. Revalidation/removal acquires source write and destination read admission through the same stable-volume governor. Unchanged identity-bound evidence performs metadata/handle checks only; a changed destination snapshot records the exact targeted bytes read. Ordinary-package removal remains disabled pending installed disposable-media acceptance; the distinct compile-time acceptance package is limited to its generated isolated fixture manifest.

### Deep analysis

Deep analysis covers FFprobe, thumbnail/preview generation and future optional local AI. It is derivative, cancellable and lower priority than ingest, independent verification, playback and explicit foreground preview. Light never imports an AI runtime. Analysis failure cannot invalidate verified original media.

## Device-local resource policy

Each observed volume has device-local activity and performance evidence. The implemented volume governor prefers the Windows volume GUID, falls back conservatively where unavailable, atomically sorts/merges source and destination needs, and admits one full-content reader or writer per volume. This prevents deadlock and drive-letter reuse from silently sharing prior identity. It coordinates verified ingest copy/staging verification, explicit Library verification, project backup/restore verification, playback proxies, thumbnails, hover previews and enrichment. Separate logical volumes that may share one physical device remain conservatively disclosed because Windows does not always provide a reliable grouping relationship.

The existing derivative gate still permits one FFmpeg process globally and orders waiting work as foreground playback/custom frames, visible static thumbnails, interactive hover work, then background hover/enrichment. Resource profiles affect actual background admission across independent volumes: Quiet and active Balanced admit one background worker, active Performance admits two, and a safely eligible idle boost permits one additional worker. Gentle scanning adds admission spacing; pause holds automatic work at the next file/process boundary while explicit ingest, verification, playback and visible thumbnails remain available. Before starting work, the implemented governor considers:

- active ingest, restore, backup or integrity verification;
- explicit foreground playback/preview activity;
- whether another worker is reading the same volume;
- recent throughput, read latency and retry/error rate;
- user pause and profile/gentle admission spacing;
- supported Windows input-idle, CPU-load and available-memory evidence before idle expansion.

Explicit per-volume byte-rate caps, reserved temporary/cache space, GPU load and battery policy are not yet enforced. They remain visible limitations rather than settings that only appear to work.

Slow or failing volumes back off exponentially with a bounded delay after reported I/O failures. The worker never spins on a disconnected drive. It resumes only from durable evidence and revalidates volume/file identity. Sequential reads are preferred; concurrent full-file hashing of one identified volume is prohibited.

CPU and RAM readings are measurements only when supplied by a supported host API. Disk throughput is calculated from bytes actually read over elapsed monotonic time. Full-content hashing/copy verification reports known streamed bytes. FFmpeg does not expose source bytes read through the current integration, so thumbnails, hover previews and playback proxies report completed output bytes but do not add the source's logical file length to measured-read counters. PIMP must label heuristics as estimates and must not infer physical-device saturation from queue length alone.

## Scheduling priorities

1. Verified ingest copy/verification and explicit restore verification.
2. Foreground playback and user-requested preview/thumbnail work.
3. Visible and near-visible static thumbnails.
4. Explicit integrity checks.
5. Hover-preview preparation and enrichment.
6. Optional idle deep analysis.

Separate derivative lanes do not grant unlimited I/O. The global FFmpeg gate and volume permits are both required. Priority is applied only at safe admission boundaries; active copies, promotions and child processes are not preempted. Queue aging advances lower-priority work after bounded completed admissions. Cancellation while waiting removes the request, shutdown wakes waiters, and RAII release prevents abandoned volume ownership.

Approved ingest discovery enumerates paths, sizes and timestamps only. Library discovery can perform targeted relocation hashing as described below. Metadata similarity only selects candidates. Explicit Library verification performs SHA-256 under a volume permit. Ingest obtains its source SHA-256 during the same read that writes staging and rechecks the source snapshot and volume. Deep mode then independently hashes staged bytes; Fast mode performs only the flushed staged-length check and records zero destination reread bytes. Both resolve global duplicates before promotion, while only Deep or a later selective Deep pass can establish trusted destination-content evidence.

Background discovery retries only actively stabilizing metadata snapshots after 16 seconds. A failed scan retries after 30 seconds; an unchanged scan or one containing only stable candidates awaiting explicit verification or review backs off to two minutes. This cadence does not weaken the stability or full-content verification rules and remains a polling fallback until a native notification watcher exists.

Background discovery targets stable unknown files whose sizes match a confirmed missing catalogue identity. Every same-size candidate in the authorized search matters to SHA-256 uniqueness. The reads use maintenance-priority volume admission and report successfully hashed bytes. Unmatched candidates remain pending for explicit verification or registration. Relocation requires complete traversal and fails closed on ambiguous hashes, inaccessible paths, cancellation or continuity changes.

## Required evidence and acceptance

Automated synthetic tests cover per-volume serialization, independent volumes, reused drive-letter identities, atomic source/destination acquisition, foreground ordering, profile/idle transitions, cancellation, shutdown, bounded error backoff and measured byte counters. Installed acceptance must still use disposable fast and deliberately slow external media under concurrent ingest/playback, disconnect/reconnect and safe pause/resume. Record drive type, connection, corpus, elapsed time, throughput, process count, CPU/RAM and worker states. No production card or Master Bin deletion is part of this acceptance.

## Pending verification

Verify pending enumerates metadata and requests explicit scan admission only for stable files without matching local Deep or selective Deep evidence. It uses the existing 10,000-candidate ceiling for each of pending registered reads and unknown relocation candidates, retains handles through revalidation, and reports bytes hashed. Additional work remains pending. The action does not request catalogue-wide enrichment.

## Collection review

Inventory is bounded to 100,000 files and depth 64. Reject unmatched sizes before opening project media for content verification. Review at most 4,096 eligible candidates, report truncation and use explicit scan admission for new SHA-256 reads. Reuse matching stored evidence only with the corresponding portable and catalogue identity, hash and size plus the project path, file identity and modification snapshot. Recheck matched file snapshots and report successful new media bytes hashed separately from reuse.

## Explicit archive dependency check

Apply the existing inventory and 4,096 candidate limits. A fresh bounded main-file read and eligible media reads use explicit scan admission and cancellation. Report newly hashed media bytes separately from the main project read. Check at most 10,000 saved references and report incomplete coverage at the limit. Do not follow external references or fall back to original media. Access to the catalogue and configured folder metadata is still required.

## Restore tests

Acquire a recovery read permit for backup storage and a write permit for the destination. Recheck stored files, stream copies in 1 MiB chunks, verify staging and reread promoted files. Reuse final file identity evidence for link checks. Inspect at most eight eligible top-level projects in filename order, one at a time, with the existing per-project reference and parser limits. Report phase and file counts. Cancellation applies to the active test and preserves files already written.

## Recovery lookup and pending estimates

Compute pending bytes during existing snapshot enumeration. Report estimates separately from measured volume reads. The next scan re-evaluates stability and eligibility. Archive history and temporary storage lookup use already loaded records. External registration takes a recovery read permit. Published generation checks read the bounded manifest twice around file verification.

## Duplicate comparisons

Opening or filtering the review uses loaded metadata. Admit one comparison at a time, covering 2–64 selected copies. Read one file at a time with explicit-scan priority, checking cancellation during volume waits and between 1 MiB chunks. Count partial reads, throttle progress to about five updates per second plus file boundaries and hold the checked handles through final identity validation.

## Startup workload

Start automatic discovery, availability, enrichment and catalogue polling after recovery. Skip empty thumbnail batches. The Library initially mounts up to 60 cards and adds 60 near the scroll boundary. Direct location may mount through the required card. This limits initial work but does not evict previously mounted cards. Stage timings measure frontend waits before the first workspace render and exclude background tools and thumbnail completion.

## Reviewing returned analysis

Review one selected project on demand. Read bounded project metadata and catalogue and processing records on a native blocking worker. Recheck at confirmation. This operation does not queue media decoding, full verification or inference and adds no discovery or startup scan.

## Synthetic transcription scheduling

One step requests a source read and cache write together at optional priority 7 under the background profile. Yield if the shared decoder is active or has waiters. Release permits after each window of at most 30 seconds. The worker receives a stop callback. Recheck input identity around the call and discard interrupted output. The synthetic adapter checks window-relative segments and adds the window offset. This does not measure CPU, RAM, VRAM or real decode latency.

## On-demand audio timing

Allow one check at a time. Acquire explicit scan admission for all input volumes together. Yield to existing or waiting decoder work and show a retry message. Use a local-file protocol allowlist, restricted demuxers, a 5 MiB probe setting, five seconds of analysis duration, a 64 MiB single-allocation limit, up to 256 KiB of JSON and a 15-second process timeout per file. These settings do not measure actual file bytes read. Cancellation covers permit waits and active child processes. No derivative is saved.

## Audio samples

Reuse timing admission through the optional FFmpeg step. Limit the process to 15 seconds, request a single decoder thread and bound stdout to 32 bytes per millisecond of mono PCM. The ten-second preview is at most 320,000 bytes before base64 encoding. The synthetic worker contract allows at most 30 seconds per window. Input seeking and decoder preroll can read additional source bytes. Close Web Audio on stop, completion, selection changes and unmount.
