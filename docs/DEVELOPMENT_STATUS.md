# Development status

This page records current progress and acceptance gaps. Product requirements remain authoritative in `PROJECT_BRIEF.md`, `PRODUCT_WORKFLOW_REQUIREMENTS.md`, `DOMAIN_RULES.md` and the roadmap.

## Current milestone

Portable archive and storage foundation for source version `0.5.0` Development, based on public `v0.4.0`.

Completed checkpoints in this milestone:

- Persistent completed/reopened project state, explicitly separate from archive verification.
- Bounded changed-file reindexing for previously indexed saved Premiere projects.
- Content-SHA-256 matching of project-local collected media, with unresolved/missing/shared-media reporting.
- Schema-2 portable metadata with revision-gated restoration, so newer catalogue edits are never resurrected.
- Metadata-first collected-media selection, reusable identity-bound hash evidence, cancellation and selected-project Premiere evidence checks.
- Explicit verified recovery of missing catalogue identities plus available project-local thumbnail and hover-preview assets.
- Device-local registration of freshly reverified external-drive generations and forward-compatible extension preservation.
- Explicit **Restore to Master Bin** for content-verified registered recordings, with durable progress, cancellation, no-overwrite staging, independent SHA-256 verification, stable identity reuse and recoverable interruption journals.
- The same single-flight restore worker accepts an authorized returned-project folder with verified collected recordings; cancellation is owned by that restore operation and rechecked with canonical source/destination authorization immediately before promotion.
- Missing-identity recovery is independent of unrelated catalogue revisions. Mutable portable tags, notes, favourites, project links and derivative references remain exact-revision gated, so newer edits and removals are not resurrected.
- Verified restoration of portable thumbnail/hover assets; missing, changed or conflicting derivatives remain review issues and do not roll back successfully restored recordings.
- Compact Ingest controls and unobstructed Library scrub surfaces.
- Permanent UI/UX standards and shared motion tokens.

## Partial or unaccepted functionality

- Finalization produces review evidence; it does not prove a self-contained archive or authorize cleanup. Missing, stale or incomplete Premiere evidence remains uncertain.
- Automatic reindexing is bounded to previously indexed projects. Newly discovered project files still require Project inventory.
- Registered external generations require an existing exact catalogue identity. Authorized returned projects may recover a missing identity during explicit restoration, using identity-only fields whenever portable metadata is not at the current catalogue revision.
- External-storage registration is device-local evidence only. Scheduling, retention, automatic failover and synchronization policy remain unresolved.
- Master Bin restoration retains external originals and never enables cleanup. Physical-drive disconnect, low-space, installed cancellation and multi-device acceptance remain outstanding.
- SD-card cleanup remains ordinary-build disabled pending installed disposable removable-media acceptance.
- Signed updater configuration, real installed A-to-B updating and two-device Syncthing acceptance remain outstanding.
- Real Premiere host collection/relink behavior and installed large-catalogue finalization performance require owner acceptance.

## Remaining owner decisions

- Syncthing policy for temporary/offloaded media.
- Archive/backup retention, scheduling, history depth and cleanup timing.
- User terminology and approval flow for finalization, unused imports and shared media.
- AI worker installation, scheduling, model choice and explicit cloud-analysis approval.

## Development sequence

1. Project finalization and portable archive metadata.
2. Temporary storage management and verified restoration (code-complete; installed acceptance outstanding).
3. Incremental backups and optional verified duplicate cleanup.
4. Local processing infrastructure and resource-aware workers.
5. Timestamped local transcription and paired-audio handling.
6. Timestamped thumbnails, scrub-preview reuse and visual evidence.
7. Optional Google Gemini analysis of one explicitly selected tagged project.
8. Multi-recording Storyteller and editing assistance.

Continuous stability work, physical SD-card cleanup acceptance, signed updater setup and two-device Syncthing acceptance remain parallel release obligations; infrastructure alone does not mark them complete.
