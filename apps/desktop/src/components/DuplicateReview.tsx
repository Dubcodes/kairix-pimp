import { useEffect, useMemo, useRef, useState } from 'react';
import {
  desktopBridge,
  type BackgroundOperation,
  type Catalogue,
  type DuplicateReport,
  type MediaItem,
  type ProjectUsageEvidence,
} from '../bridge';
import { formatDecimalBytes as size } from '../format-units';

type Props = {
  catalogue: Catalogue;
  usage: ProjectUsageEvidence[];
  temporaryIds?: string[];
  operations: BackgroundOperation[];
  onLocate: (id: string) => void;
};
type Candidate = {
  item: MediaItem;
  blocked: boolean;
  links: string[];
  paired?: string;
  temporary: boolean;
};
type Group = { sha256: string; sizeBytes: number; copies: Candidate[] };

function candidates(
  catalogue: Catalogue,
  usage: ProjectUsageEvidence[],
  temporaryIds?: string[],
) {
  const groups = new Map<string, Group>();
  const paths = new Map<string, number>();
  const byId = new Map(catalogue.media.map((m) => [m.id, m]));
  const pathKey = (item: MediaItem) =>
    item.relativePath.replaceAll('\\', '/').toLowerCase();
  const paired = new Map<string, string>();
  const projectNames = new Map(catalogue.projects.map((p) => [p.id, p.name]));
  const conflicts = new Set(catalogue.conflicts?.map((c) => c.entityId));
  const temporary = new Set(temporaryIds);
  const links = new Map<string, Set<string>>();
  function link(id: string, projectId: string, label: string) {
    const known = links.get(id) ?? new Set<string>();
    known.add(
      (projectNames.get(projectId) ?? 'Unknown project') + ' · ' + label,
    );
    links.set(id, known);
  }
  for (const project of catalogue.projects)
    for (const id of project.mediaIds) link(id, project.id, 'Assigned');
  for (const e of usage) {
    if (e.category)
      link(
        e.mediaId,
        e.projectId,
        {
          timeline: 'Timeline',
          imported: 'Imported',
          unverified: 'Unverified',
        }[e.category],
      );
    if (e.historical) link(e.mediaId, e.projectId, 'Historical');
    if (e.uncertain) link(e.mediaId, e.projectId, 'Uncertain');
  }
  for (const item of catalogue.media) {
    for (const id of item.projectIds) link(item.id, id, 'Assigned');
    const path = pathKey(item);
    paths.set(path, (paths.get(path) ?? 0) + 1);
    if (item.attachedAudioId) {
      paired.set(item.id, item.attachedAudioId);
      paired.set(item.attachedAudioId, item.id);
    }
  }
  for (const item of catalogue.media) {
    const sha256 = item.sha256.toLowerCase(),
      sizeBytes = item.technical.sizeBytes;
    if (
      !/^[0-9a-f]{64}$/.test(sha256) ||
      !Number.isSafeInteger(sizeBytes) ||
      sizeBytes <= 0
    )
      continue;
    const key = sha256 + '-' + sizeBytes;
    const group = groups.get(key) ?? {
      sha256,
      sizeBytes,
      copies: [] as Candidate[],
    };
    const companion = byId.get(paired.get(item.id) ?? '');
    const evidence = [...(links.get(item.id) ?? [])];
    if (companion)
      for (const label of links.get(companion.id) ?? [])
        evidence.push('Paired file · ' + label);
    group.copies.push({
      item,
      links: evidence,
      paired: companion?.relativePath,
      temporary: temporary.has(item.id),
      blocked: conflicts.has(item.id) || paths.get(pathKey(item)) !== 1,
    });
    groups.set(key, group);
  }
  return [...groups.values()]
    .filter((g) => new Set(g.copies.map((row) => pathKey(row.item))).size >= 2)
    .sort(
      (a, b) => b.sizeBytes - a.sizeBytes || a.sha256.localeCompare(b.sha256),
    );
}

const eligible = ({ item, blocked }: Candidate) => item.available && !blocked;

