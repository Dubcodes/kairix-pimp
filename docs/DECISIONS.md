# Decision log

Known early decisions predate this log; their original dates were not recorded. They are recorded here on 2026-10-22 without inventing historical dates.

## ADR-001 — Tauri desktop shell

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** PIMP needs a desktop UI with restricted native filesystem/process access and future platform options.
- **Options:** Tauri 2; Electron; a browser-only application.
- **Decision:** Tauri 2 with React/TypeScript and a small Rust host.
- **Rationale:** Smaller runtime distribution and explicit capability/command boundaries while keeping a mature UI layer.
- **Consequences:** Rust/MSVC/WebView prerequisites are required for native Windows verification; browser builds do not verify the host.

## ADR-002 — Syncthing remains external

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** Files already move between devices with Syncthing.
- **Options:** Build synchronization; embed Syncthing; remain a companion.
- **Decision:** Use Syncthing as the only synchronization engine; optional REST access is read-only status information.
- **Rationale:** Avoids a second distributed system and preserves offline operation.
- **Consequences:** PIMP must tolerate eventual delivery, conflicts, temporary files, and different local roots.

## ADR-003 — Portable event metadata, local search projection

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** Synchronizing a live SQLite database is unsafe.
- **Options:** Shared SQLite; mutable per-item sidecars; per-device append-only events plus a derived projection.
- **Decision:** Synchronize portable append-only JSONL events partitioned by device; rebuild local SQLite/FTS projections.
- **Rationale:** Minimizes same-file write conflicts and makes duplicate delivery/replay tractable.
- **Consequences:** Projection, compaction, migration, and conflict UX are required; SQLite is disposable.

## ADR-004 — Shared Light/Full formats with isolated AI

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** A small non-AI installer and richer optional local analysis must interoperate.
- **Options:** Separate products/schemas; one build with all AI dependencies; shared app with optional worker.
- **Decision:** Light and Full share catalogue/project schemas; Full adds process-isolated optional workers.
- **Rationale:** Prevents format fragmentation and keeps ordinary workflows independent of AI.
- **Consequences:** Packaging must prove Light excludes models and inference runtimes.

## ADR-005 — Windows-first, portable boundaries

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** Premiere and the initial environment prioritize Windows, but future platforms are required.
- **Options:** Windows-only implementation; lowest-common-denominator implementation; Windows-first adapters with portable core.
- **Decision:** Validate Windows first while keeping core records/rules platform-neutral and OS behavior behind adapters.
- **Rationale:** Delivers the primary workflow without embedding Windows paths or APIs in domain state.
- **Consequences:** Linux/macOS remain unverified until later platform-specific testing.

## ADR-006 — Verified ingest and immutable originals

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Superseded by ADR-086 for selectable Fast/Deep verification; staging, no-overwrite promotion, source consistency, and Deep verification requirements retained
- **Context:** Production footage loss is unacceptable.
- **Options:** Fast unchecked copy; post-copy spot checking; temporary copy with independent checksums and atomic promotion.
- **Decision:** Preserve sources; copy to a sibling temporary file, independently hash source/destination, then atomically promote without overwrite.
- **Rationale:** Reliability is more important than peak throughput.
- **Consequences:** Ingest takes extra I/O and must expose progress/cancellation.

## ADR-007 — Date organization modes and provenance

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** A batch may need one ingest date or per-file capture dates, which may be absent or wrong.
- **Options:** One implicit policy; editable arbitrary folder; two explicit remembered modes.
- **Decision:** Expose exactly **Use today's date** and **Use original file dates**, while retaining ingest and original-date provenance/timezone.
- **Rationale:** Keeps the common choice clear without losing evidence.
- **Consequences:** Invalid/ambiguous dates require visible fallback handling.

## ADR-008 — Project-local manifests and many-to-many assignments

- **Recorded:** 2026-10-22 (original decision date not recorded)
- **Status:** Accepted
- **Context:** Clips may serve multiple edits whose absolute working paths differ by device.
- **Options:** Single project field; central-only assignment; stable project IDs plus project-local manifest.
- **Decision:** Store `projectIds[]` on projected media and an atomic `.pimp-project.json` in each working project.
- **Rationale:** Supports portable many-to-many relationships without disturbing existing assets.
- **Consequences:** Cleanup must aggregate references across every active project.

## ADR-009 — Common searchable combo-box control

- **Date:** 2026-10-22
- **Status:** Accepted
- **Context:** Browser prompts and page-specific dropdowns cannot provide accessible, searchable, stable-ID selection at scale.
- **Options:** Custom behavior per page; a large visual framework; Downshift; React Aria; Ariakit headless combobox.
- **Decision:** Build one Kairix-styled `SearchableComboBox` on Ariakit, supporting single/multiple selection and explicit creation.
- **Rationale:** Ariakit provides maintained WAI-ARIA behavior, keyboard/focus handling, and portal/edge-aware positioning without imposing a UI framework. Kairix retains filtering and data semantics.
- **Consequences:** `@ariakit/react` is a production dependency; UI tests cover the shared contract. Rendering is capped at 100 filtered options, so users narrow very large lists by typing; true windowed virtualization can be added if measured data sizes require it.

## ADR-010 — Direct Master Bin editing workflow

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Projects reference footage directly from Master Bin by default. PIMP leaves existing project directories intact and relies on Premiere's normal user-managed drive-path relinking between computers until a tested UXP extension exists.

## ADR-011 — Temporary ingest-date overrides

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Today, Yesterday and Choose date are request-scoped overrides. They do not become a third persistent organization mode or modify the remembered two-mode preference.

## ADR-012 — Configurable catalogue with migration lock

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Shared metadata may live under `Master Bin/.pimp` or at an explicit shared path. Once initialized, the native host rejects location changes until a verified migration workflow exists rather than silently abandoning data.

## ADR-013 — Discovery and future location-aware records

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** The initial host performs stable-file reconciliation periodically and on demand without moving external copies. A notification watcher, multiple physical locations, independent availability/verification state, offline Cathy records, system theme and optional grid/list layout remain compatible future extensions rather than claims of current implementation.

## ADR-014 — Schema-2 causal event authority

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Per-device schema-2 JSONL streams are the sole authoritative catalogue metadata. Envelopes carry event/device IDs, monotonic device sequence, observed sequence vector and typed payload. Tags and project memberships use causal add/remove events; concurrent scalar writes are retained as conflicts. Wall-clock time is informational only.
- **Consequences:** The native projection is rebuilt from events. `catalogue.json` becomes a retained legacy input after idempotent migration. Conflict resolution UI and eventual compaction remain separate work.

## ADR-015 — Migration without destructive conversion

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Existing snapshots become deterministic bootstrap events while their original bytes and a recovery backup remain intact. V1 TypeScript and Rust envelopes are adapted during replay; newer unsupported records are reported and untouched.
- **Consequences:** Migration can be restarted safely and preserves IDs and final snapshot metadata. Damaged snapshots stop migration instead of creating an empty library.

## ADR-016 — Private same-filesystem ingest staging

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Native ingest stages in a device-owned hidden sibling of Master Bin, never inside the synchronized tree. A small local journal identifies owned incomplete work. Verified files are promoted using an OS no-replace operation.
- **Consequences:** A Master Bin whose parent cannot host private staging fails closed. Journals recover abandoned staging but do not yet resume byte ranges.

## ADR-017 — Conservative evidence-based discovery

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** External files require repeated unchanged observations spanning at least 15 seconds before hashing and registration. Existing paths are not permanently skipped; changed evidence triggers revalidation and review.
- **Consequences:** Discovery intentionally has latency and still cannot prove an external producer has closed a file. A watcher or Syncthing completion signal may strengthen this later.

## ADR-018 — Portable thumbnail references and generated manifests

- **Date:** 2026-10-22
- **Status:** Accepted
- **Decision:** Catalogue thumbnail values are cache-relative filenames resolved beneath the configured local cache. Project manifests are portable generated projections; incompatible existing identities are rejected rather than overwritten.
- **Consequences:** Absolute legacy thumbnail paths are reduced to safe cache references. Cache-budget eviction and field-level project conflict UX remain deferred.

## ADR-019 — DCM naming and configurable date presentation

- **Date:** 2026-10-23
- **Status:** Accepted
- **Decision:** Use **DCM Master Bin** as the product term and default root-folder name. Retain the two organization modes, use `yyyymmdd` (an alias of `yyyyMMdd`) for new installations, validate date/time tokens as a filename, and never rename existing date folders when that preference changes. Existing settings without the preference retain `yyyy-MM-dd`.
- **Consequences:** Date formatting is presentation/configuration work, not a migration of existing media paths.

## ADR-020 — Durable ingest intent metadata

- **Date:** 2026-10-23
- **Status:** Accepted
- **Decision:** Ingest jobs may carry tags, project assignments, descriptions and favourites. Queued/incomplete intent is persisted independently and survives retry; it becomes catalogue metadata only after verified promotion. Do not impose a rigid tag-count cap.
- **Consequences:** The persistent job schema needs versioned intent fields and must not expose an incomplete item as committed media.

## ADR-021 — Direct Premiere layout and explicit project collection

- **Date:** 2026-10-23
- **Status:** Accepted
- **Decision:** Premiere edits directly from DCM Master Bin, with dated bins and an optional virtual Audio grouping. A collected `.prproj` inside DCM Content becomes the authoritative editing project for the existing stable project ID only after an explicit verified collection workflow; file presence alone does not imply collection.
- **Consequences:** Collection needs a state event, identity validation, dependency verification and rollback-safe archive construction.

## ADR-022 — Verification-gated, recoverable cleanup

- **Date:** 2026-10-23
- **Status:** Partially superseded by ADR-086 for explicitly authorized SD-card cleanup; Master Bin/archive cleanup requirements retained
- **Decision:** Cleanup automation is future, opt-in and disabled by default. Eligibility requires successful finalization verification, per-file protection and cross-project reference checks. Removal first uses recoverable quarantine; Syncthing replicas do not count as backups.
- **Consequences:** No deletion behavior is added in the reliability milestone. Later purge requires separate authorization and retention policy.

