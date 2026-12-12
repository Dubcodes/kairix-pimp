import { describe, expect, it } from 'vitest';
import type { IngestJob, IngestProgress } from './bridge';
import {
  hasActiveProgressJob,
  measuredIngestThroughput,
} from './ingest-progress';

const job = (state: IngestJob['state']): IngestJob => ({
  schemaVersion: 4,
  id: 'job-1',
  state,
  createdAt: '2026-12-11T00:00:00Z',
  updatedAt: '2026-12-11T00:00:00Z',
  batchTimestamp: '2026-12-11T00:00:00Z',
  files: [],
  unsupported: [],
  failures: [],
  bytesTotal: 0,
  bytesTransferred: 0,
  filesCompleted: 0,
});

const progress: IngestProgress = {
  jobId: 'job-1',
  phase: 'copying',
  currentFile: 'clip.mp4',
  filesComplete: 0,
  filesTotal: 1,
  bytesComplete: 10,
  bytesTotal: 100,
};

describe('ingest progress', () => {
  it('calculates measured throughput from persisted copy metrics', () => {
    const value = job('completed');
    value.files = [
      {
        id: 'file-1',
        mediaId: 'media-1',
        sourcePath: 'source',
        destinationPath: 'destination',
        relativePath: '20261211/clip.mp4',
        originalFilename: 'clip.mp4',
        sizeBytes: 3_000,
        bytesTransferred: 3_000,
        state: 'completed',
        metadata: {
          tags: [],
          projectIds: [],
          notes: '',
          favourite: false,
        },
        destinationBytesWritten: 3_000,
        copyDurationMillis: 1_500,
      },
    ];
    expect(measuredIngestThroughput(value)).toBe(2_000);
  });

  it('does not fabricate throughput for a zero-duration copy', () => {
    const value = job('completed');
    value.files = [
      {
        id: 'file-zero',
        mediaId: 'media-zero',
        sourcePath: 'source',
        destinationPath: 'destination',
        relativePath: '20261212/clip.mp4',
        originalFilename: 'clip.mp4',
        sizeBytes: 100,
        bytesTransferred: 100,
        state: 'completed',
        metadata: {
          tags: [],
          projectIds: [],
          notes: '',
          favourite: false,
        },
        destinationBytesWritten: 100,
        copyDurationMillis: 0,
      },
    ];
    expect(measuredIngestThroughput(value)).toBeUndefined();
  });

  it('drops transient progress after its durable job becomes terminal', () => {
    expect(hasActiveProgressJob(progress, [job('copying')])).toBe(true);
    expect(hasActiveProgressJob(progress, [job('completed')])).toBe(false);
    expect(hasActiveProgressJob(progress, [])).toBe(false);
  });
});
