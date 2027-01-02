# Data model

Device settings include a local-only `folderDateDisplay` preference. It affects rendered labels for valid `YYYYMMDD` path-component prefixes only; authoritative folder/media relative paths and catalogue ordering are unchanged.

Saved Premiere index references retain independent evidence dimensions: parsed import/timeline evidence, stable `mediaId` association, current snapshot state and a derived local location class (`master-bin`, `project-local`, `external-shared`, `missing` or `unclassified`). The local index is disposable evidence, not authoritative project membership metadata.

## Authoritative layout

```text
Master Bin/
  YYYY-MM-DD/...
  .pimp/
    events/<device-id>.jsonl
    thumbnails/v1/<derivative-identity>.jpg # shared, regenerable static derivatives
    hover-previews/v1/<derivative-identity>/ # shared, regenerable scrub derivatives
    migration-v2.json
    catalogue.json                       # legacy, retained read-only
    catalogue.pre-events-v1.backup.json # migration recovery copy
Working Project/
  .pimp-project.json
  existing Premiere, music, graphics, image and asset directories
```

Schema-2 files under `events/` are authoritative. Each device appends and flushes complete newline-delimited envelopes only to its own stream. The native catalogue is rebuilt from those streams; `catalogue.json` is never updated after its idempotent migration and is not authoritative. A historical migration marker without later stream/hash fields is upgraded only after its preserved backup and exact legacy stream bytes validate; the authoritative stream is not rewritten. Syncthing conflict-copy event files are reported and quarantined from automatic replay.

Device settings, absolute project-path mappings, pending project-manifest reconciliation, discovery observations, ingest jobs, operation journals, local availability, playback proxies, legacy preview caches and presentation memory are device-local. Shared static JPEGs and multi-frame scrub previews are regenerable non-authoritative derivatives under the catalogue's `thumbnails/v1` and `hover-previews/v1` directories. Their identities hash the authoritative source SHA-256 plus versioned generation policy; scrub-preview manifests contain only bounded portable filenames, duration and sampled timestamps. They may arrive before media and are retained by default, while event logs remain the sole authoritative metadata. `ingest-jobs.json` is a recoverably replaced versioned array beside device settings. Each job records stable job/file/media IDs, source inventory, optional source-volume identity, approved SHA-256, planned destinations, verification mode/method, actual source/read/write byte counters, copy/verification durations, lifecycle and byte progress, failures, and provisional metadata. Cleanup-compatible records additionally carry source and destination file identities, destination snapshot/volume identity, whether destination content was independently verified, cleanup-only source/destination bytes read, job-specific authorization/revision/locked revision, complete-selection evidence, source roots, copy-stream hashes, per-file disposition/intent/detail, consolidated issues and an optional acceptance-report path. Every added field has a serde default so existing job-store schemas remain readable. Missing cleanup fields default to not requested; missing mode fields default to Deep without fabricating historical byte or timing values. Provisional metadata includes an explicit edited-field mask so untouched defaults cannot erase an existing duplicate's metadata. Completed-file edits remain in a durable pending slot until their authoritative event append succeeds. Ingest staging is a hidden sibling of Master Bin on the same filesystem rather than a child of the synchronized tree. A future SQLite/FTS database remains a disposable local projection and must never be synchronized.

`temporaryStorageMediaIds` is a backward-compatible bounded device setting containing stable physical media IDs. It records user intent only: it does not change `available`, archive state, hashes, portable paths, metadata, derivatives or cleanup eligibility. Unknown IDs are harmless and normalized away when settings are saved. Availability remains a transient map recomputed from configured roots.

`archive-restore-jobs.json` is device-local recovery state for explicit registered-generation or returned-project restoration. Its source key is either the backup ID or `returned-project:<project-id>`. Each job binds stable media IDs, source and destination relative paths, expected size/SHA-256, per-file lifecycle and review issues. It is not synchronized authority. One native owner runs at a time and owns its cancellation token. A completed file is either an exact pre-existing destination or a staged, independently verified, atomically promoted copy; source originals remain unchanged.

Resource profile, gentle-scanning policy, idle delay/boost intent and background-pause state are device-local settings. Volume GUIDs, active permits, queue wait times, byte/throughput counters, CPU/memory samples and recent I/O errors are transient local scheduling evidence; they are never portable catalogue events or synchronized project metadata.