## ADR-023 — Searchable completed-project records and persistent jobs

- **Date:** 2026-10-23
- **Status:** Accepted
- **Decision:** Keep completed projects as lightweight searchable catalogue records and give each portable local archive its stable project identity and media manifest. Public-link and YouTube metadata remain deferred. Long-running work uses a persistent job-manager pattern, implemented first for ingest.
- **Consequences:** Project history remains usable when archive media is offline; job persistence must distinguish intent, progress, committed effects and retryable enrichment.

## ADR-024 — Device-local persistent ingest queue

- **Date:** 2026-10-24
- **Status:** Accepted
- **Decision:** Native ingest is coordinated by a versioned device-local job store and a bounded single worker. Jobs persist stable source/destination plans, progress, errors and provisional metadata. Copying, hashing and probing occur outside the catalogue write mutex; only verified registration and authoritative event persistence use it. Pause is supported between files. Startup marks active work interrupted and requires explicit retry rather than assuming removable media is present.
- **Consequences:** Completed files form safe retry checkpoints, but partial-file byte offsets are not resumed. Operation journals remain the ownership and crash-recovery record for staging and promotion. Queue state and file availability are not synchronized through Syncthing.

## ADR-025 — Unsigned beta packaging and constrained Windows file actions

- **Date:** 2026-10-25
- **Status:** Accepted
- **Decision:** CI builds unsigned MSI and NSIS artifacts identified by version and commit. Versioned beta tags may publish prereleases only after review and merge. FFmpeg/FFprobe remain optional PATH-based tools for this beta. Reveal/open/copy UI actions accept only catalogue media IDs and resolve an existing path canonically beneath Master Bin in the native host.
- **Consequences:** SmartScreen warnings and optional-media-tool limitations are explicit. The UI receives no arbitrary shell or filesystem capability. Signing, installer upgrades and bundled third-party media binaries remain later release work.

## ADR-026 — Recovery-safe job retention and package-coherent planning

- **Date:** 2026-10-26
- **Status:** Accepted
- **Decision:** Automatically bound only fully completed ingest jobs with no pending metadata or recovery evidence. Failed, cancelled, interrupted and otherwise recoverable jobs remain until a future explicit user-authorized discard operation exists. When separately selected roots would collide, retain deterministic source-root identity in the planned relative path. In original-file mode, detected camera packages use their earliest available member modification time as one package date; independent files continue to use their own times.
- **Consequences:** Repeated failures can grow the local job store until the user has an explicit discard control, but retry intent and evidence are never silently lost. Package sidecars stay with their media, and pre-copy path previews match queued path planning.

## ADR-027 — Device-local desktop shell preferences

- **Date:** 2026-10-26
- **Status:** Accepted
- **Decision:** Close-to-tray defaults on for new devices, but the close event is intercepted only after native tray creation succeeds. Show restores the existing single instance; Quit exits without deleting durable job state. Appearance, density, startup page, update-check intent and launch-at-login remain device-local settings. External support links use a fixed native destination allowlist. The supported beta installer is per-user NSIS; MSI remains a compatibility artifact and another installation scope is never silently removed.
- **Why:** Background ingest/discovery must survive an ordinary window close without making PIMP inaccessible, synced metadata must not acquire machine preferences, web content must not gain arbitrary URL-opening authority, and upgrade cleanup must preserve user data and explicit control.
- **Consequences:** Tray behavior still requires installed-Windows acceptance, and users with both early MSI and NSIS installations follow the documented verify-then-uninstall migration.

## ADR-028 — Fail-closed signed Beta update channel

- **Date:** 2026-10-26
- **Status:** Superseded by ADR-070 for channel naming and version policy; signature and fail-closed requirements retained
- **Decision:** In-app updates use only the official Tauri 2 updater, an embedded minisign public key and the fixed HTTPS `beta-channel/latest.json` release asset. Only reviewed beta tags with protected signing secrets may publish that manifest and signed NSIS updater payload. Beta builds use a numeric SemVer prerelease component (for example `0.1.1-1`) so the same version remains valid for Windows MSI packaging; the release channel remains explicitly Beta. The application blocks installation during active ingest. Missing key configuration is an actionable unavailable state, never “up to date.”
- **Release-candidate clarification:** The host now owns an update-installation gate. It atomically checks durable job state before installation and prevents start, resume or retry until the updater returns or restarts the process. Public-key syntax is validated in the native configuration response. Version `0.1.1-4` is a completed-ingest and preview-cache correction candidate; it is not evidence of a completed signed upgrade.
- **Consequences:** The source and CI foundation are complete, but in-app installation remains provisionally disabled until the release owner provisions the protected private key/password and matching public repository variable. Manual per-user NSIS installation remains supported.

## ADR-029 — Serialized device settings and tray-gated autostart

- **Date:** 2026-10-26
- **Status:** Accepted
- **Decision:** The desktop serializes every accepted immediate preference write and applies a native response only when it belongs to the newest local revision. Failed latest writes remain visibly retryable, pending writes warn before ordinary WebView unload, and explicit interface reload waits for the queue. Windows `--minimized` startup hides the main window only when native tray construction succeeded.
- **Consequences:** Rapid theme, density, tray, startup-page and update-check changes remain ordered without stale UI rollback. Configuration form values still use explicit save to avoid excessive writes. If tray creation fails during autostart, PIMP remains visible and logs the fallback instead of becoming inaccessible.

## ADR-030 — Derived external-audio grouping

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Treat exactly one same-directory, case-insensitive same-stem WAV beside exactly one MP4/MOV/M4V as attached audio. Multiple video containers or multiple WAV candidates remain unpaired. The relationship remains a deterministic catalogue projection rather than a synchronized event. The Library hides the attached WAV card by default, but searches and logical operations include both physical records; a device-local setting may expose every card.
- **Consequences:** Late Syncthing arrivals pair on the next catalogue replay without metadata mutation or duplicate records. Ambiguous or unmatched WAV files remain independent. There is no manual override yet; adding one requires a reversible, convergent representation.

## ADR-031 — Windows GUI lifecycle and Shell selection

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Release Windows executables use the GUI subsystem and release-only FFmpeg/FFprobe processes use `CREATE_NO_WINDOW`; debug builds retain consoles. All application restore triggers share show, unminimize and supported focus-request behavior with diagnostic logging and taskbar-attention fallback. File reveal uses `SHOpenFolderAndSelectItems` after media-ID lookup and canonical Master Bin containment.
- **Consequences:** Installed launches no longer require an attached console, special-character paths avoid `explorer.exe` quoting ambiguity, and foreground restrictions remain governed by Windows rather than bypassed. Installed NSIS acceptance is still required to verify actual shell behavior.

## ADR-032 — Reconcile duplicate registrations during deterministic replay

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Keep UUID registration IDs and historic append-only events. When offline devices independently register the same normalized Master Bin relative path with the same SHA-256, deterministic causal order selects the canonical historic ID and replay aliases the others. Hash equality at different paths never merges records; path equality with different hashes produces a conflict.
- **Consequences:** Existing metadata and project references survive without log migration, and all replicas converge. The canonical ID is not content-derived and aliases are rebuilt projections rather than new shared mutable state.

## ADR-033 — Authorize project roots and retry manifest projections

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Project creation/adoption is restricted to canonically contained folders beneath the configured Working Projects root. Catalogue events remain authoritative; compatible manifest projection preserves unknown fields and failures enter a device-local durable retry queue.
- **Consequences:** Temporary project-drive failure is reported as partial success and recovers without duplicate catalogue events. External folders require a future separate authorization workflow.

## ADR-034 — Serialize and write-ahead project-manifest projection

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Use one narrow device-local manifest transaction mutex for Library reconciliation, metadata-driven projection and project creation. Persist retry intent before an authoritative event append, release the catalogue mutex before manifest filesystem work, and clear intent only after the manifest and retry-state replacement are durable. A pending project creation also records its authorized local directory so restart can repair a folder mapping after registration. Identical retry state and compatible manifests are not rewritten.
- **Consequences:** Concurrent refreshes cannot replace newer retry evidence, and a crash after catalogue append leaves a replayable intent. A failed project event append creates no new manifest or folder mapping and never deletes the selected directory. Manifest I/O may briefly serialize another manifest operation, but it does not hold the catalogue write lock or block unrelated ingest copying.

## ADR-035 — Keep Library organization local and logical recordings explicit

- **Date:** 2026-10-27
- **Status:** Accepted
- **Decision:** Persist sidebar collapse, folder sort mode and custom folder order as device settings. Folder ordering is a view projection only. A hidden attached WAV contributes its tags, projects and search fields to the grouped video and logical counts, while selecting the separately displayed WAV intentionally targets only that physical record. Unicode path matching uses locale-independent lowercase conversion without silently composing or decomposing filenames.
- **Consequences:** Users may organize large Libraries without changing Master Bin layout or synchronized events. Paired bulk operations remain explicit two-record updates, projects and folders avoid double counts, and distinct Unicode filenames are not guessed to be equivalent.

## ADR-036 — Recover project identity before allocation

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Before allocating a project UUID, compare the selected authorized directory with device-local project-path mappings, durable manifest retry records and any compatible existing manifest. Reuse the single established identity and skip a duplicate authoritative upsert when it already exists; reject multiple identities. On catalogue refresh, inspect compatible manifests for semantic drift and durably reconcile only those that differ, including media IDs canonicalized by path-plus-hash replay.
- **Consequences:** Retrying a partially completed Create operation cannot register one folder twice. Historical event streams remain untouched, incompatible manifests remain protected, and ordinary unchanged Library refreshes perform no manifest or retry-state replacement.

