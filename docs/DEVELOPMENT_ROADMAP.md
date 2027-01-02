# Development roadmap

## Milestone 1 — foundation (complete)

Implemented and automated-test covered: domain types, date selection/fallback, folder metadata suggestions, deterministic event replay/deduplication, conflict surfacing, combined text search, path traversal rejection, atomic settings/manifests, safe file ingest, SHA-256 verification, collisions, duplicates, cancellation cleanup, malformed-event reporting, and project manifest preservation.

Implemented and tested with generated media: FFprobe metadata extraction and FFmpeg thumbnail generation for H.264 and H.265/HEVC fixtures.

UI implemented and component-test covered: application shell, primary navigation, library grid, folder/date presentation, search, multi-selection without Shift text highlighting, a reduced-motion-aware content scroll control, Light status, and the two required date mode names. Thumbnail placeholders and the responsive batch editor follow theme tokens. Batch tagging and many-to-many project assignment use the shared accessible searchable combo box with stable IDs and explicit tag creation.

## Milestone 2 — production ingest and advanced library (in progress)

- Implemented: native picker/drop, recursive inventory, verified copies, persisted real Library, per-ingest date overrides, explicit collision rename, projects, manual/periodic discovery, metadata/thumbnails and conservative same-stem MP4/WAV pairing
- Implemented reliability foundation: canonical causal event replay, deterministic path-plus-hash registration aliases, duplicate/malformed/newer-record handling, legacy migration/backup, multi-device convergence tests, external staging, minimal recovery journal, no-overwrite promotion, source-change checks, conservative discovery, two-sided unambiguous folder-aware pairing, portable thumbnails, Working Projects containment and recoverable manifest projection
- Implemented manifest reliability correction: serialized device-local reconciliation, pre-append retry intent, restart repair for a registered project's local folder mapping, failure-safe project creation ordering and no-op suppression for unchanged state/manifests
- Implemented project recovery correction: folder-first identity reuse across pending/settings/manifest evidence, explicit synchronization retry, conflict rejection and stale media-alias reconciliation after catalogue convergence
- Implemented Projects workspace: navigable project details, read-only categorized folder inventory, local status/size/main-project evidence, portable notes/tags, linked logical recordings and Library/Explorer navigation
- Implemented Projects workspace resilience: stale-request suppression, bounded read-only inventory, independent accessible row controls, grouped recording metadata actions and focus-preserving Library location
- Implemented Library usability: persistent icon-only sidebar, six deterministic folder sort modes plus accessible custom order, logical video/WAV metadata and counts, clean thumbnail placeholders, themed batch editing and content scroll-to-top
- Implemented compact floating Library selection workflow: configurable device-local position/actions, all/some/none tag state, bounded selection undo/redo, grid focus/navigation, viewer/search shortcuts and an accessible shortcut reference
- Implemented same-window Clip Viewer foundation: WebView2 playback controls and error states, responsive portrait/landscape layout, previous/next navigation, catalogue metadata editing, associated-file reveal and explicit device-local thumbnail-frame selection
- Implemented conservative saved-project observation: bounded stable gzip-XML/XML parsing, canonical object-definition/reference graph, named sequence deduplication, established root/nested bin placement, imported/used/unclassified path evidence, timeline placement counts, exact canonical-path association and explicit partial/unsupported status; real-file acceptance and verified time ranges remain open
- Version 0.6.13 adds a waveform and local playback for the selected audio range. Synthetic markers exercise FFmpeg stream selection and signed offsets. Next, test an isolated Full worker process with synthetic responses, timeouts, cancellation and retry before adding a model.
- Version 0.6.12 adds cancellable audio timing inspection and paired WAV offsets.
- Version 0.6.11 adds transcript source selection and batch validation. A synthetic worker exercises bounded windows, shared resource limits and cancellation.
- Version 0.6.10 adds explicit review and local recovery of compatible analysis from registered returned projects. Keep inference isolated to future Full workers.
- Version 0.6.9 adds startup feedback and retry, off-thread recovery, batched Library cards, durable processing options, interrupted result reconciliation and historical result labels. Validate post-update startup on an installed large library.
- Version 0.6.8 adds read-only Master Bin duplicate review and cancellable checks of selected copies. Installed drive tests remain open. Deletion requires a separate decision, archive independence, cross-project protection, synchronization preflight and recoverable quarantine.
- Version 0.6.7 adds recovery lookup for temporarily stored recordings, comparison with the recorded backup parent, on-disk manifest rechecks and a pending scan breakdown. Next, test recovery from two generations on a disposable physical drive with original media offline. Verify cancellation, unavailable drives, file conflicts and Premiere playback.
- Version 0.6.6 checks the independently restored files from a verified generation and reports recognized saved paths without requiring original media or a live catalogue. Next, perform the installed restore and offline Premiere playback exercise, then verify temporary storage recovery and incremental history on physical drives.
- Version 0.6.5 adds a fresh check of recognized saved paths and project copies. Next, restore a verified generation to a separate folder and test with original media offline. No file-level report authorizes cleanup.
- Version 0.6.4 adds read-only project review, unmatched recording navigation and saved report retrieval. Confirm on a disposable returned project that missing media, active project assignments and changes of main file are visible. Archive independence still needs separate verification.
- Version 0.6.3 adds pending-only content checks, device-local main Premiere file selection and grouped recording/file totals. Confirm on an installed build that repeat checks skip current files, choices survive restart and long names remain readable at high DPI.
- Version 0.6.2 follows verified moves and renames across multiple folders when matching saved references. Installed acceptance requires a disposable project.
- Implemented installed-app P0 corrections: responsive scroll-bounded ingest destination mapping and one validated batched thumbnail-source lookup with near-viewport lazy decoding
- Implemented visible-thumbnail prioritization: missing near-viewport static images use one bounded fingerprint-keyed request, share the canonical media-ID source across Library and Projects, and complete before automatic hover-preview preparation for that card
- Implemented: persistent device-local ingest jobs, bounded background worker, startup reconciliation, between-file pause, cancellation/retry, per-file job inspection and ingest-time tags/projects/notes/favourites
- Implemented: active/completed/attention job separation with collapsed summaries and native-revalidated individual/all completed-history clearing
- Implemented: normalized batch tags seed all eligible recording files while preserving later per-file tags; cleanup authorization/reconciliation, identity-bound evidence reuse, durable intents, restart observation and validated Explorer review are implemented. Ordinary removal is disabled; the separate isolated acceptance package is synthetic-fixture-only.
- Implemented: updater configuration is preflighted before network access, unconfigured builds show manual test-build and Releases routes separately, and the official website is native-allowlisted
- Implemented reliability correction: updater checks/installations are single-flight, failed checks and interrupted downloads cannot leave reusable stale state, critical filesystem operations share a native exclusion gate with installation, and publication verifies version/build/checksum/signature evidence before promoting a channel manifest
- Implemented discovery correction: filesystem traversal/hashing runs on a blocking worker with streamed entries, repeated unchanged full verification emits no synchronized evidence event, and append failure retains stable retry evidence
- Implemented approved ingest plans and global content deduplication: exact reviewed sources/destinations survive into the durable job; SHA-256 candidates are skipped only after a fresh stable local Master Bin verification; concurrent jobs reserve hashes
- Implemented initial SD Card Grabber: Windows removable-volume enumeration with volume identity, manual folder fallback, recursive configurable MP4/WAV filtering, new/imported/attention summary, and copy-only ingest with durable Fast/Deep verification evidence; Deep remains the compatibility default
- Implemented ingest-triggered coalesced enrichment and ordinary-thumbnail byte-limit eviction; physical-card and installed Windows acceptance remain
- Future: add density presets beyond the current Compact and Comfortable choices after installed-window profiling
- Byte-range ingest resume and throughput history
- Native notification watcher, folder notes and field-level conflict resolution workflow
- SQLite/FTS disposable projection, saved compound filters, pagination and measured large-library virtualization
- Implemented: lazy silent hover-to-scrub frames with bounded FFmpeg generation and a validated portable shared derivative store; richer preview player and contact-sheet optimization remain planned
- Implemented: eight-entry preview request LRU/in-flight bound, concurrent deduplication, clear epochs and generation-mutex-coordinated disk-cache clearing
- Implemented: mounted cards release large preview frames after hover/out-of-viewport, and timecodes use actual FFmpeg `showinfo` sample timestamps rather than planned positions
- Implemented: device-local thumbnail hold-frame selection using the nearest actual preview sample, including bounded per-media last-hover persistence
- Implemented: hover-first bounded preview preparation, visible/nearby and optional idle modes, separate disk-only preparation, byte-accounted RAM LRU limits and live queue/cache diagnostics; installed production-library profiling remains open
- Evidence-scored and reversible DJI camera/audio pairing
- Implemented: configurable date/time folder naming with live preview, requested `yyyymmdd` new-install default, separators, 12-/24-hour patterns, validation, and legacy preference preservation
- Remaining rich Library interaction: saved filters, richer previews and explicit review/conflict-resolution flows
- Implemented Library reliability repair: correct Windows Shell parent/child reveal boundary, selection-keyed description persistence with failure/stale-response handling, and bounded regeneration of missing/invalid/evicted thumbnail JPEGs
- Implemented thumbnail retry hardening: in-flight-only deduplication, bounded failure backoff, visible/near-static priority ahead of hover work, refresh-safe shared URLs, per-media native generation coordination and protected cache eviction
- Implemented independent derivative lanes: static and hover work use separate single-active queues/native admission, static FFmpeg has a bounded timeout, and validated hover readiness is shown without per-card filesystem checks
- Implemented responsive Library sizing: persistent 160–360 pixel tiles, auto-fill columns, stable 16:9 cards, independent folder/media scrolling and lower-right media scroll control
- Implemented lightweight date reapproval: exact approved-file stat checks, zero source-content rereads, package-date evidence, immutable serialized plan revisions and stale-plan rejection
- Implemented managed playback proxies: per-fingerprint deduplication, real time progress, safe FFmpeg cancellation, strict codec/container validation, active-file protection and a separate cache budget
- Implemented keyboard ownership and conservative Premiere evidence: editable/combo/modal surfaces retain native keys and undo; arbitrary saved-project paths stay unclassified, historical labels require prior positive evidence and incomplete timeline relationships report Unknown
- Implemented background observability hardening: actual thumbnail-enrichment counts, playback processed/total time, saved-Premiere folder/read/resolve stages and volume-governor evidence remain device-local
- Implemented native derivative observability: active static/hover workers join Background Operations and one real primary operation drives supported window-title/taskbar state; installed Windows acceptance remains open
- Implemented volume-aware admission: stable Windows volume identity, atomic multi-volume permits, one full-content accessor per volume, independent-volume profile limits, safe pause, gentle pacing, measured local diagnostics and bounded error backoff now cover ingest, verification, backup/restore and derivatives; installed slow/removable-drive acceptance and reliable physical-disk grouping remain open
- Implemented release transition: public `v0.4.0` is the current Development release; a shared fail-fast verifier blocks packaging/publication on failed tests, audits, native checks or missing FFmpeg/FFprobe/H.264/H.265 capabilities. Explicit Development/Stable classification, integer SemVer policy, permanent promotion and anonymous read-back remain. Key provisioning and installed signed upgrade acceptance remain open.
- Implemented shared static thumbnails: deterministic source/transform identities under the shared catalogue, atomic no-overwrite publication, legacy local-JPEG migration and retained stable frontend URLs. Hover previews/proxies remain local; real two-device arrival/conflict and 1,000-record installed scrolling acceptance remain open.
- Implemented scroll ownership correction: Library parent overflow is disabled and folder/media panels own the remaining viewport; other workspaces retain conditional natural scrolling. Installed high-DPI/narrow/ultrawide acceptance remains open.

