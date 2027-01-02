# Kairix PIMP Light 0.6.13 — Development

## Changes since 0.6.12

- In **Processing**, check audio timing for one recording, then select **Prepare sample**. For longer clips, choose a starting point within the covered section. All displayed times refer to the recording.
- Review the waveform and choose **Play sample** to hear up to ten seconds of the selected track. You can cancel preparation or stop playback. Changing the offset or source clears the preview.
- FFprobe checks timing. FFmpeg prepares the sample locally in memory. Original files and queued requests stay unchanged. Light does not run transcription or automatically align paired files.

## 0.6.12

## Changes since 0.6.11

- In **Processing**, select **Check audio timing** for a single Library recording. See the stream, codec, sample rate, channels and coverage on the recording timeline.
- Embedded audio uses the start times in the file. Paired WAVs assume both recordings start together. Enter a known offset in milliseconds to adjust that assumption. For example, use `-500` if the WAV starts half a second earlier.
- Review any gaps and audio outside the recording. Cancel a running check or clear the check to discard the adjustment. Queueing saves a checked manual offset with the local request.
- Timing checks require FFprobe. They cannot confirm sync by listening to the files. Light includes no inference engine and leaves originals unchanged.

## 0.6.11

## Transcript audio

- In **Processing**, choose **Prefer paired WAV** or **Recording audio**. Check the source counts and, for a single selection, the audio filename.
- PIMP checks the whole selection before saving requests. If a paired WAV is unavailable, reconnect it, choose recording audio or turn off Transcript.
- Retry checks the saved audio identity. Queue a new request for a changed input or an older transcript job without an audio choice.
- Light can queue work and read compatible results. The scheduling tests use synthetic segments. No transcription engine ships in this build.

## Changes since 0.6.9

- Open **Processing → Recover saved analysis**. Select a returned project and choose **Review saved results** to see which transcripts and visual observations match your catalogue.
- Choose **Recover compatible results** to save matches locally. Already saved results are counted once. If a queue update was interrupted, use **Reconnect matching jobs**. Paused and cancelled jobs keep their state.
- Search recovered observations even when a recording is offline. Reconnect the recording to use timecode jumps.
- Recovery reads project metadata only. Original recordings, project files and pending verification are unchanged. Light does not generate new analysis.

## Changes since 0.6.8

- When opening PIMP, including after an update, see which startup step is running and how long it has taken. If the workspace cannot open, check the message and choose **Retry startup**.
- Job recovery, catalogue reads and thumbnail lookups run away from the Windows UI thread. The Library displays the first 60 cards and adds more as you scroll. Keyboard navigation, search and selection work across batches.
- **Settings → Diagnostics** includes startup timings in the copied summary.
- In **Processing**, choose transcript, visual observations or both for queued recordings. These options stay with the job. PIMP checks for compatible saved results on restart and labels historical results when the recording changes. Light contains no inference runtime.
- This update leaves pending verification and cleanup policies unchanged.

## Changes since 0.6.7

- **Archive → Review duplicate files** groups non-empty files with the same recorded size and SHA-256 at different paths. Searching a path keeps the other copies visible.
- Check availability, temporary storage marks, project evidence and paired audio. Use **View in Library** to locate the recording.
- **Verify selected copies** independently hashes 2–64 local files. The review shows the read estimate and progress. Cancel the check or leave Archive to stop.
- The result is temporary. Even verified copies may be needed by other projects. Review cannot merge, move or remove files and does not update Library verification evidence.

## Changes since 0.6.6

- **Library → Review pending** explains the latest scan, estimates stable file bytes and opens the file list without hashing. Copied diagnostics include aggregate reasons. Run **Rescan** to refresh counts from older builds.
- **Archive → Temporary storage** finds saved backup registrations for marked files. Filter offline files and jump to the backup job. Restore still applies to the registered generation.
- Compare each verified incremental generation with its recorded parent, including paths only present in the older backup. A renamed file appears under both paths.
- Re-verification checks the on-disk manifest before and after file hashes. Missing or substituted manifests require attention. Recovery leaves original media and cleanup permissions unchanged.

## Changes since 0.6.5