## ADR-037 — Inventory project folders without interpreting Premiere internals

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Inventory only files beneath the canonically authorized device-local project path, preserving relative paths and basic filesystem metadata without content hashing. Categorize by folder and extension, exclude auto-save locations from deterministic main `.prproj` selection, and expose only project-ID/relative-path reveal operations. Linked Master Bin media remains an assignment projection and is never copied or deleted by the workspace.
- **Consequences:** Existing projects become navigable without modifying assets or relying on undocumented Premiere formats. Folder scans may still be expensive for exceptionally large projects and require installed-drive acceptance and future bounded progress/cancellation if profiling demonstrates a need.

## ADR-038 — Supersede project inventory views and bound native walks

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Every project inventory request carries an in-memory UI generation and is accepted only while its project and generation remain current. Switching projects, returning to the index, or starting another refresh supersedes earlier results without claiming to cancel their underlying blocking filesystem walk. Native inventory remains read-only, does not follow links or hash assets, and fails clearly after 100,000 files or 64 hierarchy levels.
- **Consequences:** Late successes and failures cannot replace another project's status, while an already-running OS walk may finish harmlessly in the blocking worker pool. Very large projects require narrower roots or a future cooperatively cancellable streaming inventory design.

## ADR-039 — Lazy fingerprinted hover previews in the device-local cache

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Generate 1–16 low-resolution JPEG samples only after an eligible local video thumbnail is hovered. One native mutex bounds FFmpeg generation to a single job, while pointer movement selects already-decoded frame images without spawning processes. Cache identity includes media ID, authoritative SHA-256 and current local size/modified evidence; entries live below the configured device-local thumbnail cache, are validated before loading and are evicted oldest-first to a separate configurable preview budget.
- **Consequences:** Preview frames persist across restarts and regenerate after source-evidence changes without touching Master Bin or synchronized journals. Reduced-motion users receive the static thumbnail. A failed, offline or unsupported source leaves the static thumbnail, and preview generation never runs for the whole Library at startup.

## ADR-040 — Batch validated thumbnail sources and defer image decoding

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Resolve all requested catalogue thumbnail references in one native command per catalogue revision, validating the expected media-ID filename and canonical cache containment once before returning local asset URLs. Library cards use an IntersectionObserver margin plus browser-native lazy/async image decoding instead of invoking a catalogue replay and Base64 transfer per card. If a near-visible available video has no valid static image, request one fingerprint-keyed canonical cache generation and share its source with every workspace.
- **Consequences:** A 700-record Library performs one lightweight thumbnail-source lookup rather than hundreds of native catalogue loads and large IPC payloads. Existing cached cards outside the viewport retain placeholders until near view; genuinely missing near-visible images no longer wait behind catalogue-order enrichment, and hover preparation waits for the static result. The request cache is bounded and retains failures for that source fingerprint to prevent remount retry loops. The grid itself is still not virtualized; installed performance measurement remains required.

## ADR-041 — Seed durable ingest metadata without replacing file edits

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Accept normalized batch tags in the existing ingest request and seed them into each eligible video, audio and image file's durable provisional metadata with the existing edited-field marker. Camera support and unknown sidecar files receive no catalogue metadata. Later per-file edits submit the complete merged tag list through the existing durable metadata command.
- **Consequences:** Batch intent survives pause, retry and restart and reaches verified video/WAV registrations without a new synchronized event type. Copy remains the only ingest mode. Source cleanup remains disabled until a separately reviewed whole-batch verification, source-revalidation, package grouping, explicit confirmation and interrupted-cleanup journal are implemented.

## ADR-042 — Preflight updater availability and separate manual channels

- **Date:** 2026-10-28
- **Status:** Accepted
- **Decision:** Load native updater configuration before automatic or manual checking. Missing or invalid signing configuration is a stable **Automatic updates not configured** state and never invokes the network updater. GitHub Actions test builds, GitHub Releases and the official project website are distinct fixed native-allowlisted destinations.
- **Consequences:** Unconfigured builds no longer flicker through a misleading check or claim to be current. Test artifacts remain clearly separate from public releases, and signing verification is not weakened. Signed installation remains blocked until protected keys are provisioned and accepted through the existing Beta channel.

## ADR-043 — Clear only revalidated finalized ingest history

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Present queued/copying/verifying jobs as Active, fully finalized jobs as collapsed Completed history, and every paused/interrupted/failed/cancelled or unresolved-completed job as Needs attention. Individual and bulk clear operations re-read the durable store under its mutex and reject inventory issues, failures, incomplete/error files, pending metadata and matching recovery journals.
- **Consequences:** The header no longer calls retained history active work. Clearing removes only eligible device-local JSON history and emits the updated list; media, catalogue events, source files and staging evidence are outside the operation. Automatic bounded pruning uses the same conservative finalization predicate.

## ADR-044 — Bound preview requests and serialize cache clearing

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Retain at most eight in-flight or completed preview requests in a frontend LRU, deduplicate identical keys, reject additional work while all slots are pending, and invalidate every promise/result with a generation epoch when clearing. Native cache clearing takes the same mutex as generation before inspecting or removing cache-owned directories.
- **Consequences:** Base64 frames cannot accumulate without bound, rapid card movement cannot enqueue unlimited FFmpeg work, and active temporary directories are never deleted underneath FFmpeg. Clearing may wait for current generation and the UI communicates that wait; Master Bin paths are never part of cache removal.

## ADR-045 — Separate development, manual release and signed-update trust boundaries

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Pull requests produce keyless, unsigned, short-lived Windows artifacts. A protected manual-release workflow may publish permanent unsigned prereleases from current reviewed `main` without private credentials and embeds the validated repository-level updater public key only when configured. A separate `beta-release` workflow receives the private key, accepts only an existing prerelease whose commit is reachable from `main`, independently verifies the Tauri signature and publishes the fixed channel manifest only after its versioned payload exists.
- **Consequences:** Missing signing secrets no longer block public downloads, untrusted changes cannot publish an approved update, and the bootstrap installer and subsequent updater payload share one explicit public key. Tauri payload signing does not claim Authenticode signing. Automatic updates remain unverified until a real installed higher-version upgrade succeeds.

## ADR-046 — Use emitted preview timestamps and release card-owned frames

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Keep bounded FPS sampling, append FFmpeg `showinfo`, and store each emitted frame's reported PTS in a version-2 preview manifest. Library cards release their preview object when hover ends or they leave the active viewport; the shared eight-entry request cache and size-limited disk cache remain the reuse layers.
- **Consequences:** Timecodes follow actual output cadence, including non-zero PTS, and old manifests with assumed positions regenerate safely under a new fingerprint. Sequentially hovering mounted cards no longer leaves an unbounded Base64 collection in component state, while revisiting a valid disk entry does not rerun FFmpeg.

## ADR-047 — Select hold frames from actual device-local preview samples

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Store the thumbnail hold-frame choice in device settings and map fixed percentages to the nearest timestamp actually reported in the version-2 preview manifest. Store at most 500 per-media last-hover ratios in device-local WebView storage; never publish this presentation state into catalogue events. A card may retain its preview while near the viewport so the configured hold frame remains visible, but the existing observer releases it when distant.
- **Consequences:** Changing the setting updates mounted cards without touching source media or catalogue identity. Nonzero timestamps and variable cadence use real cached samples, missing/offline/corrupt previews fall back to the ordinary thumbnail, and bounded last-hover persistence does not create synchronized metadata churn.

## ADR-048 — Prioritize preview work and budget RAM by bytes

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Route preview work through one 64-entry, single-active frontend priority queue ordered hover, visible, nearby, then optional idle. Optional offscreen preparation first passes through a separate bounded, serial browser-idle gate and is deferred again on pointer interaction; it does not enter the generation queue merely because a card is offscreen. Do not terminate an active FFmpeg process; the highest priority work runs next. A native preparation command validates or generates the fingerprinted disk entry without encoding or transferring Base64 frames and refuses background generation while ingest is active. The frontend LRU uses a conservative approximate byte count and configurable automatic/64/128/256/512 MB allowance instead of a fixed clip count.
- **Consequences:** Prepared disk frames persist across restarts while only visible or explicitly hovered frames consume the bounded RAM allowance. Queue, RAM and disk status are device-local diagnostics. Idle preparation starts one item per browser idle opportunity, the queue drops or supersedes low-priority work when saturated, scrolling never launches unbounded FFmpeg processes, and installed CPU/disk/latency acceptance remains required.

## ADR-049 — Start Premiere UXP integration with explicit manifest handoff

- **Date:** 2026-10-29
- **Status:** Accepted
- **Decision:** Package the Premiere Companion separately and begin with a user-selected schema-1 JSON manifest rather than a persistent local network service. The native exporter resolves only explicit known media IDs beneath canonical Master Bin, includes selected attached audio, refuses overwrite, and exposes no arbitrary filesystem command. The UXP panel requests access only to that file, uses supported Premiere 25.6 APIs, reconciles existing media paths and never reads `.prproj` internals.
- **Consequences:** Desktop PIMP remains independent of the plugin and no authentication/listening service is needed. Manifest selection is an explicit user step. Automated validation proves the interchange boundary, but `.ccx` packaging and real Premiere imports remain unverified until UXP Developer Tool and installed-project acceptance are completed.

## ADR-050 — Verify provider-neutral backups before cloud handoff

