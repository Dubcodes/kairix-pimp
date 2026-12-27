import type { RestoreTestResult } from '../bridge';
import { formatDecimalBytes } from '../format-units';
import { Findings } from './ProjectFinalizationSummary';

export function RestoreTestReport({ result }: { result: RestoreTestResult }) {
  const requiresReview = ({
    findings,
  }: RestoreTestResult['projects'][number]) =>
    !findings.check.relativeMatches.length ||
    findings.check.absoluteLocal.length > 0 ||
    findings.check.outsideProject.length > 0 ||
    findings.missing.length > 0 ||
    findings.unresolved.length > 0 ||
    findings.issues.length > 0;
  const attention = result.projects.filter(requiresReview).length;
  return (
    <section
      className="restore-test-report project-finalization-report"
      aria-label="Restore test report"
    >
      <div>
        <h4>Restored files verified</h4>
        <p role="status">
          {result.filesVerified} {result.filesVerified === 1 ? 'file' : 'files'}{' '}
          · {formatDecimalBytes(result.bytesVerified)} ·{' '}
          {new Date(result.verifiedAt).toLocaleString()}
        </p>
        <p>{result.restorePath}</p>
        {attention > 0 && (
          <p className="restore-attention">
            Projects needing review · {attention} of {result.projects.length}
          </p>
        )}
      </div>
      {!result.projectCount && (
        <p>
          No eligible top-level Premiere project was found. Dependency coverage
          is unknown.
        </p>
      )}
      {result.projectCount > result.projects.length && (
        <p role="alert">
          Only {result.projects.length} of {result.projectCount} saved projects
          were inspected. Coverage is incomplete.
        </p>
      )}
      {result.projects.map((project) => {
        const { projectFile, findings } = project;
        const { check, missing, unresolved, issues } = findings;
        const review = requiresReview(project);
        return (
          <div
            className={
              review
                ? 'restore-project-result has-issues'
                : 'restore-project-result'
            }
            key={projectFile}
          >
            <strong>{projectFile}</strong>
            <p>
              {review
                ? 'Dependencies need review'
                : 'All recognized relative paths match the restored files'}
            </p>
            <Findings title="Inspection issues" items={issues} />
            <Findings
              title="Outside the restored folder"
              items={check.outsideProject}
            />
            <Findings
              title="Absolute paths inside the restored folder"
              items={check.absoluteLocal}
            />
            <Findings
              title="Missing from the restored folder"
              items={missing}
            />
            <Findings title="Unresolved references" items={unresolved} />
            <Findings
              title="Matched relative paths"
              items={check.relativeMatches}
            />
          </div>
        );
      })}
      <p>
        File verification alone cannot establish archive independence. Test
        playback in Premiere with the originals offline. Cleanup remains
        disabled.
      </p>
    </section>
  );
}