## Milestone 3 — Premiere extension

A standalone UXP proof of concept and schema-1 user-selected interchange manifest are implemented. It uses active project access, `Project.importFiles`, transactional bin creation via `FolderItem`, and `ClipProjectItem.getMediaFilePath` to reconcile imports without editing `.prproj` internals. Automated tests cover manifest production/validation and UI handoff. Remaining: load in UXP Developer Tool, test imports/bin creation/duplicate reconciliation against Premiere 25.6+, obtain a distribution ID, package a `.ccx`, and complete installed acceptance.

Keep direct DCM Master Bin references, dated bins and an optional virtual Audio grouping. Project collection is an explicit verified transition: the collected `.prproj` in DCM Content becomes authoritative for the existing stable project ID only after dependency checks; presence alone never changes state.

## Milestone 4 — Full AI

Add a separately packaged worker protocol, queue, resource governor, cache, and versioned results. Evaluate whisper.cpp for compact cross-platform distribution and faster-whisper where CUDA throughput justifies Python/CTranslate2 packaging. Add frame-sampled vision and audio-event models only after benchmark and licensing review. No model is bundled in Light.

After reusable local evidence is reliable, run one explicitly authorized tagged-project experiment with the documented Google Gemini API using selected transcripts, labelled thumbnails, actual-timestamp scrub/scene frames and metadata rather than raw full-resolution video. Keep provider-independent records, OS-stored credentials, cost/request budgets and offline local operation. No Gemini call or credential is part of 0.4.