- **Date:** 2026-10-29
- **Status:** Accepted
- **Reviewed:** 2026-10-30 after focused review of the available reverse-engineered Degoo client and the inconclusive disposable-account browser transfer.
- **Decision:** Back up complete registered Working Project folders through a persistent device-local job, same-destination-volume staging, source-consistency checks, atomic no-overwrite promotion and a portable SHA-256 manifest. Record destination volume identity separately from its drive letter. Treat upload acknowledgement, listings and provider metadata as verification-pending until every remote object can be independently read through a supported interface and matched to the manifest. Use only documented provider interfaces or explicit written provider authorization. Degoo remains a manual official-browser handoff while no suitable public API exists; private web endpoints, browser-fingerprint impersonation, retained browser sessions and browser automation are not production integration mechanisms.
- **Consequences:** External-drive copies can be retried and independently restored without modifying sources. The manifest remains provider-neutral and excludes credentials/device paths. The reviewed community Degoo client is evidence of a historic private protocol only and its code is not copied; any future native adapter needs provider authorization, OS credential storage, resumable/idempotent transfer semantics, independent restored-byte SHA-256 verification, Windows acceptance and a separate license/security review. Backup evidence does not imply Premiere collection completeness or cleanup eligibility, and no deletion operation exists.

## ADR-051 — Coordinate update installation and suppress unchanged scan evidence

- **Date:** 2026-10-30
- **Status:** Accepted
- **Decision:** Use one short-lived native coordinator for update authorization and critical filesystem-operation permits. Installation checks durable ingest and active backup state plus permits for scan, integrity verification, backup/restore work, enrichment, preview generation/preparation and cache clearing; new conflicting work fails closed after authorization. Keep long work outside the coordinator mutex. Run discovery traversal/hashing on a blocking worker and stream entries. A full scan still hashes every eligible known file but appends `media.evidence-observed` only when this device's size, timestamp, SHA-256 or review state changes, with a second equality check against the latest projection before append. Updater checks/installations are single-flight, and failed checks/downloads clear their resource so retry starts from a fresh signed manifest.
- **Consequences:** Update installation cannot race into named recoverable filesystem work, stale updater objects cannot be installed after a failed check, and repeated unchanged full scans no longer grow synchronized event streams. Total scan work remains proportional to files/hashes requested, event replay remains authoritative, and automatic updates remain unverified until protected keys are provisioned and a real installed Windows version-to-version acceptance pass succeeds.

## ADR-052 — Freeze ingest approval and verify global duplicates locally

- **Date:** 2026-10-30
- **Status:** Accepted
- **Decision:** Persist a device-local approved plan at inventory time and require its opaque UUID when creating a job. Record exact sources, snapshots, SHA-256 and planned destinations; reject changed plans/sources and never rebuild the selection at start. Use catalogue hash/size only to locate global duplicate candidates, then freshly resolve, snapshot and SHA-256 a local Master Bin copy before skipping. Reserve content hashes across active jobs. Keep an explicit second-copy override. Build the SD Card Grabber as a filtered MP4/WAV entry point into this same ingest pipeline, with Windows removable-volume identity separate from drive letter and manual folder fallback.
- **Consequences:** A card can be rescanned under another date/name without copying verified existing content, while remote catalogue knowledge cannot cause footage loss. Scanning performs one bounded source hash per included file and candidate verification reads, trading deliberate card I/O for dependable duplicate decisions. Approved plans and device identities remain local; authoritative event schemas do not change. Cleanup remains disabled.

## ADR-053 — Serialize cancellable removable-media inventory off the event thread

- **Date:** 2026-11-04
- **Status:** Accepted
- **Decision:** Run traversal, chunked SHA-256 and duplicate inspection in one serialized Tauri blocking worker identified by a UI-generated operation ID. A newer request cancels the prior operation; cancellation is checked between entries and every hash chunk. Publish stage, item and byte progress through a typed Background Operations contract. Do not repeat full source hashing when converting the approved plan into a job. Instead, bind the plan to the optional Windows volume identity and require the bytes copied by the worker to match the approved SHA-256 before staging promotion, followed by the existing independent staging and source-consistency checks.
- **Consequences:** Large cards no longer monopolize the desktop event thread or create overlapping full-card reads. Cancellation is cooperative rather than forceful, so an in-progress OS read completes before the next check. Existing approved-plan and job stores remain readable through serde defaults. Physical-card disconnect, installed shutdown and resource measurements remain release-blocking acceptance work; source deletion remains unavailable.

## ADR-054 — Keep Premiere manifest fallback while direct transports await host proof

- **Date:** 2026-11-04
- **Status:** Accepted
- **Decision:** Continue the first-party UXP companion on documented 25.6 APIs, recursively reconcile existing media paths, reuse exact child-bin names and default to `PIMP Media / <actual Master Bin folder>`. Rename clipboard UI to **Copy file paths** and describe it as text. Convert only short legacy-safe extended drive paths at the human/API boundary. Do not enable direct loopback handoff until authenticated pairing and Premiere 26.0.2 network-permission behavior are accepted. Do not enable outbound drag until a Windows OLE `IDataObject`/`CF_HDROP` copy-only source is accepted against Explorer and Premiere 26.0.2.
- **Consequences:** Manual manifest selection remains an extra step but is explicit, offline and narrow. Automated tests establish selection, path conversion and reconciliation logic, not real Premiere behavior. HTML/text drag, direct `.prproj` modification, third-party helpers and Premiere 27-only drag features remain excluded.

## ADR-055 — Validate rebuildable thumbnails and isolate Windows Shell paths

- **Date:** 2026-11-04
- **Status:** Accepted
- **Decision:** Treat a catalogue thumbnail reference as a hint and require the expected cache-owned file to be a bounded non-empty JPEG before display or reuse. Regenerate only missing/invalid candidates through a cache-local temporary file and atomic rename, expose attempted/generated/existing/failed/pending counts, and retry on later startup passes. At the Explorer boundary only, convert short legacy-safe extended drive/UNC paths and invoke `SHOpenFolderAndSelectItems` with the containing-folder PIDL plus child PIDL.
- **Consequences:** Eviction and damaged cache files self-heal without rebuilding every thumbnail or touching originals. Long or legacy-unsafe Shell paths fail with a precise limitation instead of mutating canonical filesystem paths. Automated API-boundary tests do not replace installed Explorer/WebView2 acceptance.

## ADR-056 — Keep clip playback in-window and custom frames cache-owned

- **Date:** 2026-11-04
- **Status:** Accepted
- **Decision:** Resolve Clip Viewer playback from a known catalogue ID through the native root boundary and use WebView2's media element before considering bounded on-demand proxies. Keep selection/filter state in the Library view. Generate a manually chosen thumbnail with FFmpeg only on explicit request and validate source stability plus JPEG output. ADR-071 supersedes the original device-local placement: the selected frame now creates a distinct shared static derivative while the playback proxy remains local.
- **Consequences:** Common codecs gain practical offline playback without another window or source mutation, while unsupported codecs fail visibly. A custom frame can follow the catalogue to another synchronized device without becoming authoritative media evidence. Installed WebView2 codec, keyboard, fullscreen, scaling and portrait acceptance remains required.

## ADR-057 — Index only bounded stable saved-project snapshots

- **Date:** 2026-11-05
- **Status:** Accepted
- **Decision:** Add a conservative read-only fallback alongside ADR-037's preferred Companion path. Parse only the deterministic main `.prproj` after a stable size/modification read, accept bounded gzip-XML/XML, reject document types and excessive decompression/events/depth/values, and resolve only unambiguous canonical object definitions/references, project containers, bins and track items. Persist the fingerprinted projection device-locally. Associate catalogue media only by exact existing canonical path.
- **Consequences:** Projects can expose useful offline saved-state evidence without a plugin or project mutation. Sanitized Premiere-26-shaped evidence supports named definition deduplication, root/nested placement, imported/used/unclassified path states and placement counts. Time ranges and ambiguous relationships remain unknown rather than inferred. ADR-064 further restricts historical labels to prior positive observations. Projections never authorize cleanup, and live Companion evidence retains separate provenance.

## ADR-058 — Keep selection workflow history local and non-authoritative

- **Date:** 2026-11-05
- **Status:** Accepted
- **Decision:** Keep the compact Library selection toolbar fixed above the scrolling grid and store only its device-local position/action visibility in WebView local storage. Retain at most 50 in-memory selection snapshots containing stable media IDs and the range anchor. Keyboard undo/redo applies only to selection and yields to editable controls.
- **Consequences:** Accidental selection loss is recoverable without undoing metadata or filesystem operations, toolbar preferences never enter synchronized events, and removed media IDs are pruned from history. Installed WebView2 focus, zoom and assistive-technology acceptance remains required.

## ADR-059 — Reapprove date mapping without rehashing and proxy only on demand

- **Date:** 2026-11-05
- **Status:** Accepted
- **Decision:** Restore exactly Today, Yesterday, Choose date and Use clip date as request-scoped ingest choices. When an approved inventory exists, re-enumerate its source selection, reject any size/modification change, reuse its stored SHA-256 evidence and issue a replacement approved plan after recomputing package-safe destinations, duplicates and collisions. For Clip Viewer failures, generate only an explicitly requested H.264/AAC proxy in the device cache, fingerprinted by media/source/transform identity, validated with FFprobe and committed only after a source-stability recheck.
- **Consequences:** Destination-only date changes do not impose another full-card read and cannot silently alter the saved two-mode preference. Unsupported codecs gain a bounded retryable cache fallback without changing originals or prebuilding the Library. Installed HEVC playback plus conversion cancellation and meaningful progress remain required before calling the fallback fully accepted.

## ADR-060 — Bound available project media without a second cache

- **Date:** 2026-11-05
- **Status:** Accepted
- **Decision:** Keep assigned project recordings visible. Keep available-to-add media collapsed and unmounted until requested, then filter it by text/tags and render 50 logical recordings per page. Reuse canonical media IDs, logical audio grouping, thumbnail-source state and the ordinary missing-thumbnail recovery path from Library.
- **Consequences:** Opening a project no longer mounts hundreds of hidden cards or starts page-specific media work. Assignment remains an authoritative metadata operation. Native outbound drag remains disabled under ADR-054 until a copy-only OLE payload is accepted in Explorer and Premiere 26.0.2.

