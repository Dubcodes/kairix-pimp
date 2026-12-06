# Provider-neutral verified backup manifest

PIMP supports both the original schema-1 full-copy generation and manually
initiated schema-2 incremental generations. Both are independent of Syncthing
and cloud providers.

Each generation contains an immutable `kairix-pimp-backup-manifest.json` after
all project files have been copied and independently verified. Schema 1 records
a stable backup and project ID, creation time, total file count and byte count,
and each portable project-relative path, byte size and lowercase SHA-256 digest.
`collectionComplete` remains false until a future supported Premiere dependency
collector proves that the project is independently resolvable.

Schema 2 adds `backupKind`, an optional parent backup ID, source modification
evidence and an object-store path for every asset. The manifest remains complete:
each historical project-relative path has its own size and SHA-256 even when its
immutable bytes are shared with another generation. Objects live beneath
`Kairix PIMP Backups/objects/sha256`, are atomically created without replacement
and are never mutated, retained or pruned automatically. No hard-link support is
assumed. Changing one generation manifest cannot change another generation.

Absolute source/destination paths, volume identity, progress and retry errors are
device-local job state and are not placed in the portable manifest. Credentials,
browser sessions and provider object IDs are never manifest fields.

## External-drive behavior

The schema-2 adapter inventories path, size, modification time and protected
filesystem identity before content work. Matching identity-bound source and
stored-object evidence can reuse an unchanged object without copying it again;
changed or untrusted candidates are read, hashed during staging and independently
reread before immutable publication. It rejects
overlapping roots and symbolic-link escapes, identifies the destination volume,
stages files on that volume, flushes and hashes staged bytes, rechecks source
consistency, and atomically promotes without replacing an existing name. A job
is `verified` only after every promoted destination file is read and compared to
the planned size and hash.

Device-local `backup-jobs.json` preserves intent, progress and failure evidence.
Active jobs become `interrupted` after restart and require explicit review and
retry. Cancellation stops at a safe chunk/file boundary and published immutable
objects remain reusable. The restore-test operation requires a separate empty
folder, copies every backed-up asset, and independently verifies all hashes.

Before verification is committed, schema 2 inventories the complete source tree
again and rejects added, removed, linked or continuity-changed files. Reuse uses
protected file identity plus precise modification evidence; older records that
contain only millisecond timestamps are rehashed. If interruption occurs after
manifest publication, retry accepts the occupied manifest only when it exactly
matches the reconstructed verified manifest. An explicit selected-root scan can
register compatible generations on another device after bounded manifest
validation and full object/file verification; it never trusts listing alone.

No backup state authorizes deletion. SD-card cleanup authorization belongs only to the originating ingest job and cannot be inferred from this manifest; production source removal remains acceptance-gated. The application contains no project-backup cleanup command
and does not remove source files, backup generations, staging evidence or cloud
objects.

## Cloud adapter boundary

A provider adapter may consume this manifest, but it must expose honest transfer
and verification states. An upload acknowledgement is not verification. Remote
verification requires an independent download/read of every object followed by
size and SHA-256 comparison. Degoo-specific findings are documented in
[`DEGOO_INTEGRATION.md`](DEGOO_INTEGRATION.md).
