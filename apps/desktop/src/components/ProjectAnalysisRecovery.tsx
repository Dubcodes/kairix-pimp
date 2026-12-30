import { useState } from 'react';
import { SearchableComboBox } from './SearchableComboBox';
import type { ProjectAnalysisReview, ProjectRecord } from '../bridge';

type Props = {
  projects: ProjectRecord[];
  disabled: boolean;
  onReview: (projectId: string) => Promise<ProjectAnalysisReview>;
  onRecover: (
    projectId: string,
    token: string,
  ) => Promise<ProjectAnalysisReview>;
};

export function ProjectAnalysisRecovery({
  projects,
  disabled,
  onReview,
  onRecover,
}: Props) {
  const [projectId, setProjectId] = useState('');
  const [report, setReport] = useState<ProjectAnalysisReview>();
  const [activity, setActivity] = useState<'review' | 'recover'>();
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState('');
  const selected = projects.find((project) => project.id === projectId);
  const busy = disabled || !!activity;
  const current =
    selected && report?.projectId === projectId ? report : undefined;

  async function check(apply: boolean) {
    if (!selected || busy || (apply && (!current || saved))) return;
    setActivity(apply ? 'recover' : 'review');
    setError('');
    setReport(undefined);
    setSaved(false);
    try {
      const response =
        apply && current
          ? await onRecover(projectId, current.token)
          : await onReview(projectId);
      if (
        !response.token ||
        response.projectId !== projectId ||
        (apply && response.token !== current?.token)
      ) {
        throw new Error(
          'The response did not match the reviewed project. Review again.',
        );
      }
      setSaved(apply);
      setReport(response);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setActivity(undefined);
    }
  }
  return (
    <section
      className="panel processing-panel analysis-recovery"
      aria-labelledby="analysis-recovery-heading"
    >
      <h3 id="analysis-recovery-heading">Recover saved analysis</h3>
      <p>
        Bring transcripts and visual observations back from a returned project.
        Only this device’s processing records will change. No media files are
        read or copied.
      </p>
      {projects.length === 0 ? (
        <p>
          Connect a returned folder in Projects to review its saved results.
        </p>
      ) : (
        <div className="analysis-recovery-controls">
          <SearchableComboBox
            label="Returned project"
            placeholder="Find a project…"
            disabled={busy}
            options={projects.map((project) => ({
              id: project.id,
              label: project.name,
              description:
                project.workingDirectory !== '.'
                  ? project.workingDirectory
                  : project.id,
            }))}
            selectedIds={selected ? [projectId] : []}
            onSelectionChange={([id]) => {
              setProjectId(id ?? '');
              setReport(undefined);
              setSaved(false);
              setError('');
            }}
          />
          <button
            type="button"
            disabled={busy || !selected}
            onClick={() => void check(false)}
          >
            Review saved results
          </button>
        </div>
      )}
      <div role="status" aria-atomic="true">
        {activity === 'review' && 'Checking project metadata…'}
        {activity === 'recover' && 'Rechecking and saving compatible results…'}
        {current && (
          <>
            <strong>
              {saved ? 'Recovery complete' : 'Review'} · {selected?.name}
            </strong>
            {current.recoverable +
              current.alreadyLocal +
              current.missing +
              current.changed +
              current.uncollected +
              current.conflicts ===
            0 ? (
              <p>No saved analysis results in this project.</p>
            ) : (
              <div className="processing-summary">
                <span>
                  {current.recoverable}{' '}
                  {saved ? 'recovered' : 'ready to recover'}
                </span>
                <span>{current.alreadyLocal} already local</span>
                <span>
                  {current.matchingJobs}{' '}
                  {saved
                    ? current.matchingJobs === 1
                      ? 'job completed'
                      : 'jobs completed'
                    : current.matchingJobs === 1
                      ? 'matching job'
                      : 'matching jobs'}
                </span>
              </div>
            )}
            {current.missing +
              current.changed +
              current.uncollected +
              current.conflicts >
              0 && (
              <ul>
                {current.missing > 0 && (
                  <li>
                    {current.missing} skipped · Recording missing from this
                    catalogue
                  </li>
                )}
                {current.changed > 0 && (
                  <li>
                    {current.changed} skipped · Recording size or content hash
                    differs
                  </li>
                )}
                {current.uncollected > 0 && (
                  <li>
                    {current.uncollected} skipped · No matching collection
                    record
                  </li>
                )}
                {current.conflicts > 0 && (
                  <li>
                    {current.conflicts} skipped · Conflicting identity or
                    analysis evidence
                  </li>
                )}
              </ul>
            )}
          </>
        )}
      </div>
      {current && !saved && current.recoverable + current.matchingJobs > 0 && (
        <button
          type="button"
          className="primary"
          disabled={busy}
          onClick={() => void check(true)}
        >
          {current.recoverable
            ? 'Recover compatible results'
            : 'Reconnect matching jobs'}
        </button>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