## ADR-061 — Retain only in-flight static-thumbnail requests

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Deduplicate static-thumbnail requests only while their promise is in flight. Store bounded failure/backoff state separately, retry cancellations immediately, and key requests by source identity plus cache generation. Prioritize visible and nearby static images ahead of explicit and automatic hover work. Coordinate native writes with bounded per-media locks while keeping FFmpeg outside the catalogue write mutex and protecting the returned file during cache eviction.
- **Consequences:** An empty or failed request no longer permanently suppresses a visible thumbnail, navigation shares genuine concurrent work, and enrichment of another recording cannot block the foreground image behind the whole pass. Repeated failures remain rate-limited, cache/source replacements get fresh request identities, and no synchronized event is emitted when catalogue enrichment would be a no-op.

## ADR-062 — Revise approved ingest plans without rescanning source roots

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Treat a destination-date change as a serialized revision of the persisted approved plan. Recheck only the exact approved source paths, their size/modification snapshot and optional volume identity; retain their approved SHA-256 without reopening source content or discovering new files. Persist the camera-package representative timestamp needed for deterministic package-safe original-date mapping. Keep earlier revisions until the replacement is durably written, identify all revisions by one lineage, reject superseded revisions at ingest start and consume the lineage only after its job is durable. Run native replanning on a blocking worker and serialize frontend intents so the latest selection is rebased on the latest durable revision.
- **Consequences:** Date changes perform zero source-content bytes of I/O and work in proportion to the approved file list rather than the size or contents of selected roots. Fresh local verification of existing Master Bin duplicate candidates may still read those destination candidates. Older schemas remain readable through defaults; a legacy camera-package plan without package-date evidence must be rescanned before selecting original file dates. Interrupted writes retain the prior valid revision, while stale responses cannot authorize an unintended ingest.

## ADR-063 — Manage playback proxies as cancellable fingerprinted work

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Generate an on-demand playback proxy in a blocking worker with one per-fingerprint generation lock, FFmpeg's machine-readable progress stream and cooperative cancellation that kills and waits for the child before reporting cancellation. Expose actual processed/total time through Background Operations and terminate registered FFmpeg children during application exit paths. Accept a cache entry only after FFprobe proves a finalized MP4 container, nonzero duration, H.264 yuv420 video and AAC for any audio stream, followed by the existing source-snapshot recheck and no-overwrite promotion. Give playback proxies a separate persisted cache allowance, protect files currently returned to Clip Viewer and active partials, reject symlink entries during eviction and remove only abandoned PIMP-named partials.
- **Consequences:** Concurrent requests do not launch duplicate encoders, cancellation and failure leave retryable state instead of a plausible partial MP4, and a configured budget is no longer silently raised to 512 MB. Cache identity includes source and transform evidence, so parameter changes cannot reuse incompatible output. Automated lifecycle/validation tests do not establish installed WebView2 codec behavior, real HEVC throughput or shutdown behavior under every Windows failure mode.

## ADR-064 — Give editable controls keyboard ownership and keep Premiere absence unknown

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Global Library/viewer shortcuts yield whenever focus is in an input, textarea, select, contenteditable field, searchable combo, menu or modal interaction. Selection undo/redo remains device-local and never intercepts native text editing. Saved-project indexing classifies an arbitrary path as unclassified unless the same canonical path has prior positive imported/used evidence in the previous device-local projection; only that carry-forward may be labelled historical. If bounded parsing cannot establish timeline relationships, imported-versus-unused counts remain unknown rather than zero.
- **Consequences:** Typing, native undo and combo-box navigation cannot accidentally play media or change the Library selection. Saved-project summaries avoid turning parser absence into negative editorial evidence, while previously observed positive evidence remains visible with explicit historical provenance. Legacy projection values remain readable, but neither historical nor unclassified evidence authorizes cleanup; broad Premiere and installed keyboard acceptance remain external work.

## ADR-065 — Separate static and hover-preview processing lanes

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Give ordinary static thumbnails and hover-preview generation independent bounded frontend work lanes. Static visible/near-visible work keeps its own priority queue and retry backoff; clearing hover data never cancels it. Bound static extraction to 60 seconds and remove its cache-local temporary on timeout. Load a validated disk-cached hover preview outside the generation queue and before FFmpeg/volume admission. Treat batched fingerprint-and-manifest results as stored evidence, while the preview-ready indicator requires frames loaded in frontend memory.
- **Consequences:** A long hover encode or a saturated generation queue cannot starve missing Library images or a cache-hit read. The blue indicator means scrubbing works immediately and disappears when the component releases its frame collection; disk evidence can reload without regeneration. Installed slow-drive and WebView2 latency measurements remain required.

## ADR-066 — Project authoritative worker state into native Windows progress

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Register static-thumbnail and hover-preview worker lifetimes in the native Background Operations projection. Select one active native operation for the window title and Tauri-supported Windows taskbar progress; show a determinate percentage only from that operation's measured byte/item total, otherwise use the indeterminate state. Clear the native state when work ends and show an error state for durable ingest attention when no worker is active.
- **Consequences:** Clip conversion, scans, project indexing, backups, thumbnails and hover preparation share one observable device-local model without synchronized progress churn. Unrelated jobs are never averaged into a fabricated percentage. Installed Windows title/taskbar behavior still requires acceptance with the packaged app.

## ADR-067 — Persist responsive Library tile width separately from density

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Store a device-local Library thumbnail width from 160–360 logical pixels. Use CSS auto-fill columns and stable 16:9 media boxes, while density continues to control surrounding spacing rather than derivative generation. Give the folder tree and media panel independent overflow within the available workspace height, and place Scroll to top at the lower-right of the media area.
- **Consequences:** Wide windows can show more than three columns without stretching every card, resizing/sidebar changes reflow automatically, and zooming tiles never regenerates cache files. Folder and media scrolling no longer depend on a fixed sticky-panel maximum. High-DPI and installed small/ultrawide window acceptance remain manual.

## ADR-068 — Serialize derivative FFmpeg and optimize proxy seek points

- **Date:** 2026-11-06
- **Status:** Accepted
- **Decision:** Keep static and hover request lanes independent, but admit only one derivative FFmpeg process globally. Order waiters as playback/custom-frame work, visible static thumbnails, interactive hover work and finally background hover/enrichment; never interrupt the active child merely to reorder the queue. Encode playback proxies with `fastdecode`, a forced keyframe every two seconds, H.264 yuv420p/AAC and `+faststart`, and version the transform fingerprint so old proxies are never mistaken for the new profile. Record source-resolution, metadata, first-frame, playing, seek and proxy-generation timings device-locally.
- **Consequences:** Slow disks do not receive simultaneous thumbnail/hover/proxy decoders, while visible work runs before queued background work after the current safe boundary. A 12-second synthetic 1080p benchmark reduced seven-second proxy seek from about 171–172 ms to 136 ms, kept encode time within 15 ms, and increased output size by about 18%; installed production footage may behave differently. Incremental playback of an incomplete proxy remains rejected because only finalized, probed output is trusted.

## ADR-069 — Coordinate full-content work by stable volume identity

- **Date:** 2026-11-07
- **Status:** Accepted
- **Decision:** Add one device-local governor beneath existing durable jobs and the global derivative gate. Prefer Windows volume GUID identity, atomically acquire sorted source/destination needs, allow one full-content accessor per identified volume, apply explicit priority only between safe units, and retain bounded aging, cancellation, shutdown, byte/wait metrics and I/O-error backoff. Quiet/Balanced/Performance and gentle/pause settings change actual admission. Idle expansion requires input inactivity plus supported CPU and available-memory evidence; input inactivity alone is insufficient. Quick Library inventory becomes metadata-only.
- **Consequences:** Ingest, verification, backup/restore and derivatives no longer compete invisibly on the same identified volume, while independent volumes can proceed within the selected profile. Existing job journals and promotion boundaries remain authoritative. Windows cannot always prove that separate logical volumes share physical hardware, FFmpeg byte-rate caps are not enforceable through this boundary, and installed slow-drive/disconnect testing remains required.

## ADR-070 — Classify protected SemVer releases explicitly

- **Date:** 2026-11-07
- **Status:** Accepted
- **Decision:** Store valid three-component SemVer everywhere, display a zero patch without the technical suffix, and compare integer components rather than decimals or strings. Reserve whole-major versions for protected Stable promotion, but require explicit classification rather than inferring trust from the number. Publish approved Development and Stable builds as immutable GitHub Releases and expose independently signed channel manifests only after read-back verification.
- **Consequences:** `1.22` correctly follows `1.3`, legacy `0.1.1-5` remains comparable, and current source can advance to `0.2` without falsely claiming `1.0`. Stable and Development users have distinct fail-closed channels. Owner key/environment provisioning and a real installed A-to-B signed upgrade remain release gates.

## ADR-071 — Share deterministic static thumbnails, keep heavy derivatives local

- **Date:** 2026-11-07
- **Status:** Superseded for scrub previews by ADR-082; retained for playback proxies and decoded memory
- **Decision:** Store static JPEG derivatives beneath the selected shared catalogue at `thumbnails/v1`, named by source SHA-256 plus seek/format/transform version. Validate and flush unique temporary files, atomically promote without replacement, reuse a concurrent valid winner, and migrate validated legacy local JPEGs incrementally. Retain frontend asset references across ordinary refreshes. Keep hover previews, playback proxies and decoded presentation memory device-local and bounded.
- **Consequences:** Syncthing-connected devices can display the same static thumbnail without repeated FFmpeg decoding, including before media arrives. Shared derivatives are not authoritative, are not silently evicted, and require a future explicit cleanup design. Custom frames now synchronize as distinct immutable derivatives. Real two-device conflict, arrival-order, free-space and installed 1,000-record scrolling acceptance remain outstanding.

## ADR-072 — Serialize immutable release and updater-channel publication