export function DuplicateReview({
  catalogue,
  usage,
  temporaryIds,
  operations,
  onLocate,
}: Props) {
  const groups = useMemo(
    () => candidates(catalogue, usage, temporaryIds),
    [catalogue, usage, temporaryIds],
  );
  const [search, setSearch] = useState('');
  const [position, setPosition] = useState(0);
  const [open, setOpen] = useState(false);
  const needle = search.trim().toLowerCase();
  const visible = needle
    ? groups.filter((g) =>
        g.copies.some(({ item }) =>
          item.relativePath.toLowerCase().includes(needle),
        ),
      )
    : groups;
  const index = Math.min(position, visible.length - 1);
  const group = visible[index];
  const running = operations.find((o) => o.kind === 'duplicate-review');
  const [checking, setChecking] = useState(false);
  return (
    <section
      className="backup-history duplicate-review"
      aria-label="Duplicate files"
    >
      <button
        type="button"
        aria-expanded={open}
        aria-controls="duplicate-groups"
        onClick={() => setOpen((value) => !value)}
      >
        Review duplicate files · {groups.length}{' '}
        {groups.length === 1 ? 'group' : 'groups'}
        {checking ? ' · Checking…' : ''}
      </button>
      <div id="duplicate-groups" hidden={!open}>
        <p>
          These files share a recorded size and SHA-256 at different Master Bin
          paths. Check selected copies to compare their current contents.
          Leaving Archive cancels the check. Matching files may still be needed
          by projects.
        </p>
        {!!(catalogue.issues?.length || catalogue.conflicts?.length) && (
          <p role="alert">
            Catalogue issues or conflicts may leave this review incomplete.
          </p>
        )}
        {!groups.length ? (
          <p>No matching non-empty files in the catalogue.</p>
        ) : (
          <>
            <div className="duplicate-tools">
              <input
                type="search"
                value={search}
                aria-label="Filter duplicate groups by path"
                placeholder="Find a file or folder…"
                disabled={checking}
                onChange={(e) => {
                  setSearch(e.target.value);
                  setPosition(0);
                }}
              />
              <button
                type="button"
                disabled={checking || index <= 0}
                onClick={() => setPosition(index - 1)}
              >
                Previous group
              </button>
              <button
                type="button"
                disabled={checking || index + 1 >= visible.length}
                onClick={() => setPosition(index + 1)}
              >
                Next group
              </button>
            </div>
            {group ? (
              <>
                <p role="status">
                  Group {index + 1} of {visible.length} · {group.copies.length}{' '}
                  files · {size(group.sizeBytes)} each
                </p>
                <CopyComparison
                  key={JSON.stringify([
                    group.sha256,
                    group.sizeBytes,
                    group.copies.map(({ item, blocked }) => [
                      item.id,
                      item.relativePath,
                      item.available,
                      blocked,
                    ]),
                  ])}
                  group={group}
                  onLocate={onLocate}
                  progress={running}
                  onChecking={setChecking}
                />
              </>
            ) : (
              <p role="status">No groups match this path.</p>
            )}
          </>
        )}
      </div>
    </section>
  );
}