- **Archive → Backup jobs → Test restore to empty folder** now compares the backup manifest with the registered generation and verifies the files in a separate restore folder.
- Inspect the latest test report for missing paths, absolute paths, outside links and recognized relative paths matched to verified restored files. PIMP checks up to eight eligible top-level saved projects and reports incomplete coverage.
- Follow progress or cancel the test. Files already written remain in place, so retry in a fresh empty directory outside your media, projects, catalogue and backup store.
- Test playback separately with original media offline. The test leaves the project association, original files and cleanup permissions unchanged.

## Changes since 0.6.4

- In **Projects**, choose **Check archive dependencies** to see which recognized paths rely on another folder or a fixed location. Expand the findings to see matching project copies for known Master Bin links.
- This read-only check rereads the selected saved project and hashes eligible project copies again. **Review before archiving** still reuses previous matches when possible. Either check can be cancelled.
- A file match cannot prove that Premiere will open a restored project offline. Test playback separately. Project status, original media and cleanup permissions stay unchanged.

## Changes since 0.6.3

- Choose **Projects → Review before archiving** to check a project without marking it completed. The report distinguishes matched copies, linked files without a match, missing paths, unresolved dependencies and assignments to other active projects.
- Expand a finding to see the paths. Search long lists and jump to unmatched recordings in the Library. A missing match can mean the file was never collected, falls outside the scan limits or needs further verification.
- Open a saved finalization report after returning to a project. Older reports show unknown coverage until a new review. Completion and review never authorize cleanup or certify an independent archive.

## Changes since 0.6.2

- **Verify pending** checks stable files without current Deep evidence. It reads metadata throughout the Master Bin, reports bytes hashed and keeps unresolved cases visible. Newly discovered files retain their first Deep verification when registered.
- **Choose main Premiere project** lets you register a folder with multiple eligible saved projects. Change the choice in **Projects**. PIMP stores the choice on this device and leaves Premiere files untouched.
- The Library gives filenames two lines, separates recordings from their underlying file count, and groups scan actions beside the filters.

## Changes since 0.6.1

- PIMP can recognize a recording after it has moved several times within the Master Bin. The original saved Premiere path must be missing, and every recorded move must agree on the recording's identity and SHA-256. Conflicting or incomplete histories stay unresolved.
- An unavailable Master Bin clears current path matches from the saved-project view. Historical references stay separate. PIMP leaves Premiere files and source media unchanged.
- Windows packaging checks both dependency lockfiles, the configured updater public key and the product version inside each installer. Signed update checksums, downloads and manifests now use the same GitHub filename.

Use the manual installer until the signed update channel and a real installed upgrade have passed acceptance. Keep independent backups. Source removal remains disabled in ordinary builds.

## Earlier 0.6 features

0.6 adds manually initiated incremental Working Project backups. Complete schema-2 generation manifests reference immutable verified SHA-256 objects, so unchanged and renamed content can be reused without another project copy while changed and removed historical versions remain restorable. Portable project metadata, thumbnail/hover assets and compatible future extensions are included. Jobs expose durable progress, safe cancellation, interruption retry and generation history. Schema-1 full-copy backups remain supported.

The 0.6.1 Development correction retains flat DJI ingest and adds background metadata-first recovery of uniquely plausible moved recordings without requiring an unrelated full-library reread. Targeted hashes remain resource-governed and fail closed on ambiguity, changed files or incomplete scope. Ordinary new Premiere project folders can be registered from one stable primary `.prproj`; import membership no longer depends on complete timeline parsing. Device-local folder-date labels can be reformatted without renaming storage.

Explicit archive recovery can add archived metadata only when the current catalogue has no newer authority, and it can register a missing stable identity against an already present Master Bin destination after a final content and state recheck. No retention, pruning, destructive cleanup, cloud adapter or AI implementation is included.

The sections below retain the 0.5 foundation notes that 0.6 builds upon.

The 0.5 source milestone adds portable project recovery and non-destructive restoration from a registered, independently verified external-drive generation. **Restore to Master Bin** preserves stable media IDs and relative paths, stages outside the synchronized Master Bin, independently verifies SHA-256, atomically promotes without overwrite, records interruption/cancellation evidence, and leaves the external originals intact. Portable thumbnails and hover previews are restored when compatible; missing or conflicting derivatives are reported for review without undoing successful recording restores.

External registration now includes only recordings proven present in the verified generation. Recovery revalidates catalogue identity, paths, storage settings, portable metadata revision and concurrent edits immediately before commits. Unsupported portable schemas remain untouched. Project completion cannot be committed after cancellation.

