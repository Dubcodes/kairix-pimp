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

const renderWorkspace = (
  recordings: MediaItem[] = media,
  selected = ['media-a'],
  queue: ProcessingJob[] = jobs,
) => {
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
      selectedMediaIds={selected}
      jobs={queue}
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
    expect(handlers.onQueue).toHaveBeenCalledWith([
      {
        mediaId: 'media-a',
        contentSha256: media[0].sha256,
        configuration: {
          audioInput: { mediaId: 'media-a', contentSha256: media[0].sha256 },
          schemaVersion: 1,
          execution: 'local-only',
          transcript: true,
          visualObservations: true,
        },
      },
    ]);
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
    expect(handlers.onQueue).toHaveBeenCalledWith([
      expect.objectContaining({
        configuration: expect.objectContaining({
          transcript: true,
          visualObservations: false,
        }),
      }),
    ]);
    await user.click(screen.getByRole('checkbox', { name: 'Transcript' }));
    expect(queue).toBeDisabled();
  });

  const paired = [
    { ...media[0], attachedAudioId: 'wav' },
    {
      ...media[0],
      id: 'wav',
      originalFilename: 'clip.wav',
      fileType: 'wav',
      sha256: 'b'.repeat(64),
      technical: { sizeBytes: 12, hasAudio: true },
    },
  ];
  it('previews a paired WAV and binds the chosen audio identity to the video', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    const picker = screen.getByRole('combobox', { name: 'Transcript audio' });
    expect(picker).toHaveValue('paired');
    expect(screen.getByText(/1 paired WAV .*clip.wav/)).toBeVisible();
    const queue = screen.getByRole('button', { name: 'Queue selected (1)' });
    await user.click(queue);
    expect(handlers.onQueue.mock.calls[0][0][0]).toMatchObject({
      mediaId: 'media-a',
      configuration: {
        audioInput: { mediaId: 'wav', contentSha256: 'b'.repeat(64) },
      },
    });
    picker.focus();
    await user.selectOptions(picker, 'recording');
    await user.tab();
    expect(queue).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(
      handlers.onQueue.mock.calls[1][0][0].configuration.audioInput.mediaId,
    ).toBe('media-a');
  });

  it('blocks an offline pair and allows an explicit visual-only request', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace([
      paired[0],
      { ...paired[1], available: false },
    ]);
    const queue = screen.getByRole('button', { name: 'Queue selected (1)' });
    expect(screen.getByText(/needs its paired WAV/)).toBeVisible();
    expect(queue).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: 'Transcript' }));
    expect(
      screen.queryByRole('combobox', { name: 'Transcript audio' }),
    ).toBeNull();
    await user.click(queue);
    expect(
      handlers.onQueue.mock.calls[0][0][0].configuration,
    ).not.toHaveProperty('audioInput');
  });

  it('blocks the entire selection if a recording is silent', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(
      [
        ...media,
        {
          ...media[0],
          id: 'silent',
          technical: { sizeBytes: 30, hasAudio: false },
        },
      ],
      ['media-a', 'silent'],
    );
    const queue = screen.getByRole('button', { name: 'Queue selected (2)' });
    expect(screen.getByText(/no usable audio/)).toBeVisible();
    expect(queue).toBeDisabled();
    await user.click(queue);
    expect(handlers.onQueue).not.toHaveBeenCalled();
  });

  it('prevents retry after the chosen WAV changes', () => {
    renderWorkspace(
      paired,
      ['media-a'],
      [
        {
          ...jobs[0],
          state: 'paused',
          configuration: {
            schemaVersion: 1,
            transcript: true,
            visualObservations: false,
            execution: 'local-only',
            audioInput: { mediaId: 'wav', contentSha256: 'd'.repeat(64) },
          },
        },
      ],
    );
    expect(screen.getByText(/Audio changed or unpaired/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Retry' })).toBeDisabled();
  });

  it('keeps historical evidence searchable without navigating changed content', async () => {
    const handlers = renderWorkspace([{ ...media[0], sha256: 'c'.repeat(64) }]);
    expect(screen.getByText(/Historical result ·/)).toBeVisible();
    const jump = screen.getByRole('button', { name: /Synthetic dialogue/ });
    expect(jump).toBeDisabled();
    await userEvent.click(jump);
    expect(handlers.onOpenTimecode).not.toHaveBeenCalled();
  });

  it('keeps offline analysis searchable with transcript and visual jumps disabled', async () => {
    const handlers = renderWorkspace([{ ...media[0], available: false }]);
    const user = userEvent.setup();
    await user.type(
      screen.getByRole('searchbox', { name: 'Search analysis results' }),
      'dialogue',
    );
    expect(screen.getByText(/Recording offline/)).toBeVisible();
    expect(screen.queryByText(/Historical result ·/)).not.toBeInTheDocument();
    for (const name of [/Synthetic dialogue/, /Wide shot/]) {
      const jump = screen.getByRole('button', { name });
      expect(jump).toBeDisabled();
      await user.click(jump);
    }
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
