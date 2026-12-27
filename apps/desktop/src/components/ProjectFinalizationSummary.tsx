import { useState } from 'react';
import type { ProjectFinalizationReport, ProjectRecord } from '../bridge';
import { formatDecimalBytes } from '../format-units';

export function Findings({
  title,
  items,
  onLocate,
}: {
  title: string;
  items: (string | { path: string; mediaId: string })[];
  onLocate?: (id: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [filter, setFilter] = useState('');
  if (!items.length) return null;
  const needle = filter.trim().toLowerCase();
  const matches = needle
    ? items.filter((value) =>
        (typeof value === 'string' ? value : value.path)
          .toLowerCase()
          .includes(needle),
      )
    : items;
  return (
    <details onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>
        {title} ({items.length})
      </summary>
      {open && (
        <>
          {items.length > 10 && (
            <input
              type="search"
              value={filter}
              aria-label={`Search ${title}`}
              placeholder="Filter these results…"
              onChange={(event) => setFilter(event.target.value)}
            />
          )}
          {matches.length ? (
            <ul>
              {matches.map((value, i) => (
                <li key={i}>
                  {typeof value === 'string' ? (
                    value
                  ) : (
                    <div className="project-review-recording">
                      <span>{value.path}</span>
                      <button
                        type="button"
                        aria-label={`Show ${value.path} in Library`}
                        onClick={() => onLocate?.(value.mediaId)}
                      >
                        View in Library
                      </button>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p role="status">No matching results</p>
          )}
        </>
      )}
    </details>
  );
}

export function ProjectFinalizationSummary({
  report,
  projects,
  source,
  onLocate,
  onClose,
}: {
  onLocate: (id: string) => void;
  onClose?: () => void;
  report: ProjectFinalizationReport;
  projects: ProjectRecord[];
  source: 'review' | 'saved';
}) {
  const {
    coverage,
    collectedRecordings,
    sharedWithUnfinishedProjects,
    missingFiles,
    unresolvedDependencies,
  } = report;
  const projectNames = new Map(
    projects.map((project) => [project.id, project.name]),
  );
  const mediaNames = new Map(
    collectedRecordings.map((item) => [item.mediaId, item.masterRelativePath]),
  );
  for (const item of coverage?.uncollected ?? [])
    mediaNames.set(item.mediaId, item.masterRelativePath);
  const saved = source === 'saved';
  const check = saved ? undefined : coverage?.archiveCheck;
  const needsReview =
    check &&
    (report.premiereEvidenceState !== 'current' ||
      !check.relativeMatches.length ||
      check.outsideProject.length ||
      check.absoluteLocal.length ||
      report.issues.length ||
      missingFiles.length ||
      unresolvedDependencies.length ||
      coverage?.uncollected.length);
  return (
    <section
      className="project-finalization-report"
      aria-label="Project finalization report"
    >
      <div className="section-head">
        <div>
          <h3>
            {saved
              ? 'Saved finalization report'
              : check
                ? 'Archive dependency check'
                : 'Read-only project review'}
          </h3>
          <span>
            {projectNames.get(report.projectId) ?? report.projectId} ·{' '}
            {new Date(report.generatedAt).toLocaleString()}
          </span>
        </div>
        <span>
          Premiere evidence · {report.premiereEvidenceState || 'unknown'}
        </span>
        {onClose && (
          <button type="button" onClick={onClose}>
            Close review
          </button>
        )}
      </div>
      {saved ? (
        <p>
          Historical snapshot from .pimp-project-metadata.json. Run a new review
          to check the current files.
        </p>
      ) : check ? (
        <div className="archive-check-result">
          <p role="status">
            <strong>
              {needsReview
                ? 'Dependencies need review'
                : 'All recognized paths have matching relative copies'}
            </strong>
            {' · '}
            {check.relativeMatches.length} relative{' '}
            {check.relativeMatches.length === 1 ? 'match' : 'matches'} ·{' '}
            {check.outsideProject.length} outside the project ·{' '}
            {check.absoluteLocal.length} absolute{' '}
            {check.absoluteLocal.length === 1 ? 'path' : 'paths'} inside
          </p>
          <p>
            {check.outsideProject.length > 0 &&
              'Review outside links for relinking in Premiere. '}
            {check.absoluteLocal.length > 0 &&
              'Absolute paths may break after a move. '}
            Test a restored copy in Premiere with the original media offline.
          </p>
        </div>
      ) : (
        <p role="status">
          Review finished. Project status, media and portable metadata are
          unchanged.
        </p>
      )}
      {coverage ? (
        <p>
          {coverage.mainPremiereProject ?? 'No main Premiere file selected'} ·{' '}
          {formatDecimalBytes(coverage.bytesHashed)} hashed ·{' '}
          {coverage.reusedMatches} previous matches reused
        </p>
      ) : (
        <p>
          This report predates collection coverage. Run a review to check for
          unmatched files.
        </p>
      )}
      <div className="project-summary-grid">
        <div>
          <span>Matched project files</span>
          <strong>{collectedRecordings.length}</strong>
        </div>
        <div>
          <span>Without a matched copy</span>
          <strong
            className={
              coverage?.uncollected.length ? 'review-attention' : undefined
            }
          >
            {coverage?.uncollected.length ?? 'Unknown'}
          </strong>
        </div>
        <div>
          <span>Missing files</span>
          <strong
            className={missingFiles.length ? 'review-attention' : undefined}
          >
            {missingFiles.length}
          </strong>
        </div>
        <div>
          <span>Unresolved dependencies</span>
          <strong
            className={
              unresolvedDependencies.length ? 'review-attention' : undefined
            }
          >
            {unresolvedDependencies.length}
          </strong>
        </div>
        <div>
          <span>Shared with active projects</span>
          <strong>{sharedWithUnfinishedProjects.length}</strong>
        </div>
      </div>
      {check && (
        <>
          <Findings
            title="Outside the project folder"
            items={check.outsideProject}
          />
          <Findings
            title="Absolute paths inside the project"
            items={check.absoluteLocal}
          />
          <Findings
            title="Relative paths with verified copies"
            items={check.relativeMatches}
          />
        </>
      )}
      <Findings title="Review issues" items={report.issues} />
      <Findings title="Missing file paths" items={missingFiles} />
      <Findings title="Unresolved paths" items={unresolvedDependencies} />
      <Findings
        title="Linked files without a matched project copy"
        onLocate={onLocate}
        items={
          coverage?.uncollected.map((item) => ({
            path: item.masterRelativePath,
            mediaId: item.mediaId,
          })) ?? []
        }
      />
      <Findings
        title="Other active project assignments"
        items={sharedWithUnfinishedProjects.map(
          (item) =>
            `${mediaNames.get(item.mediaId) ?? item.mediaId} — ${item.unfinishedProjectIds.map((id) => projectNames.get(id) ?? id).join(', ')}`,
        )}
      />
      <Findings
        title="Matched project and Master Bin paths"
        items={collectedRecordings.map(
          (item) =>
            `${item.projectRelativePath} → ${item.masterRelativePath} · ${formatDecimalBytes(item.sizeBytes)}`,
        )}
      />
      <p className="project-finalization-safety">
        Completion records workflow intent only. It does not verify an
        independent archive and never authorizes deletion.
      </p>
    </section>
  );
}