- **Date:** 2026-11-07
- **Status:** Accepted
- **Decision:** Serialize all public-release attempts and all signed-channel publication attempts with separate non-cancelling concurrency groups. Treat versioned installer and updater assets as immutable, permit a retry to reuse only a complete independently verified signed set, and stop on partial or different bytes. Compare the candidate against the current channel with integer SemVer before replacing `latest.json`; publish the manifest only after payload read-back and signature verification. A Stable payload carries both Stable and Development target entries before advancing both channels.
- **Consequences:** A release event plus an explicit dispatch cannot race, an older job cannot roll a channel backward, and a failed build leaves the previous manifest intact. Same-version different bytes and ambiguous partial publications require owner review instead of automatic repair. Protected environments, signing credentials and an installed A-to-B acceptance pass remain mandatory external gates.

## ADR-073 — Expose canonical originals through a pointer-driven COPY-only Windows OLE drag

- **Date:** 2026-11-08
- **Status:** Accepted, corrected 2026-11-14, pending installed host acceptance
- **Decision:** Initiate native dragging only from real card or physical-folder pointer gestures after movement exceeds the Windows drag metrics. Disable HTML/card/image dragging, preserve selection while the gesture begins and invoke a maintained native drag library for ordinary short local paths. Resolve explicit media IDs and relative folders beneath the canonical Master Bin, expand each selected logical video's unambiguous attached-audio ID, deduplicate physical paths and reject missing, changed, escaped or excessive physical selections. Use `drag` 2.1.1 under its MIT/Apache-2.0 terms with COPY mode. Because that release has a confirmed unresolved Windows panic for UNC/mapped-share canonical forms and long paths, route those path classes through PIMP's guarded Shell/OLE implementation, which converts extended paths only for Shell parsing, retains absolute PIDLs, requires `CF_HDROP` and offers only `DROPEFFECT_COPY`.
- **Consequences:** WebView2 cannot substitute a thumbnail JPEG or claim the HTML drag session before native drag starts. Explorer and applications such as Premiere receive ordinary physical file paths without clipboard text, browser MIME data or a helper application. A real folder preserves hierarchy, but no folder-preservation option is exposed for arbitrary multi-file selection because neither `CF_HDROP` nor the crate's Windows backend represents a virtual hierarchy. Automated tests establish expansion, adapter routing, pointer routing and payload format but do not establish cross-process behavior; Explorer cancellation/copy and Premiere 26.0.2 acceptance remain release gates. The manifest Companion remains the structured hierarchy/import workflow.

## ADR-074 — Generate hover frames with bounded sparse seeks

- **Date:** 2026-11-08
- **Status:** Accepted
- **Decision:** Replace the full-stream `fps` hover filter with at most eight sequential targeted input seeks at 320-pixel width. Preserve the first actual `showinfo` timestamp emitted for each retained JPEG, clamp the final request inside the media duration, use one 60-second deadline for the complete entry and invalidate old cache identities through schema/fingerprint version 3. Keep one FFmpeg child and one source-volume reader active at a time.
- **Consequences:** A disposable 600-second, 1280×720 H.264 fixture on the development machine completed eight sparse samples in 1,286 ms versus 2,838 ms for the previous full-stream filter (about 55% less elapsed time). The same 120-second synthetic clip favored the old single process (711 ms versus 1,323 ms), so sparse generation is a long-media optimization, not a universal performance claim. The conservative eight-frame cap reduces optional work and RAM; installed 4K/production-codec and slow-drive acceptance remains required. Failed entries regenerate once under the existing queue/backoff policy.

## ADR-075 — Prefer an existing finalized playback proxy during source resolution

- **Date:** 2026-11-08
- **Status:** Accepted
- **Decision:** Give Clip Viewer a purpose-built native source resolver. Canonicalize the original and derive the existing source/transform fingerprint; if that exact proxy exists and FFprobe again proves the finalized H.264/yuv420/AAC MP4 contract, protect and return it. Otherwise return the original path without generating work. Keep explicit proxy generation as the fallback after WebView2 reports an unsupported source.
- **Consequences:** Reopening an already proxied HEVC or otherwise unsupported clip no longer repeats the original playback failure or asks for another generation click. Resolution can incur one local FFprobe, but never a source transcode. Partial, stale and invalid cache files remain unavailable. Automated tests prove identity and UI reuse, not installed WebView2 first-frame latency; representative H.264/HEVC acceptance remains required.

## ADR-076 — Scope WebView thumbnail assets to validated files at runtime

- **Date:** 2026-11-10
- **Status:** Accepted, pending installed large-library acceptance
- **Decision:** Enable Tauri's asset protocol with an empty configured filesystem scope and include both `asset:` and the Windows `http://asset.localhost` origin in the image CSP. Native thumbnail commands may grant exact-file access only after resolving the configured shared store, rejecting path escape and validating bounded JPEG bytes. Retain stable converted URLs, retry a transient static load twice with cache-busting request identities and prewarm roughly the next three grid rows without retaining decoded `Image` objects.
- **Consequences:** A user-selected shared catalogue works in the packaged WebView without exposing Master Bin or a whole drive to frontend asset requests. Transient WebView/cache failures do not permanently suppress a valid derivative, and hover-frame memory can be released independently. Runtime file grants last for the process lifetime; broad static globs remain forbidden. Installed WebView2 cold/warm and repeated approximately-1,000-record scrolling measurements remain required before the latency target is claimed.

## ADR-077 — Authorize exact playback assets and fall back automatically

- **Date:** 2026-11-17
- **Status:** Accepted, pending installed cold-fallback and audible-output acceptance
- **Decision:** Keep the configured Tauri asset scope empty. After resolving a known media ID beneath Master Bin or independently validating a finalized fingerprinted proxy, canonicalize that exact file and grant it runtime asset access; permit only the application and Tauri asset origins under `media-src`. Start the resolved source immediately. If WebView2 produces a structured media error, make at most one automatic request through the existing cancellable, per-fingerprint proxy pipeline, ignore stale completion after navigation and begin the validated result. Retain a manual retry only after genuine failure. Record bounded source/metadata/first-frame/playing/seek/error timing without absolute paths.
- **Consequences:** Valid originals and completed proxies can reach WebView2 without exposing a folder or drive, while unsupported media no longer normally requires a conversion click. A repository-built packaged-app pass played production H.264 and HEVC originals and sought successfully with observed first-frame times of 154–777 ms. That pass did not need the proxy path and did not independently confirm audible output or installer-installed identity, so those remain explicit release gates.

## ADR-078 — Discover ingest metadata first and establish content identity during verified staging

- **Date:** 2026-11-18
- **Status:** Accepted, pending physical-card performance acceptance
- **Decision:** Build approved ingest inventories from traversal, filesystem metadata snapshots, package evidence and planned destinations without reading file content. Treat matching filename and size only as a visible hint. During transfer, revalidate the approved snapshot and volume, calculate SHA-256 while the same source read writes application-owned staging, independently hash staging, then recheck the source and resolve exact catalogue or same-batch duplicates before atomic no-overwrite promotion. Continue accepting schema-1 plans with optional historic hashes and require those hashes to match when present.
- **Consequences:** Review no longer performs an unconditional full-card read, and a new file normally reads the source once plus staging once. Same-size different bytes still ingest independently, while renamed identical bytes are skipped only after actual content evidence and independent verification of the existing Master Bin object. Cancellation remains cooperative at metadata entries and copy chunks. Physical removable-card throughput, disconnect and installed-WebView responsiveness remain acceptance work.

## ADR-079 — Sort media independently from folders

- **Date:** 2026-11-18
- **Status:** Accepted
- **Decision:** Persist a device-local media ordering independent of folder ordering. Default to newest ingest timestamp first and offer oldest ingest, newest/oldest recorded date and filename A–Z/Z–A. Put missing recorded dates last in both recorded-date directions and break every tie by filename, relative path and stable media ID.
- **Consequences:** Newly registered media appears at the top immediately after catalogue refresh without changing physical or virtual folder order. Results remain deterministic across refreshes and devices even when capture metadata is absent. The setting is presentation-only and emits no catalogue event.

## ADR-080 — Commit ingest evidence and classify discovery pending work

- **Date:** 2026-11-18
- **Status:** Accepted
- **Decision:** Append current-device integrity evidence with every successfully verified ingest registration, using the independently hashed staging identity and promoted destination snapshot. Keep quick inventory metadata-only, but expose separate counts for snapshots still stabilizing, stable candidates requiring an explicit full verification, and files changed during hashing. Retry only stabilizing work after 16 seconds, retry errors after 30 seconds and back unchanged or explicit-verification-only inventory off to two minutes.
- **Consequences:** Newly ingested MP4/WAV pairs are visible immediately without physical files remaining under one unexplained pending number. Quick scans cannot treat mismatched hash/review evidence as verified. External files still require the conservative observation window and an explicit content read, and a notification watcher remains future work.

## ADR-081 — Append-only verified media relocation

- **Date:** 2026-11-24
- **Status:** Accepted, pending installed production-catalogue acceptance
- **Decision:** Represent every accepted move as `media.relocated`. Manual review remains available. In addition, an explicit full Library verification may automatically reconcile a confirmed-missing catalogue path with one newly discovered Master Bin file only when bounded metadata-first size selection and a protected-handle SHA-256 pass produce one unambiguous one-to-one match. Quick inventory remains metadata-only. The full pass is cancellable while waiting and between hash chunks. Immediately before append it requires a complete accessible search scope, reloads the configured roots and catalogue, canonically resolves the candidate, reopens and retains a protected handle, compares identity/size/modification continuity, and reconfirms the old path is absent. This continuity recheck does not reread content.
- **Consequences:** Stable IDs, metadata, pairings, projects and derivative references survive moves and renames made while PIMP is closed without reimport. Offline devices can replay the path change before media arrives, while original media remains immutable. Candidate changes, incomplete traversal, inaccessible scope, reappearing old paths, copied/ambiguous content and occupied destinations remain unresolved for review. Project manifests are reconciled as metadata projections; Premiere project files are never edited. Installed large-catalogue and cancellation acceptance remains required.

