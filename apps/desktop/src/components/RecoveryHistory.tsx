import { useMemo, useState } from 'react';
import type { BackupJob, DeviceSettings, MediaItem } from '../bridge';
import { Findings } from './ProjectFinalizationSummary';

function recorded(job: BackupJob) {
  return (
    job.state === 'verified' &&
    job.manifest.backupId === job.id &&
    job.manifest.projectId === job.projectId &&
    job.manifest.schemaVersion === job.schemaVersion
  );
}

function compareGenerations(job: BackupJob, jobs: BackupJob[]) {
  const matches = jobs.filter(
    (candidate) => candidate.id === job.manifest.parentBackupId,
  );
  const parent = matches[0];
  if (
    matches.length !== 1 ||
    parent.id === job.id ||
    !recorded(parent) ||
    !recorded(job) ||
    parent.projectId !== job.projectId ||
    parent.destinationVolumeId !== job.destinationVolumeId ||
    parent.destinationRoot !== job.destinationRoot
  )
    return;
  const index = (generation: BackupJob) => {
    const { assets, sourceFileCount } = generation.manifest;
    const paths = new Map(assets.map((asset) => [asset.relativePath, asset]));
    if (
      paths.size === sourceFileCount &&
      paths.size === assets.length &&
      paths.size
    )
      return paths;
  };
  const previous = index(parent);
  const current = index(job);
  if (!previous || !current) return;
  const added: string[] = [],
    changed: string[] = [],
    removed: string[] = [];
  let unchanged = 0;
  for (const [name, asset] of current) {
    const old = previous.get(name);
    if (!old) added.push(name);
    else if (old.sha256 !== asset.sha256 || old.sizeBytes !== asset.sizeBytes)
      changed.push(name);
    else unchanged++;
  }
  for (const name of previous.keys())
    if (!current.has(name)) removed.push(name);
  return { parent, added, changed, removed, unchanged };
}

export function GenerationHistory({
  job,
  jobs,
}: {
  job: BackupJob;
  jobs: BackupJob[];
}) {
  const [open, setOpen] = useState(false);
  const diff = useMemo(
    () => (open ? compareGenerations(job, jobs) : undefined),
    [open, job, jobs],
  );
  const parent = job.manifest.parentBackupId;
  return (
    <>
      <small>
        {job.schemaVersion === 1 ? 'Full copy' : 'Incremental'} ·{' '}
        {new Date(job.createdAt).toLocaleString()}
      </small>
      {parent && job.state === 'verified' && (
        <details
          className="generation-history"
          onToggle={(e) => setOpen(e.currentTarget.open)}
        >
          <summary>Compare with previous generation</summary>
          {open &&
            (diff ? (
              <>
                <p>
                  Compared with{' '}
                  {new Date(diff.parent.createdAt).toLocaleString()} using saved
                  paths, sizes and hashes. A rename appears as two paths.
                </p>
                <p>
                  {diff.added.length} added · {diff.changed.length} changed ·{' '}
                  {diff.removed.length} previous only · {diff.unchanged}{' '}
                  unchanged
                </p>
                <Findings title="Added paths" items={diff.added} />
                <Findings title="Changed content" items={diff.changed} />
                <Findings
                  title="Only in previous generation"
                  items={diff.removed}
                />
              </>
            ) : (
              <p>
                The recorded parent is unavailable or cannot be matched safely.
                This generation has its own complete manifest.
              </p>
            ))}
        </details>
      )}
    </>
  );
}

export function TemporaryStorage({
  settings,
  media,
  jobs,
}: {
  settings: DeviceSettings;
  media: MediaItem[];
  jobs: BackupJob[];
}) {
  const [query, setQuery] = useState('');
  const [onlyAbsent, setOnlyAbsent] = useState(false);
  const [limit, setLimit] = useState(50);
  const rows = useMemo(() => {
    const marked = new Set(settings.temporaryStorageMediaIds);
    if (!marked.size) return [];
    const byId = new Map(media.map((item) => [item.id, item]));
    const sources = new Map<string, BackupJob[]>();
    const registrations = settings.externalStorageRegistrations ?? [];
    for (const job of jobs) {
      if (!recorded(job)) continue;
      const matches = registrations.filter((r) => r.backupId === job.id);
      const registration = matches[0];
      if (
        matches.length !== 1 ||
        registration.projectId !== job.projectId ||
        registration.destinationVolumeId !== job.destinationVolumeId ||
        registration.generationPath !== job.generationPath
      )
        continue;
      for (const id of new Set(registration.mediaIds)) {
        if (!marked.has(id) || !byId.has(id)) continue;
        const list = sources.get(id) ?? [];
        list.push(job);
        sources.set(id, list);
      }
    }
    return Array.from(marked, (id) => {
      const item = byId.get(id);
      return {
        id,
        name: item?.relativePath ?? id,
        available: item?.available,
        sources: sources.get(id) ?? [],
      };
    }).sort(
      (a, b) =>
        Number(!!a.available) - Number(!!b.available) ||
        a.name.localeCompare(b.name),
    );
  }, [
    settings.temporaryStorageMediaIds,
    settings.externalStorageRegistrations,
    media,
    jobs,
  ]);
  if (!rows.length) return null;
  const needle = query.trim().toLowerCase();
  const matches = rows.filter(
    (row) =>
      (!onlyAbsent || !row.available) &&
      row.name.toLowerCase().includes(needle),
  );
  return (
    <section
      className="backup-history recovery-lookup"
      aria-label="Temporary storage"
    >
      <h3>Temporary storage</h3>
      <p>
        {rows.length} marked · {rows.filter((r) => r.available).length}{' '}
        available locally · {rows.filter((r) => r.available === false).length}{' '}
        unavailable · {rows.filter((r) => r.available == null).length} unknown
      </p>
      <p>
        View a job to check the drive and re-verify its files. Restore to Master
        Bin applies to the registered generation.
      </p>
      <div className="scan-actions">
        <input
          type="search"
          aria-label="Search temporary storage"
          placeholder="Filter by path…"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setLimit(50);
          }}
        />
        <label>
          <input
            type="checkbox"
            checked={onlyAbsent}
            onChange={(e) => {
              setOnlyAbsent(e.target.checked);
              setLimit(50);
            }}
          />{' '}
          Unavailable or unknown only
        </label>
      </div>
      <p role="status">{matches.length} matching files</p>
      <ul>
        {matches.slice(0, limit).map((row) => (
          <li key={row.id}>
            <strong>{row.name}</strong>
            <small>
              {row.available == null
                ? 'Missing catalogue identity'
                : row.available
                  ? 'Available locally'
                  : 'Unavailable locally'}
            </small>
            {row.sources.length ? (
              row.sources.map((source) => (
                <button
                  key={source.id}
                  type="button"
                  onClick={() =>
                    document.getElementById('backup-job-' + source.id)?.focus()
                  }
                >
                  View backup · {source.projectName} ·{' '}
                  {new Date(source.createdAt).toLocaleString()}
                </button>
              ))
            ) : (
              <small>No matching registered backup</small>
            )}
          </li>
        ))}
      </ul>
      {matches.length > limit && (
        <button type="button" onClick={() => setLimit(limit + 50)}>
          Show more files
        </button>
      )}
    </section>
  );
}