Projected per-device integrity evidence includes the observation event's `occurredAt` as optional `observedAt` and its optional verification method. This is derived during replay rather than added to or rewritten in historic events, so old portable records remain schema-compatible. Absent historical method means legacy Deep evidence. Fast evidence records the source SHA-256 and destination snapshot but remains pending because the destination bytes were not independently reread. Pending-verification classification compares current metadata snapshots with that device evidence without reading file content; only an explicit selected verification computes SHA-256 and can append `selective-deep` evidence.

Playback-proxy operations are high-frequency device-local state, not synchronized records. Their stable operation key is derived from media ID, authoritative content hash, source snapshot and transform version. Progress, cancellation flags, child-process IDs, active-view pins and partial paths live only in native memory; completed derivatives live only beneath the PIMP cache and are rebuildable. `playbackProxyCacheLimitBytes` is a backward-compatible device preference with a 2 GB default.

The remembered ingest date mode is a device preference, not shared production metadata. Legacy `shared-settings.json` is retained but no longer overwritten; this removes its former last-writer-wins role without discarding it.

## Identities and records

- Media ID: stable UUID assigned at registration; it is not content-derived. Full-file SHA-256 and normalized Master Bin relative path are independent identity evidence. During replay, registrations with the same path and hash resolve to the causally/deterministically earliest ID, with every other historic ID retained as a derived alias for event and project-reference reconciliation. Same hashes at different paths remain distinct; matching paths with different hashes remain distinct and produce an identity conflict. Migration-priority registrations preserve existing IDs where possible without rewriting event logs.
- Folder and project IDs: UUIDs, independent of names and paths.
- Paths: normalized relative paths rooted at Master Bin or a project.
- Date: ISO 8601 value plus `embedded`, `filesystem`, or `unknown` provenance; timezone retained when available.
- Source provenance: an optional portable source-relative path records the camera-card/package location used at ingest. It never stores a device-local source root in shared metadata.
- Manual fields include tags, project memberships, notes and favourite state. Incomplete ingest jobs retain these fields as provisional local intent; registration copies them into the media record, while later edits append normal authoritative events.
- Manual fields and AI results are separate. AI records include model ID/version, time range, generated time, and optional confidence.

## Events and conflicts

Every canonical envelope contains schema version `2`, a globally unique event ID, device ID, monotonically increasing per-device sequence, informational wall-clock timestamp, observed per-device sequence vector, and a typed `event` payload. Replay deduplicates event IDs and uses sequence/observed causality rather than clocks.

Tags and project assignments use add/remove events. Values are trimmed and grouped by Unicode lowercase key; a deterministic original spelling is retained so Rust and TypeScript projections agree regardless of delivery order. A removal affects only matching additions causally observed by the removing device, so an unrelated concurrent addition survives. Compatibility-only replacement events preserve v1 set/update semantics. Replace-style values such as notes and favourite state retain deterministic last-causal-write projection behavior, and concurrent scalar writes are retained in `conflicts`; the projection chooses a deterministic display value without destroying either event. File evidence is keyed by observing device; explicit SHA-256 verification changes only that device's warning. Successful ingest appends that device's verified size, modification snapshot and staging-derived SHA-256 with the registration commit, while discovery pending-reason counters remain transient device status rather than portable events.

`media.relocated` changes only a stable media record's Master Bin relative path. The event retains the previous path, new path and expected SHA-256 as portable provenance. Replay rejects an unknown identity, hash disagreement or destination already owned by another identity; concurrent path edits are retained as conflicts and projected deterministically. Tags, notes, favourites, project assignments, thumbnail references and the media ID remain unchanged. Video/WAV pairing is derived again from projected paths. A device may replay a valid relocation before its Syncthing file arrives and report the media as locally unavailable without undoing the shared metadata change.

The native catalogue derives `relocated_from` during replay and omits it from serialization. It maps normalized prior paths to stable IDs for unambiguous chains only. The saved index retains the original project reference. A match says nothing about local file availability or Premiere relinking.

Malformed lines, truncated streams, non-monotonic sequences, owner/filename mismatches and unsupported newer schemas are reported with source locations. Valid records from the same log remain usable. Original logs are never rewritten. Compatible v1 TypeScript and Rust envelopes are read through adapters; the final legacy snapshot is converted to deterministic bootstrap events, with the source snapshot and backup retained.

## Project manifest

`.pimp-project.json` is a portable generated projection containing project identity and media references (ID, Master Bin relative path, checksum, tags). Its working directory is `.`. Authoritative project identity, metadata and assignments live in events, so a delayed manifest cannot erase newer edits.