## ADR-082 — Synchronize validated scrub-preview derivatives

- **Date:** 2026-11-24
- **Status:** Accepted, pending installed two-device Syncthing and production-codec acceptance
- **Decision:** Store version-4 scrub previews beneath `.pimp/hover-previews/v1`, keyed by authoritative source SHA-256, duration and a versioned sampling/transform policy rather than device-local paths or filesystem timestamps. Validate bounded manifests, timestamps, filenames, containment and JPEG bytes before use. Publish through a unique staging directory and atomic no-overwrite rename, accept only a concurrently published valid winner, and never silently replace an incomplete shared identity. Permit reuse before source media arrives. Before generation, require matching current-device integrity evidence or independently hash the source. Incrementally copy valid version-3 local entries into the shared format while retaining the local original.
- **Consequences:** Devices can reuse synchronized scrub frames without decoding the same recording and without requiring media to have arrived first. Shared derivative storage is intentionally outside the legacy local byte budget and is not removed by ordinary cache clearing; explicit reviewed repair/cleanup remains future work. Playback proxies and decoded frontend memory remain local. ADR-039's device-local storage decision is superseded for scrub previews, while its lazy-generation and bounded-frame principles remain.

## ADR-083 — Classify verification state before selective hashing

- **Date:** 2026-11-24
- **Status:** Accepted, pending installed production-catalogue acceptance
- **Decision:** Build the Pending Verification projection from catalogue records, current-device and other-device integrity evidence, persisted discovery observations and current filesystem metadata snapshots. Derive evidence age from the immutable event envelope during replay. Do not read media content when opening the view. Hash only explicitly selected, locally available registered media through the volume governor, recheck the snapshot, append evidence without replacing registration and allow cancellation between one-megabyte read chunks.
- **Consequences:** Users can distinguish stale, awaiting, unavailable, missing/relocated and failed evidence from corruption and can address a bounded selection instead of hashing the entire Library. Unregistered discovered candidates are reported but remain non-selectable until a dedicated single-candidate registration workflow is implemented; full verification retains that existing path. Historic events remain unchanged and older evidence can have unknown age.

## ADR-084 — Separate public installer discovery from signed updating

- **Date:** 2026-11-24
- **Status:** Accepted, pending owner release/signing configuration and installed acceptance
- **Decision:** When the embedded Tauri updater key is absent, retain the fail-closed signed updater but still query GitHub's public Releases API from the restricted WebView. Accept only non-draft releases whose tag is a supported numeric version and whose official repository assets include a nonempty plainly named NSIS installer, checksum manifest and build identity. Compare numeric components as integers and respect Development/Stable filtering. Pass the installer URL to a native command that independently restricts scheme, host, repository, tag, path depth and filename before opening the user's browser. Never download, execute or call the unsigned installer a verified update.
- **Consequences:** Keyless historical builds can discover a permanent public installer without a GitHub account or Actions artifact, while cryptographic automatic-update guarantees are not weakened. Manual users still must verify `SHA256SUMS.txt`, accept SmartScreen implications and run installation themselves. Equal SemVer is explicitly inconclusive without comparing installed and published build identities. Multiple internal `0.2.0` builds are superseded by the strictly higher `0.3.0` Development candidate; incompatible executable contents are never published under one immutable version. A still-higher signed Development version is required for A-to-B updater acceptance.

## ADR-085 — Read back public installer anonymously after promotion

- **Date:** 2026-11-24
- **Status:** Accepted, pending first owner-approved public promotion
- **Decision:** After a reviewed release is made public, download the exact recommended NSIS asset through its permanent unauthenticated GitHub Release URL and compare both byte length and SHA-256 with the reviewed staged installer. Keep this independent of automatic-update signing so absent updater secrets cannot block a reviewed unsigned public installer.
- **Consequences:** A successful public-release workflow now proves that its primary installer is actually retrievable outside Actions artifacts and that the retrieved bytes match the reviewed package. It does not provide Authenticode trust, Tauri updater signing, installed upgrade acceptance or owner review; repository branch/environment protections remain mandatory configuration.

## ADR-086 — Selectable ingest assurance and separately authorized card cleanup

- **Date:** 2026-11-25
- **Status:** Accepted for staged implementation; cleanup remains production-disabled pending disposable removable-media acceptance
- **Decision:** Preserve the existing Deep ingest as the compatibility default and add an explicit Fast mode. Both modes retain metadata-only inventory, the copy-stream source SHA-256, approved source snapshot and volume identity, flushed same-filesystem staging, source rechecks, atomic no-overwrite promotion and catalogue registration. Deep independently rereads and hashes staged destination bytes. Fast omits that unconditional reread and records `fast` evidence that is never treated as independent byte-for-byte destination verification. A later selective Deep verification upgrades evidence without changing media identity or metadata. SD-card cleanup is an optional durable phase after the entire batch reconciles; authorization is job-specific, editable until cleanup begins, and never inferred from settings, restart or successful copy. It removes only exact approved eligible recording files, never excluded support files or directories. Master Bin/project cleanup remains a separate archive-independence workflow.
- **Consequences:** Fast can reduce destination read traffic while retaining content identity and duplicate-candidate hashes, but it provides lower assurance and cannot serve as a trusted existing duplicate destination until Deep verification exists. Historical jobs deserialize as Deep and never silently weaken. Automatic cleanup may eventually operate after either mode, but discrepancies trigger targeted Deep checks and block cleanup if unresolved. No production destructive command is enabled until native failure-injection coverage and real disposable-card acceptance pass.

## ADR-087 — Portable lifecycle restoration and selective invalidation

- **Date:** 2026-11-25
- **Status:** Accepted as product direction; implementation staged
- **Decision:** Treat temporary Master Bin absence and completed-project return as normal lifecycle states. Stable media/project IDs, portable relative paths, content hashes, manual metadata, project-use evidence and compatible derivative/analysis provenance survive path or device changes. Folder return alone never creates new identity or invalidates unchanged analysis; only affected changed or ambiguous content receives new work. Completed-project restoration reads compatible portable manifests idempotently and remains read-only until future finalization and collection transitions are separately verified.
- **Consequences:** Explorer-based temporary offload can be reconciled without deleting catalogue records or blanket reprocessing. Whether offload should propagate deletions through Syncthing remains explicitly unresolved. Project finalization, redundant Master Bin removal, backup retention and future AI packaging remain planned rather than implied by restoration evidence.

## ADR-088 — Reuse identity-bound cleanup evidence and isolate destructive acceptance

- **Date:** 2026-11-25
- **Status:** Accepted; ordinary removal remains disabled pending owner-operated physical acceptance
- **Decision:** Persist source/destination file identity, snapshot and volume identity with copy evidence. Reconciliation and final removal reuse unchanged evidence; a changed destination timestamp receives one targeted hash, while missing/substituted identity blocks. Protect the destination with a validated open handle while deleting the exact source through an identity-bound exclusive handle. Package removal only behind a compile-time `cleanup-acceptance` feature with a distinct application identifier, isolated settings/catalogue, empty detected-removable-volume preparation, an exact generated fixture manifest and exportable evidence. Never expose a general runtime switch.
- **Consequences:** Fast cleanup no longer silently performs Deep plus another source pass; Deep cleanup adds no redundant unchanged-content pass. Ordinary packages remain non-destructive. The acceptance package can exercise the intended native path without loading normal user state, but a physical run, disconnect/termination matrix and report review are still required before any separate production activation decision.

## ADR-089 — Fail release verification at the first mandatory command failure

- **Date:** 2026-11-30
- **Status:** Accepted
- **Decision:** Run the JavaScript, audit and native verification matrix through one cross-platform checked-command runner. Validate FFmpeg, FFprobe and the H.264/H.265 fixture capabilities before media integration tests. Retry dependency installation no more than three times, then stop. Packaging and publication remain later workflow steps and therefore cannot run after the verification step fails.
- **Consequences:** PowerShell's default continuation after a failed native process can no longer turn a failed test suite into a successful release job. The regression suite injects a failure and proves that subsequent commands are not invoked. Public `v0.3.0` remains immutable and is documented as having an unreliable workflow conclusion because its FFmpeg installation and two media integration tests failed.

## ADR-090 — Refresh availability outside shared locks

- **Date:** 2026-11-30
- **Status:** Accepted
- **Decision:** Snapshot catalogue generation, stable media IDs and relative paths under a short lock, then perform metadata-only filesystem checks on one cancellable blocking worker. Reject results if their generation is stale, prohibit overlapping refreshes, and back off unavailable storage longer than normal successful checks.
- **Consequences:** Slow or absent storage cannot hold the availability/catalogue mutex or start content hashing. Availability remains local and transient, shutdown can cancel the scan, and the UI receives real Background Operations progress. This improves a demonstrated lock boundary but does not claim the reported black-window freeze has been reproduced or fixed.

## ADR-091 — Represent intentional temporary storage as device-local intent

- **Date:** 2026-11-30
- **Status:** Accepted
- **Decision:** Store a bounded normalized set of stable physical media IDs in device settings when a user marks selected recordings or a folder as temporarily stored elsewhere. Keep portable paths, catalogue events, hashes, verification history, metadata and derivatives unchanged. Same-path presence automatically reconnects; different-path return continues through explicit verified relocation.
- **Consequences:** Deliberate absence can be distinguished from an unexpected missing file without inventing archive state or managed offloading. The marker never authorizes deletion and does not decide whether Syncthing should remove other copies.

## ADR-092 — Discover returned project identities with a bounded manifest scan

