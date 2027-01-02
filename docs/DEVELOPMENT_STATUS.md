# Development status

This page records current progress and acceptance gaps. Product requirements remain authoritative in `PROJECT_BRIEF.md`, `PRODUCT_WORKFLOW_REQUIREMENTS.md`, `DOMAIN_RULES.md` and the roadmap.

## Current milestone

Source `0.6.13` Development adds optional, cancellable sample preparation after timing review. The host rechecks the inputs and selected stream. The UI shows a waveform and plays up to ten seconds of mono audio on request. Synthetic tone tests cover delayed embedded audio, a silent alternate track and both signs of a separate WAV offset. Installed WebView2 playback and hardware measurements remain open.

Published `0.6.12` Development checks one recording on demand with FFprobe. The Processing view shows stream metadata, coverage and gaps, labels assumed WAV alignment and accepts a checked signed offset. Synthetic tests include real FFmpeg-generated files and verify recording-relative transcript windows. Automatic waveform synchronization, installed hardware measurements and live transcription remain open.

Published `0.6.11` Development saves explicit transcript audio identities, checks selected inputs as one batch and rechecks them on retry. Synthetic tests exercise resource admission, timecode offsets, pause, shutdown and cancellation. No transcription worker runs in Light.

The unpublished `0.6.10` Development adds review and recovery of saved analysis from a registered returned project. Only compatible records enter the local result store. Users can review skipped counts and reconnect matching jobs after an interrupted save. Synthetic tests cover offline recordings, stale reviews, keyboard operation and the first Settings click after delayed startup with 1,313 catalogue items. Installed testing on slow storage remains open.

Published `0.6.9` Development adds startup feedback, delayed activation of controls, off-thread recovery and cache reads, batched Library rendering and stage timings. A user reported a brief freeze immediately after reopening 0.6.8. The cause and installed timing improvement still need confirmation. Local processing jobs retain typed requests and reconcile durable results. Historical observations remain searchable with timecode jumps disabled.

Published `0.6.8` Development adds read-only duplicate review under Archive. It compares selected physical files with protected SHA-256 reads and checks the file and catalogue identities again before reporting a match. Tests use synthetic files and UI fixtures. Installed verification on removable storage and multi-device acceptance remain open. No duplicate cleanup is enabled.

Published `0.6.7` Development adds pending reason counts and read estimates, separates absent discovery paths, and links temporary storage marks to registered backup jobs. Incremental history compares stored manifests on demand. Published-generation checks require the matching on-disk manifest before and after hashing. Physical drive exercises, installed upgrades and offline Premiere playback remain open.

Published `0.6.6` Development adds a cancellable restore test with a report for the restored folder. It checks the registered manifest, independently verifies destination bytes and uses the restored file identities for saved path checks. Synthetic tests exercise offline originals, multiple project files, substitution, cancellation and collisions. Physical recovery, an installed upgrade and Premiere playback remain outstanding.

Published `0.6.5` Development adds a read-only archive dependency check. It distinguishes matching relative copies from absolute links within the project and references outside it. Eligible media are rehashed independently of saved matches. Results are temporary. Installed restoration with source media disconnected and real Premiere acceptance remain open.

Published `0.6.4` Development adds a read-only project review, searchable collection gaps and historical reports from project-local portable metadata. It checks assigned files, current supported imports and attached audio. Stale Premiere indexes and historical paths cannot supply current dependency findings. Physical archive and real Premiere acceptance remain open.