The writer recognizes a compatible existing manifest and imports its stable identity. Compatible updates preserve unknown fields. An incompatible, newer-schema or differently identified manifest is rejected without modification. Catalogue events remain authoritative if a later manifest write fails; a device-local durable retry record restores the portable projection after restart or temporary drive unavailability without emitting duplicate catalogue events. Updates use recoverable atomic replacement and never restructure or delete Premiere files, autosaves or asset directories.

Project inventory is ephemeral device-local evidence, not synchronized authority. It contains project ID, resolved local root, scan time, total file count and bytes, a relative main `.prproj` candidate, and categorized file entries with relative path, size and optional modification time. Refresh replaces only this in-memory view; it emits no catalogue event and changes no project asset.

The saved Premiere index is a device-local, rebuildable projection nested in that inventory and persisted beneath application configuration, never Master Bin or Working Projects. It records parser version, source-relative path, SHA-256 source fingerprint, stable-read modification time, index time, compatibility status, recognized imported paths, bins, sequences, issues and optional exact canonical-path media IDs. `unsupported` or `partial` means unknown coverage; absence from the projection never means not imported or unused. Saved-project and future live-Companion evidence have separate provenance.

Returned-project discovery candidates contain a stable project ID, discovered device-local directory and transient manifest SHA-256 fingerprint bound to the authorized canonical scan root. They are scan evidence, not portable records. Commit re-reads the manifest and revalidates root containment, identity, fingerprint, cancellation and previous-path state before changing the device-local absolute-path map; catalogue metadata remains newer authority and is never replaced from the manifest. Project usage evidence is a rebuildable local projection keyed by project ID plus physical media ID with an optional current category (`unverified`, `imported` or `timeline`) and separate historical/uncertain flags. “No known current association” is the absence of a current category for the selected project, not a stored fact and not proof that an incomplete parser found no use.

Projects carry optional `completedAt`, `reopenedAt` and `archiveVerifiedAt` fields. Missing fields remain compatible with older event streams and manifests. `completedAt` records user workflow state only; it does not imply that a backup is independent, verified or eligible for cleanup. Reopening clears `completedAt` and `archiveVerifiedAt` and records `reopenedAt`.

`.pimp-project-metadata.json` is a bounded schema-versioned portable projection. Schema 2 contains the stable project identity and lifecycle fields, selected catalogue media with stable IDs, portable relative paths, SHA-256, manual metadata, technical metadata, integrity evidence, project-owned derivative references, the catalogue event vector and a finalization report. Collected-project media enters the projection only through an unambiguous SHA-256 match; filename equality is not identity. Periodic restoration additionally requires the exact recorded event vector, so newer edits are never overwritten or resurrected. Schema 1 remains readable but cannot drive periodic restoration because it has no revision evidence. Unknown future `extensions` remain additive and are preserved. The event stream remains authoritative.

## Approved ingest plans and duplicates

An approved ingest plan is device-local recovery/authorization state, not synchronized metadata. Schema 1 remains backward compatible while recording the exact selected sources, optional source-volume identity, source-relative and planned Master Bin paths, size/modification snapshot, package-date timestamp, optional legacy SHA-256, inclusion/disposition, destination conflicts, batch timestamp and date override reviewed by the user. New plans omit the source hash so discovery reads metadata only. Date and rename reapprovals create immutable plan revisions under a stable lineage; prior revisions remain until the replacement is durably written, and the durable ingest job records the consumed lineage. Job creation accepts only the current revision and revalidates the snapshot and volume without an approval hash pass. The copy stream calculates the source hash while writing staging and a final source snapshot/volume check must pass before duplicate resolution and promotion. Deep additionally rereads and hashes staging; Fast validates the flushed staged length and records its lower assurance. Legacy plans additionally require the copy stream to match their approved hash. Reapproval never scans a folder to add newly arrived files. The durable ingest job retains optional legacy hash and duplicate evidence needed for restart/retry.

A filename collision means the planned destination is occupied by different or unverified bytes. A same-destination duplicate has matching freshly verified bytes at that exact path. A global content duplicate may have another name/date/path but requires the same SHA-256 and a freshly verified local Master Bin copy. A catalogue-only match is candidate metadata, not proof. Missing, changing, inaccessible or corrupted candidates require attention. An intentional second copy is explicit user intent and follows normal no-overwrite copy/registration rather than the duplicate-skip path.

