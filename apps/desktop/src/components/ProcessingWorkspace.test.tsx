// @vitest-environment jsdom

import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { AnalysisResult, MediaItem, ProcessingJob } from '../bridge';
import { ProcessingWorkspace } from './ProcessingWorkspace';

const media = [
  {
    id: 'media-a',
    relativePath: '2026/clip.mp4',
    originalFilename: 'clip.mp4',
    sha256: 'a'.repeat(64),
    captureDateProvenance: 'unknown',
    ingestDate: '2026-01-01',
    fileType: 'mp4',
    tags: [],
    projectIds: [],
    notes: '',
    technical: { sizeBytes: 10 },
    available: true,
    needsReview: false,
  },
] satisfies MediaItem[];

const jobs: ProcessingJob[] = [
  {
    schemaVersion: 1,
    id: 'job-a',
    mediaId: 'media-a',
    contentSha256: 'a'.repeat(64),
    configurationHash: 'b'.repeat(64),
    state: 'queued',
    stage: 'Awaiting worker',
    progress: 0,
    attempt: 1,
    queuedAt: '2026-01-01T00:00:00Z',
    updatedAt: '2026-01-01T00:00:00Z',
  },
];

const results: AnalysisResult[] = [
  {
    schemaVersion: 1,
    id: 'result-a',
    mediaId: 'media-a',
    contentSha256: 'a'.repeat(64),
    configurationHash: 'b'.repeat(64),
    startedAt: '2026-01-01T00:00:00Z',
    completedAt: '2026-01-01T00:00:01Z',
    provenance: {
      pipeline: 'Synthetic',
      pipelineVersion: '1',
      modelId: 'fixture',
      modelVersion: '1',
      runtime: 'none',
      configuration: {},
    },
    summary: 'A beach interview',
    transcript: [
      { startSeconds: 12, endSeconds: 14, text: 'Synthetic dialogue' },
    ],
    visualObservations: [
      {
        timestampSeconds: 20,
        kind: 'scene',
        label: 'Beach',
        detail: 'Wide shot',
      },
    ],
    extensions: {},
  },
];

const renderWorkspace = (recordings = media) => {
  const handlers = {
    onQueue: vi.fn().mockResolvedValue(undefined),
    onPauseJob: vi.fn().mockResolvedValue(undefined),
    onRetryJob: vi.fn().mockResolvedValue(undefined),
    onCancelJob: vi.fn().mockResolvedValue(undefined),
    onSetBackgroundPaused: vi.fn().mockResolvedValue(undefined),
    onOpenTimecode: vi.fn(),
  };
  render(
    <ProcessingWorkspace
      media={recordings}
      selectedMediaIds={['media-a']}
      jobs={jobs}
      results={results}
      backgroundPaused={false}
      busy={false}
      {...handlers}
    />,
  );
  return handlers;
};

describe('ProcessingWorkspace', () => {
  it('queues selected media and exposes keyboard-operable lifecycle actions', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace();
    await user.click(
      screen.getByRole('button', { name: 'Queue selected (1)' }),
    );
    expect(handlers.onQueue).toHaveBeenCalledWith(['media-a'], {
      schemaVersion: 1,
      execution: 'local-only',
      transcript: true,
      visualObservations: true,
    });
    await user.click(screen.getByRole('button', { name: 'Pause' }));
    expect(handlers.onPauseJob).toHaveBeenCalledWith('job-a');
    await user.tab();
    expect(document.activeElement).toBeInstanceOf(HTMLElement);
  });

  it('queues explicit local settings and blocks empty requests', async () => {
    const handlers = renderWorkspace();
    const user = userEvent.setup();
    const queue = screen.getByRole('button', { name: 'Queue selected (1)' });
    const visual = screen.getByRole('checkbox', {
      name: 'Visual observations',
    });
    visual.focus();
    await user.keyboard(' ');
    await user.click(queue);
    expect(handlers.onQueue).toHaveBeenCalledWith(
      ['media-a'],
      expect.objectContaining({ transcript: true, visualObservations: false }),
    );
    await user.click(screen.getByRole('checkbox', { name: 'Transcript' }));
    expect(queue).toBeDisabled();
  });

  it('keeps historical evidence searchable without navigating changed content', async () => {
    const handlers = renderWorkspace([{ ...media[0], sha256: 'c'.repeat(64) }]);
    expect(screen.getByText(/Historical result ·/)).toBeVisible();
    const jump = screen.getByRole('button', { name: /Synthetic dialogue/ });
    expect(jump).toBeDisabled();
    await userEvent.click(jump);
    expect(handlers.onOpenTimecode).not.toHaveBeenCalled();
  });

  it('searches observations and navigates to their Clip Viewer timecode', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace();
    await user.type(
      screen.getByRole('searchbox', { name: 'Search analysis results' }),
      'dialogue',
    );
    await user.click(
      screen.getByRole('button', { name: /0:12\s*Synthetic dialogue/ }),
    );
    expect(handlers.onOpenTimecode).toHaveBeenCalledWith('media-a', 12);
    await user.clear(
      screen.getByRole('searchbox', { name: 'Search analysis results' }),
    );
    await user.type(
      screen.getByRole('searchbox', { name: 'Search analysis results' }),
      'no match',
    );
    expect(screen.getByText('No results match this search.')).toBeVisible();
  });
});