Final 0.5 corrections separate missing-identity recovery from mutable metadata restoration, so unrelated catalogue activity no longer blocks a verified identity while newer edits and removals remain protected. Restore to Master Bin can also use the authorized returned-project folder directly. Native restore execution is single-flight with per-operation cancellation, immediate pre-promotion scope checks and accurate durable terminal states; registered restores avoid a redundant full-generation content pass while retaining independent per-recording verification.

Installed removable-drive, interruption, low-space and two-device acceptance remain open.

## Earlier Windows features

Ordinary builds keep ingest copy-only.

## What is working

- Responsive metadata-first SD-card and folder inventory with reviewable destination paths, preserved camera-package hierarchy and separate-root collision handling.
- Fast and Deep ingest modes. Both hash the exact protected source handle while writing same-filesystem staging, flush staged bytes and promote without overwrite; Deep additionally rereads and hashes the staged handle.
- Persistent background ingest jobs, interruption recovery, immediate provisional metadata editing and safe completed-history clearing.
- Library browsing, search, sorting, tags, notes, favourites, project assignment and selective integrity verification.
- Logical video/audio recording association while retaining both immutable physical files.
- Shared static thumbnails and hover-scrub derivatives, bounded background preparation, configurable hold frames and responsive thumbnail sizing.
- Clip Viewer playback with validated local proxy generation for unsupported media.
- COPY-only native Windows drag-and-drop to Explorer and compatible hosts, plus manual Premiere manifest export.
- Read-only Premiere project indexing with explicit unknown/historical evidence; no undocumented project-file modification.
- Portable append-only catalogue events and synchronized regenerable derivatives designed for eventual Syncthing delivery.
- Project backup jobs with staged no-overwrite copying, SHA-256 manifests, re-verification and restore testing to an independent empty folder.
- Manual public update discovery through permanent GitHub Releases, including version comparison, release notes, build identity and checksum guidance when signed updating is unavailable.
- Fail-fast release verification that stops packaging/publication after any mandatory command failure and validates FFmpeg, FFprobe, H.264 and H.265 fixture support before media tests.
- Cancellable root/catalogue-scoped media availability checks outside shared locks, with settings/catalogue invalidation, confirmed-missing versus inaccessible-storage handling, pause/cancellation support and Background Operations progress.
- Device-local intentional temporary-storage markers for recordings and folders without removing catalogue records, metadata, verification history or shared derivatives.
- Bounded automatic discovery of compatible returned-project manifests, including changed Working Projects roots/folder names, with conflict-safe stable-ID reassociation.
- Library filters distinguish current imports, timeline use and manual assignments across paired files. A current import can establish membership even when timeline coverage is partial.

## Safety and recovery changes

Ingest hashes and file identity now come from the actual open source and staging handles. The staging identity is carried through atomic promotion and checked again before catalogue registration. Duplicate verification uses the same handle-bound reasoning. The isolated cleanup-acceptance build now requires an independently stored app-local fixture trust record, and deletion observation distinguishes confirmed absence from permission, device and other indeterminate failures.

These cleanup corrections do not enable production deletion. The ordinary application contains no executable source-removal path.

## Important limitations

- Production SD-card/source deletion remains disabled pending physical removable-media acceptance and a separate activation review.
- Full automatic project finalization is not implemented.
- Returned-project discovery reconnects project identities and local paths. Recovery and restoration still need installed-device acceptance.
- AI analysis and Storyteller functionality are not implemented.
- The Premiere companion proof has automated interchange coverage but has not completed broad installed Premiere acceptance.
- Real two-device Syncthing, production-camera/card, large-library installed performance and complete production-codec acceptance remain open.
- Installers are not Authenticode signed and may trigger Windows SmartScreen.
- Signed automatic updating is unavailable unless the protected updater public key and signing secrets are genuinely provisioned and an installed A-to-B update is accepted. Manual release discovery remains available.
- While PIMP is open, periodic checks refresh saved Premiere indexes in bounded batches. Stale snapshots cannot establish current usage. Large projects and unstable saves still require installed testing.
- The previously reported small black-window freeze has not been reproduced; the availability lock boundary and diagnostics improved, but no root-cause fix is claimed.

Install only from the [official GitHub Releases page](https://github.com/Dubcodes/kairix-pimp/releases). Compare the installer against `SHA256SUMS.txt` and confirm `BUILD-INFO.txt` names the expected source commit before running it.
