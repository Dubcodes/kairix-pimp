# Development status

This page records current progress and acceptance gaps. Product requirements remain authoritative in `PROJECT_BRIEF.md`, `PRODUCT_WORKFLOW_REQUIREMENTS.md`, `DOMAIN_RULES.md` and the roadmap.

## Current milestone

Project finalization and UI refinement, based on public `v0.4.0`.

Completed checkpoints in this milestone:

- Persistent completed/reopened project state, explicitly separate from archive verification.
- Bounded changed-file reindexing for previously indexed saved Premiere projects.
- Content-SHA-256 matching of project-local collected media, with unresolved/missing/shared-media reporting.
- Schema-1 portable project metadata and idempotent restoration of matching stable media records.
- Compact Ingest controls and unobstructed Library scrub surfaces.
- Permanent UI/UX standards and shared motion tokens.

## Partial or unaccepted functionality

- Finalization produces review evidence; it does not yet prove a self-contained independently verified archive.
- Automatic reindexing is bounded to previously indexed projects. Newly discovered project files still require Project inventory.
- Portable restoration enriches an existing stable ID/hash match; it does not register absent Master Bin media from an archive copy.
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
2. Temporary storage management and verified restoration.
3. Incremental backups and optional verified duplicate cleanup.
4. Local processing infrastructure and resource-aware workers.
5. Timestamped local transcription and paired-audio handling.
6. Timestamped thumbnails, scrub-preview reuse and visual evidence.
7. Optional Google Gemini analysis of one explicitly selected tagged project.
8. Multi-recording Storyteller and editing assistance.

Continuous stability work, physical SD-card cleanup acceptance, signed updater setup and two-device Syncthing acceptance remain parallel release obligations; infrastructure alone does not mark them complete.