- **Date:** 2026-11-30
- **Status:** Accepted
- **Decision:** Scan only bounded immediate project folders beneath the configured Working Projects root for size-limited compatible manifests. Do not recurse into production assets or follow links. Rebind an existing project ID only when its prior local folder is unavailable and exactly one compatible returned identity exists; otherwise report a conflict. Derive project-usage evidence per project and physical media from catalogue association plus the existing saved-project index, with timeline evidence outranking saved-bin evidence and incomplete results remaining unknown.
- **Consequences:** Changed device roots and renamed returned folders can reconnect without new catalogue events or older-manifest metadata replacement. Duplicate/live identities fail closed, repeated scans are idempotent, Premiere files are never rewritten, and complete archived-media restoration remains future work.

## ADR-093 — Bind lifecycle observations to current storage and evidence snapshots

- **Date:** 2026-12-03
- **Status:** Accepted
- **Decision:** Bind media-availability generations to both the configured Master Bin and catalogue roots, invalidate them on relevant settings changes and retain prior positive observations when the root itself is unavailable or inaccessible. Before returned-project reassociation, revalidate the current authorized root, canonical directory containment, manifest identity and SHA-256 fingerprint, confirmed prior-folder absence and cancellation. Classify project usage in a dedicated native module with timeline/import/manual precedence per project and physical media ID; a complete supported metadata-current saved-project index is required for current saved-state evidence, while historical and uncertain evidence remains separate. The frontend applies the same precedence across paired physical IDs through a pure helper.
- **Consequences:** An old scan cannot mark media available under a new root or reconnect a substituted project manifest. Disconnected/inaccessible storage does not masquerade as confirmed file absence. Removed Premiere references stop being current after a comprehensive reindex while retaining history. Older saved indexes without completeness evidence become non-current until refreshed. Usage/finalization requests may refresh at most four previously indexed projects whose saved source timestamp changed; they do not sweep all Working Projects or hash media during ordinary Library filtering.

## ADR-094 — Separate project completion from archive verification

- **Date:** 2026-12-03
- **Status:** Accepted
- **Decision:** Treat completion/reopening as explicit project workflow state. On completion, refresh a bounded number of changed existing Premiere indexes, inventory the selected Working Project, identify collected media by unambiguous SHA-256 rather than filename, report dependency gaps and unfinished-project sharing, and write a bounded schema-versioned portable metadata projection. Restore portable metadata only additively after stable ID and SHA-256 agreement. Never infer archive independence, cleanup eligibility or permission to modify source/Premiere files.
- **Consequences:** Editors gain a useful non-destructive finalization checkpoint and portable recovery evidence. A completed badge is not a backup badge. Supported Premiere collection, complete archive verification and reviewed Master Bin cleanup remain later separately authorized transitions.

## Revision-gated portable restoration and explicit archive recovery

- **Status:** Accepted
- **Decision:** Periodic restoration requires the portable schema-2 catalogue vector to equal the current event vector. Missing identities use a separate user action that verifies the project-local collected recording by size and SHA-256 and rejects existing stable-ID/path conflicts. Available thumbnails and hover assets are copied into the project with verified no-overwrite writes. Verified backup generations may be registered device-locally only after fresh manifest verification.
- **Consequences:** Later removals and edits cannot be resurrected by polling, archive return is idempotent, and external evidence remains separate from availability and cleanup. Schema-1 projections remain readable but cannot automatically restore metadata.

## Identity recovery is independent from mutable metadata restoration

- **Status:** Accepted
- **Decision:** Permit an explicit, hash-verified missing identity to be recovered after unrelated catalogue revisions, while restoring tags, notes, favourites, project associations and derivative references only when the portable event vector exactly matches the current catalogue. When revisions differ, register immutable identity and technical fields only. Use one native restore owner with an operation-specific cancellation token for both registered generations and authorized returned-project folders. Revalidate current ID/path conflicts, cancellation and canonical source/destination scope immediately before atomic promotion.
- **Consequences:** New-device and returned-project recovery is not blocked by unrelated catalogue activity, but newer metadata edits and removals are not resurrected. Registered restore can trust its immutable manifest/location evidence and avoid rereading every unrelated generation object; every selected recording is still independently SHA-256 verified under volume admission. Restore remains non-destructive and source originals are retained.

## Incremental generations use immutable content-addressed objects

- **Date:** 2026-12-05
- **Status:** Accepted for 0.6 Development
- **Decision:** Keep schema-1 full-copy generations readable. Schema-2 generation manifests record the complete project-relative path, size and SHA-256 map while referring to immutable destination-root objects. Select unchanged and renamed candidates from path metadata plus protected filesystem identity, and reuse them only while both source and stored-object snapshot/identity evidence still matches. Stage, flush, independently reread and atomically publish all changed or untrusted content. Do not require hard links and do not implement object pruning.
- **Consequences:** Historical generations retain distinct versions without repeatedly copying unchanged project bytes, and modifying one generation manifest cannot mutate another. A complete destination-root object store plus any one manifest is restorable. User/external corruption is detected by explicit verification or restore reads; physical-drive disconnect, low-space and power-loss acceptance remain outstanding.

# 2026-12-14 — Targeted reconciliation and independent Premiere evidence

- **Status:** Accepted for 0.6.1 Development
- Quick discovery remains metadata-first and can hash stable unknown files whose sizes match confirmed missing catalogue identities under maintenance-priority volume admission. This avoids an unrelated full-library reread without weakening relocation commit safeguards.
- One stable top-level primary `.prproj` may bootstrap a normal project record through the existing portable-manifest transaction. Ambiguous project folders require review, and Premiere files remain read-only.
- Positive identity-matched import evidence is independent of timeline completeness. Timeline uncertainty is reported separately and never turns a verified import into “unused”.
- Folder-date formats are device-local presentation and never become authoritative paths or sort keys.

## 2026-12-26 — Saved paths and release asset names

- Resolve former Master Bin paths from the same causal replay as the current catalogue. This keeps alias handling and conflict checks consistent across projects without creating a second synchronized history.
- Stage the signed Windows ZIP under its GitHub filename before computing the checksum. Preserve the immutable v0.6.1 checksum spelling only for that tag and require independent verification before channel promotion.
- Validate the optional bootstrap key directly with the native packaging verifier. A filtered test command can exit successfully with zero matches. Check both dependency lockfiles and inspect embedded Windows product versions before staging to prevent accidental publication of an older installer.

## 2026-12-26 — Pending verification and main saved file

Recompute pending work from metadata to handle changes since the last count. Retain the original verification observation at registration so a repeated inventory can skip its content. Preserve explicit Full verification for deliberate rereads. Keep main-file selection local to each project and device, since available saved variants can differ between devices. Never infer a choice from filename order or project name.

## 2026-12-27 — Review before project completion

Keep a read-only review separate from the user's completion decision. Check the current saved-project index and report uncertainty if its source changed. Use the same collection rules for both operations and rerun checks before completion. Retain the last saved report as historical evidence. A review in memory grants no authority to modify an archive, media or project status.

## 2026-12-27 — Check where saved dependencies resolve

A matching local copy can coexist with a saved link to the Master Bin. Offer a separate read-only check that bypasses prior content matches, distinguishes absolute paths and reports unmatched files even when a same-named copy exists elsewhere. Leave archive verification unset until an independent restore and host-level validation can establish usability.

## 2026-12-27 — Check restored generations in isolation

A restored project can still refer to original media even when every copied byte matches. Evaluate eligible top-level projects in the selected test folder against the independently reread manifest assets. Keep all saved projects separate and report the inspection limit. Avoid silently selecting a main project or rebinding the current working folder. Require a separate playback exercise before concluding the project can be used offline.

## 2026-12-28 — Explain pending reads and recovery history

A pending total cannot distinguish a missing device observation from failed verification. Accumulate reasons and estimated bytes during the existing inventory, and keep absent discovery observations accessible without counting them as active checks. Use device-local backup records to inspect recovery options offline. Compare only the declared parent, never chronological neighbors. Require bounded manifest validation for published backup checks and use the digest of the exact bytes parsed during verification.

## 2026-12-28 — Review duplicate copies independently of cleanup

Identical bytes can have distinct project references, notes, acquisition histories and paired audio. Use catalogue evidence to find candidates cheaply, preserve all stable IDs and verify selected copies explicitly. Keep this comparison separate from ingest duplicate skipping and Library integrity evidence. No choice of a preferred copy, storage saving or permission to remove files can be inferred from a match.

## Startup readiness and interrupted analysis

Keep the native event loop free during recovery. Publish the workspace after initial recovery and catalogue load so the first click cannot act on placeholder state. Keep media tool checks independent. Render Library cards incrementally without truncating search or selection.

Keep typed local analysis options with the job. Recover an interrupted result write from a unique compatible record or the exact referenced result. Preserve paused and cancelled jobs. Display older observations as historical evidence without jumping to a different version of the recording.

## Review returned analysis on demand

Returned projects can arrive in stages. Keep recovery out of startup and discovery. Let users review a single project before importing compatible metadata. Allow an exact catalogue match while originals are offline so users can search saved transcripts immediately. Require local availability for playback and leave verification evidence unchanged.

## Bind transcript audio before queueing

Prefer the established WAV pairing and allow a recording-audio override. Show counts before saving the selection. Unknown stream evidence can wait for worker preflight. A known silent source or unavailable pair blocks submission. A new audio digest creates a distinct request even if the corresponding video is unchanged. Keep tests synthetic until stream timing and worker isolation are verified.

## Show the audio overlap and label uncertainty

Matching filenames do not establish synchronization. Use reported video and audio stream starts within one file. For paired recordings show an explicit common-start assumption and accept a user-supplied correction. Intersect the two durations without seeking outside either stream or stretching the audio. Keep the check optional for ordinary queueing and off the startup path. A checked request binds the chosen offset to the audio identity.

## Keep audio review local and explicit

Separate timing inspection, sample decoding and playback so checking an offset never starts sound. Use one range calculation for short review samples and future worker windows. Decode only the chosen track. Recheck the reviewed inputs before use and discard stale replies. Hearing an isolated sample cannot establish synchronization between independent devices.