Portable project metadata schema 2 adds a catalogue event-vector revision, identity-bound project-file snapshot evidence, project-owned derivative objects and an extension map preserved across rewrites. Old schema-1 files remain readable but have no revision evidence and therefore cannot drive periodic restoration. `externalStorageRegistrations` is device-local evidence binding a verified backup generation and manifest hash to stable media IDs; it is neither synchronized authority nor local availability.

## 0.6.3 compatibility

Device settings add a default-empty `mainPremiereFiles` map keyed by stable project ID with one direct filename per selection. Choice tokens bind the current canonical path and source snapshot for validation only. Shared project manifests and portable event schemas are unchanged. Newly discovered media use the existing `integrityByDevice` field at registration. Legacy missing evidence remains eligible for verification.

## Collection coverage

A schema-2 finalization report may include `coverage`. It records the main project filename at review time, unmatched stable media IDs with Master Bin relative paths, newly hashed bytes and reused matches. Absence indicates unknown coverage on older reports. The filename is historical evidence and never sets another device's main-file preference. Missing or unresolved evidence cannot establish archive independence. Review alone writes no snapshot.

## Live archive findings

`coverage.archiveCheck` is a response-only field with lists of matched relative references, external references and absolute references inside the project. The UI can show device paths in this live report. Completion never creates this field, and portable deserialization ignores it. Neither archive timestamps nor completion flags change during a check.

## Restore test results

`RestoreTestResult` is a transient command response keyed by backup ID. It contains the local test directory, verified counts, completion timestamp, total eligible project count and bounded per-project findings. A partial or failed dependency inspection leaves file integrity evidence distinct. The report is never written to the synchronized catalogue, backup manifest or project metadata. Schema-1 full copies and schema-2 object generations keep their existing layouts.

## Device-local scan breakdown

`pendingDetails.reasons` partitions the existing stable count into missing local evidence, other registered checks, stale snapshots, mismatches, unregistered candidates, unresolved relocation checks and deferred work. Estimated bytes exclude active stabilization and are hidden when counts are incomplete or deferred. Older scan summaries keep their totals until refreshed. No catalogue events, device settings or portable manifest schemas change.

## Duplicate comparisons

`DuplicateSelection` carries a common SHA-256 and size plus the expected media IDs and relative paths. Native code resolves only matching catalogue records. `DuplicateReport` contains the selected IDs, digest, bytes checked and completion time. Results are transient and never enter the Syncthing event streams, device integrity records, portable manifests or cleanup decisions.

## Local processing requests

Schema-1 jobs may include a validated `configuration` with `schemaVersion` 1, `execution` set to `local-only` and boolean `transcript` and `visualObservations` flags. At least one output is required. The hash covers the serialized JSON value used by the existing queue. Older hash-only jobs recover the previous default request only on an exact digest match. Unknown settings cannot be retried. The job store stays device-local and the portable analysis extension is unchanged.

## Returned analysis identity

The existing `kairix.analysis.v1` extension in `.pimp-project-metadata.json` supplies immutable analysis records. The project manifest, embedded project and finalization report must identify the selected catalogue project. Match each recording by stable ID, equal nonzero size and SHA-256 across collection, portable snapshot and catalogue. The result must name the same content digest. An exact repeated result counts once. Conflicting result IDs or multiple result IDs for a recording, digest and configuration hash are skipped. No extension means no results. Recovery writes only device-local result and job records.

## Audio identity

New transcript configurations include `audioInput` with `mediaId` and `contentSha256`. The recording remains the job identity and timecode target. A different audio ID must be its current unambiguous WAV pair. The configuration digest includes this input. Visual-only requests omit it. The existing serializer omits absent inputs so legacy hashes remain readable. Older transcript requests without an explicit source can match existing evidence but require a new selection to run.

## Transcript timing

An optional signed integer `configuration.audioInput.offsetMs` records when a separate WAV starts relative to the first video frame, within ±24 hours. Earlier starts are negative. Explicit zero and absent offsets have distinct configuration hashes. Absent offsets preserve previous request serialization. The UI requires a successful timing check before submitting an explicit offset. Probe reports are transient. Embedded streams use the audio start minus the video start. A separate WAV has an independent clock.

## Transient audio review

The optional sample request carries `token` and `cursorMs` relative to the overlap. Its response includes `recordingStartMs`, `audioStartMs`, `sampleRate` and base64 `pcm` containing signed little-endian mono 16-bit samples at 16 kHz. Neither the token nor the sample belongs in jobs, portable metadata, caches or diagnostics. Saved request identities are unchanged.