The proposed offline staged pipeline, timestamped observation/result schema, model provenance boundary and phased resource-validation plan are recorded in `LOCAL_AI_ANALYSIS_DESIGN.md`; implementation and model selection remain future work.

**Deferred idea for vlog review.** When timestamped evidence is available, evaluate the phrase search and take grouping in [Yap Machine](https://github.com/iamredmh/yap-machine) as inspiration for a shooting-order log. Link a plan, a later change and its outcome to playable source times. Include quiet clips through thumbnail strips and let users bookmark moments with notes. A useful trial would measure whether someone revisiting a shoot can recover a forgotten event and find the original footage. Editing, sequencing and rendering stay in the editor. This adds no dependency or change to current priorities.

## Milestone 5 — verified consolidation/archive

Inventory dependencies, support complete-source archives first, integrate Premiere Project Manager and/or PlumePack through supported interfaces, verify the output project, then add opt-in transcode/trim modes with handles and provenance. Transcodes receive new hashes linked by derivation records.

Implemented foundation: persistent project backup jobs create a complete, no-overwrite external-drive copy with a portable SHA-256 manifest, destination-volume identity, restart recovery, independent re-verification and an empty-folder restore test. This is backup evidence, not Premiere collection or cleanup eligibility. Degoo currently uses an explicit manual browser handoff because no supported public unattended API was found; remote verification remains pending unless every object can be independently downloaded and hashed.

Retain lightweight completed-project records in catalogue search and a portable project-local archive carrying stable project identity and its media manifest. Public sharing links and YouTube metadata remain deferred.

Implemented finalization checkpoint: a project can be marked completed or reopened without touching media or Premiere files. Completion refreshes the selected saved-project evidence, reports hash-matched collected media, missing/unresolved dependencies and cross-project protection needs, and writes schema-versioned portable project metadata. Returned-project discovery restores existing metadata only after stable ID, SHA-256 and exact catalogue-revision agreement. Archive independence, Premiere-supported collection and cleanup eligibility remain separate future gates.

Implemented 0.5 portable archive foundation: revision-gated restoration, selected-project Premiere evidence status, metadata-first and identity-reusable collection verification, explicit no-duplicate missing-identity recovery, project-owned verified thumbnail/hover assets, extension preservation and device-local registration of freshly reverified external generations. Master Bin restore copying, scheduling and cleanup remain future reviewed gates.

Returned-project support now discovers compatible manifests in bounded top-level Working Project folders and performs manifest-proven reassociation of an existing stable project ID when the previous local folder is unavailable. It supports changed local roots/folder names, reports duplicate/live conflicts and repeats without duplicate events. It does not restore a complete archived media package or reconstruct missing analysis; those remain later archive/finalization work.

## Milestone 6 — safe cleanup

Unused-footage review, cross-project protection, synchronization preflight, recoverable quarantine, multi-step explicit authorization, and delayed purge. No direct deletion from source cards.

Automation is opt-in and disabled by default. Per-file protection and successful finalization verification gate eligibility; Syncthing replicas are not treated as backups.

The SD-card checkpoint implements off-by-default job-specific authorization, revision locking, whole-batch/source/destination/catalogue reconciliation, support-file retention, consolidated Explorer-assisted review, identity-bound evidence reuse, durable per-file intent/outcome evidence and restart observation. Fast cleanup adds no unchanged-content pass; Deep cleanup adds no second destination pass. Synthetic tests exercise exact handle-bound removal and no-repeat/indeterminate recovery. Ordinary packages remain hard-disabled. CI produces a distinct isolated acceptance installer for a generated manifest on an empty detected removable volume; physical acceptance and a separate activation review remain outstanding. Master Bin/project cleanup remains unimplemented and independently gated by archive independence.

## Cross-cutting — persistent background work

The versioned background job foundation is implemented for ingest: it persists intent and completed-file checkpoints, distinguishes incomplete from committed records, and reconciles safely at startup. Extend the same bounded, device-local pattern to enrichment, consolidation and cleanup without treating those future job types as implemented.

## Milestone 7 — packaging and additional platforms

Implemented for the public Light beta: keyless PR installer artifacts, draft-until-verified manual prerelease publication, a separately protected signed-update workflow that validates the reviewed installer and reads back immutable signed assets before publishing the channel manifest last, a console-free release GUI subsystem, release-only media-tool console suppression, centralized tray/single-instance restore behavior and Windows Shell file selection. The 0.6.2 workflow validates lockfile versions, checks the optional bootstrap key directly, and checks installer product metadata. The corrected signed asset names have local fixture coverage. Remaining release work includes validating protected channel promotion and completing a real signed installed upgrade including interruption/race/restart/data-preservation acceptance. Also complete installed console/focus/tray/Explorer acceptance, verify binary dependency contents, complete schema-2 and two-device Syncthing acceptance, add Authenticode signing, split future Full packaging, then validate Linux WebKit/FFmpeg packaging and macOS signing/notarization and sandbox behavior.