Published `0.6.3` Development adds pending-only verification, per-device main Premiere file selection and a more compact Library. Native tests exercise the selection rule with 39 pending entries among 1,313 synthetic entries. Actual pending counts depend on local snapshots, synchronization and unresolved identities. Installed acceptance remains open. Use [GitHub Releases](https://github.com/Dubcodes/kairix-pimp/releases) for the published builds.

The 0.6.2 application and both unsigned installers built locally. Product and version checks passed for the application, NSIS Setup and MSI. Each installer check rejected a renamed 0.4.0 package. The published 0.6.1 updater passed SHA-256, signature and signed-version checks with the repository public key. The same payload failed the 0.6.2 version check as required. These local checks do not establish channel publication or a successful installed upgrade.

The 0.6.1 checkpoint adds metadata-first background relocation reconciliation for uniquely plausible missing identities, while optional full integrity verification remains separate. Targeted reads use the volume governor, retain protected-handle and commit-time scope/continuity safeguards, and report actual bytes hashed. Manual scans queue behind an active scan instead of disappearing, and relocation-only results refresh the frontend catalogue. Manual review now shows the exact searched destination and narrow-scope guidance.

Working Projects discovery recognizes one stable top-level primary `.prproj` in a new project folder. Autosave, recovery, preview and generated paths are excluded. Multiple primary files require a choice in Library or Projects. An absent chosen file requires another explicit choice. While the app is open, an independent 60-second poll indexes eligible saved projects in bounded passes and refreshes Library usage and the open Projects workspace. Unchanged snapshots are reused.

Current identity-matched Premiere import evidence establishes project membership independently of timeline coverage. Manual assignments, current imports, timeline use and historical evidence remain distinct. Missing saved paths can resolve across successive verified catalogue relocations to the current path. References distinguish Master Bin, project-local, external shared, missing and unclassified locations. Numeric pseudo-paths remain unclassified.

Folder date display is a device-local presentation choice (original, readable, long, numeric or ISO). It validates `YYYYMMDD` prefixes and preserves suffixes/nesting without changing physical folders, portable paths, ingest grouping or sorting.

Completed checkpoints in this milestone:

- Schema-2 incremental backup generations backed by immutable SHA-256 objects, with complete independently restorable manifests and schema-1 full-copy compatibility.
- Metadata-first unchanged/renamed candidate selection using device-local file identity and verified stored-object evidence; changed content is copied and independently verified under the existing volume governor.
- Durable progress, safe cancellation, interrupted-job retry, historical versions and explicit backup history without retention or pruning.
- Portable project metadata, thumbnail/hover assets and unknown future extension bytes remain represented in every generation.
- Explicit conflict-aware archived metadata recovery is allowed only when the current catalogue vector contains no newer authority.
- Missing identities may be registered against an already present Master Bin destination only after a final size/SHA-256, catalogue, settings and portable-evidence recheck.
- Final source inventory revalidation rejects files added, removed or changed during backup before a generation can become verified.
- Precise modification evidence strengthens metadata-first reuse; compatible older millisecond-only evidence is treated as ambiguous and rehashed.
- Interrupted jobs accept an already published manifest only when it is byte-model identical to the verified plan.
- A selected authorized backup root can discover, independently verify and register compatible schema-1/schema-2 generations without the originating device job database.
- The compatible TypeScript ESLint patch updates transitive `minimatch` to 11.0.10; the previously reported low-severity advisory is resolved.
- Versioned analysis-result validation binds stable media identity to content/configuration hashes, timestamps, observations and complete model provenance.
- Device-local processing jobs persist queue, pause, cancellation, interruption and retry states; compatible content/configuration results are reused instead of reprocessed.
- Future worker execution is constrained to the existing lowest-priority background governor admission, beneath ingest, verification, playback and interactive previews.
- The compact Processing workspace reviews/searches compatible transcript and visual fixtures and opens the Clip Viewer at an observation timecode.
- Compatible project analysis results merge into the versioned portable metadata extension and therefore remain represented in full and incremental backup generations.
- The completed 0.6 ingest correction flattens 244-file DJI `DCIM/DJI_001` MP4/WAV batches directly beneath the date folder while retaining genuine structure-dependent packages and collision hierarchy. Planning/cancellation creates no destination directories; creation and containment revalidation occur at promotion.
- Full Library verification now performs bounded, cancellable, metadata-first automatic relocation for unique protected-handle SHA-256 matches, preserving stable IDs, metadata, pairings, project associations and derivatives across offline moves/renames without reimport. Final append revalidation requires an unchanged authorized scope and catalogue, complete accessible traversal, retained candidate identity/size/modification continuity and the old path still confirmed absent; ambiguous, inaccessible, changed, copied and reappeared-path candidates fail closed without another content read.
- Transfer UI uses decimal units, GB totals with MB context, MB/s and readable hour/minute ETA. Transient progress is separate from 64 MiB/five-second durable checkpoints; a 256 MiB local synthetic run reduced full-store writes/broadcasts from 33/33 to 5/2.

- Persistent completed/reopened project state, explicitly separate from archive verification.
- Bounded changed-file reindexing for previously indexed saved Premiere projects.
- Content-SHA-256 matching of project-local collected media, with unresolved/missing/shared-media reporting.
- Schema-2 portable metadata with revision-gated restoration, so newer catalogue edits are never resurrected.
- Metadata-first collected-media selection, reusable identity-bound hash evidence, cancellation and selected-project Premiere evidence checks.
- Explicit verified recovery of missing catalogue identities plus available project-local thumbnail and hover-preview assets.
- Device-local registration of freshly reverified external-drive generations and forward-compatible extension preservation.
- Explicit **Restore to Master Bin** for content-verified registered recordings, with durable progress, cancellation, no-overwrite staging, independent SHA-256 verification, stable identity reuse and recoverable interruption journals.
- The same single-flight restore worker accepts an authorized returned-project folder with verified collected recordings; cancellation is owned by that restore operation and rechecked with canonical source/destination authorization immediately before promotion.
- Missing-identity recovery is independent of unrelated catalogue revisions. Periodic mutable restoration remains exact-revision gated; an explicit recovery action may add archived metadata from an ancestor/equal snapshot only when no current device has newer authority.
- Verified restoration of portable thumbnail/hover assets; missing, changed or conflicting derivatives remain review issues and do not roll back successfully restored recordings.
- Compact Ingest controls and unobstructed Library scrub surfaces.
- Permanent UI/UX standards and shared motion tokens.

## Partial or unaccepted functionality

- Finalization produces review evidence; it does not prove a self-contained archive or authorize cleanup. Missing, stale or incomplete Premiere evidence remains uncertain.
- Automatic project indexing is bounded and metadata-polled. Installed acceptance must still cover unstable Premiere save replacement, very large projects and multiple-primary review on a production-like disposable project tree.
- Synthetic tests cover matching after multiple moves. Installed Premiere acceptance, unsupported project graphs and time-base fields remain open. PIMP never edits the saved path.
- Registered external generations normally require an existing exact catalogue identity. Authorized returned projects may recover a missing identity during explicit restoration, including an exact already-present Master Bin destination after immediate content/state revalidation; identity-only fields are used whenever newer authority exists.
- External-storage registration is device-local evidence only. Scheduling, retention, automatic failover and synchronization policy remain unresolved. Shared objects are intentionally never pruned in 0.6.
- Master Bin restoration retains external originals and never enables cleanup. Physical-drive disconnect, low-space, installed cancellation and multi-device acceptance remain outstanding.
- Automatic relocation still requires installed 1,274-record catalogue acceptance, slow-volume/cancellation measurement and confirmation that the reported 244 moved DJI plus 37 additional candidates reconcile without unrelated rereads. Automated evidence uses synthetic files only.
- Future targeted UI work includes stable-ID workspace restoration, multi-selection preservation, focus restoration, clearer availability presentation, compact card metadata, anchored contextual menus and optional shared-element Clip Viewer transitions. These improvements must retain the compact Ingest layout, unobstructed thumbnail scrubbing, existing motion tokens and reduced-motion behavior rather than triggering a visual overhaul.
- Backup-root discovery is explicit and bounded; automatic drive watching, retention, pruning and generation repair remain unimplemented.
- Processing is infrastructure-only: Light contains no models or inference runtime, queued work cannot execute yet, and installed worker/model/resource benchmarking remains future Full acceptance.
- Next, exercise a separate worker process with bounded PCM input, synthetic responses, timeout, interruption and retry. Full still needs model selection, measured resource budgets and process cancellation. Light ships without inference.
- SD-card cleanup remains ordinary-build disabled pending installed disposable removable-media acceptance.
- The public 0.6.12 installers and signed Development channel were verified after publication. Installed A-to-B updating and two-device Syncthing acceptance remain outstanding.
- Real Premiere host collection/relink behavior and installed large-catalogue finalization performance require owner acceptance.

## Remaining owner decisions

- Syncthing policy for temporary/offloaded media.
- Archive/backup retention, scheduling, history depth and cleanup timing.
- User terminology and approval flow for finalization, unused imports and shared media.
- AI worker installation, scheduling, model choice and explicit cloud-analysis approval.

## Development sequence

1. Project finalization and portable archive metadata (dependency checks on working and restored projects implemented, installed offline playback and independence acceptance outstanding).
2. Temporary storage management and verified restoration (code-complete; installed acceptance outstanding).
3. Incremental backups (implemented; installed physical-drive acceptance outstanding).
4. Read-only duplicate review (implemented). Cleanup remains unimplemented and unauthorized.
5. Local processing infrastructure (implemented) and resource-aware workers (not connected).
6. Timestamped local transcription and paired-audio handling.
7. Timestamped thumbnails, scrub-preview reuse and visual evidence.
8. Optional Google Gemini analysis of one explicitly selected tagged project.
9. Multi-recording Storyteller and editing assistance.

Continuous stability work, physical SD-card cleanup acceptance, signed updater setup and two-device Syncthing acceptance remain parallel release obligations; infrastructure alone does not mark them complete.
