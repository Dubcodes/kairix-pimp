import type { IngestJob, IngestProgress } from './bridge';

const activeIngestStates = new Set(['queued', 'copying', 'verifying']);

export const measuredIngestThroughput = (job: IngestJob) => {
  const bytes = job.files.reduce(
    (total, file) => total + (file.destinationBytesWritten ?? 0),
    0,
  );
  const milliseconds = job.files.reduce(
    (total, file) => total + (file.copyDurationMillis ?? 0),
    0,
  );
  return bytes > 0 && milliseconds > 0
    ? Math.round((bytes * 1_000) / milliseconds)
    : undefined;
};

export const hasActiveProgressJob = (
  progress: IngestProgress,
  jobs: IngestJob[],
) =>
  jobs.some(
    (job) => job.id === progress.jobId && activeIngestStates.has(job.state),
  );