function CopyComparison({
  group,
  onLocate,
  progress,
  onChecking,
}: {
  group: Group;
  onLocate: Props['onLocate'];
  progress?: BackgroundOperation;
  onChecking: (active: boolean) => void;
}) {
  const [selection, setSelection] = useState(() => {
    const available = group.copies.filter(eligible);
    return new Set(
      available.length <= 64 ? available.map((row) => row.item.id) : [],
    );
  });
  const active = useRef<string | undefined>(undefined);
  const [operation, setOperation] = useState<string>();
  const [stopping, setStopping] = useState(false);
  const [report, setReport] = useState<DuplicateReport>();
  const [error, setError] = useState('');
  const selected = group.copies.filter(
    (row) => eligible(row) && selection.has(row.item.id),
  );
  const total = selected.length * group.sizeBytes;
  const valid =
    selected.length >= 2 &&
    selected.length <= 64 &&
    Number.isSafeInteger(total);
  useEffect(
    () => () => {
      const id = active.current;
      if (id) {
        active.current = undefined;
        void desktopBridge.cancelBackgroundOperation(id).catch(() => undefined);
        onChecking(false);
      }
    },
    [onChecking],
  );
  async function compare() {
    if (active.current || !valid) return;
    const id = 'duplicate-review:' + crypto.randomUUID();
    active.current = id;
    setOperation(id);
    onChecking(true);
    setReport(undefined);
    setError('');
    try {
      const files = selected.map(({ item }) => ({
        mediaId: item.id,
        relativePath: item.relativePath,
      }));
      const result = await desktopBridge.verifyDuplicateGroup(id, {
        sha256: group.sha256,
        sizeBytes: group.sizeBytes,
        files,
      });
      if (active.current !== id) return;
      if (
        result.sha256 !== group.sha256 ||
        result.bytesChecked !== total ||
        result.mediaIds.length !== files.length ||
        files.some((file, i) => file.mediaId !== result.mediaIds[i]) ||
        !Number.isFinite(Date.parse(result.checkedAt))
      )
        throw new Error(
          'The result does not match the selection. Retry the check.',
        );
      setReport(result);
    } catch (reason) {
      if (active.current === id)
        setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      if (active.current === id) {
        active.current = undefined;
        setOperation(undefined);
        setStopping(false);
        onChecking(false);
      }
    }
  }
  async function cancel() {
    const id = active.current;
    if (!id) return;
    setStopping(true);
    try {
      await desktopBridge.cancelBackgroundOperation(id);
    } catch (reason) {
      if (active.current === id) {
        setError(String(reason));
        setStopping(false);
      }
    }
  }
  return (
    <div className="duplicate-comparison">
      <ul>
        {group.copies.map(({ item, links, temporary, paired, blocked }) => (
          <li key={item.id}>
            <label>
              <input
                type="checkbox"
                checked={selection.has(item.id)}
                aria-label={'Compare ' + item.relativePath}
                disabled={!!operation || blocked || !item.available}
                onChange={(e) => {
                  const next = new Set(selection);
                  if (e.target.checked) next.add(item.id);
                  else next.delete(item.id);
                  setSelection(next);
                  setReport(undefined);
                  setError('');
                }}
              />
              <strong>{item.relativePath}</strong>
            </label>
            <button
              type="button"
              aria-label={'Show ' + item.relativePath + ' in Library'}
              disabled={!!operation}
              onClick={() => onLocate(item.id)}
            >
              View in Library
            </button>
            <small>
              {item.available ? 'Available locally' : 'Unavailable locally'}
              {blocked ? ' · Identity conflict' : ''}
              {temporary ? ' · Marked for temporary storage' : ''}
              {item.needsReview ? ' · Needs review' : ''}
              {paired ? ' · Paired with ' + paired : ''}
            </small>
            <small>
              {links.length ? links.join('  /  ') : 'No known project links'}
            </small>
          </li>
        ))}
      </ul>
      {operation && progress?.id === operation && (
        <progress
          aria-label="Duplicate verification progress"
          value={progress.bytesCompleted}
          max={total}
        />
      )}
      <div className="duplicate-tools">
        {operation ? (
          <button
            type="button"
            disabled={stopping}
            onClick={() => void cancel()}
          >
            Cancel duplicate check
          </button>
        ) : (
          <button
            type="button"
            className="primary"
            disabled={!valid}
            onClick={() => void compare()}
          >
            Verify selected copies
          </button>
        )}
        <span role="status">
          {operation
            ? stopping
              ? 'Stopping…'
              : progress?.id === operation
                ? progress.stage +
                  ' · ' +
                  progress.completedItems +
                  ' / ' +
                  selected.length +
                  ' · ' +
                  size(progress.bytesCompleted) +
                  ' / ' +
                  size(total)
                : 'Starting check…'
            : valid
              ? selected.length + ' selected · ' + size(total) + ' to read'
              : 'Select 2 to 64 available copies.'}
        </span>
      </div>
      {report && (
        <p role="status" className="duplicate-result">
          Content matched for {report.mediaIds.length} selected files ·{' '}
          {size(report.bytesChecked)} checked ·{' '}
          {new Date(report.checkedAt).toLocaleString()}
        </p>
      )}
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
