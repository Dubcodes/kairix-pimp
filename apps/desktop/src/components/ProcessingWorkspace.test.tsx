// @vitest-environment jsdom

import { fireEvent, render, screen } from '@testing-library/react';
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
    onCheckAudioTiming: vi.fn(),
    onCancelAudioTiming: vi.fn().mockResolvedValue(undefined),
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
  const report = {
    token: 'review',
    codec: 'pcm_s16le',
    channels: 1,
    sampleRate: 44100,
    basis: 'manual',
    timeline: {
      streamIndex: 0,
      recordingMs: 3000,
      audioMs: 2000,
      offsetMs: -500,
      recordingStartMs: 0,
      audioStartMs: 500,
      overlapMs: 1500,
    },
  };
  const preview = {
    ...report,
    sample: {
      recordingStartMs: 0,
      audioStartMs: 500,
      sampleRate: 16000,
      pcm: btoa('\x00\x80'.repeat(24000)),
    },
  };

  it('prepares on request, plays signed PCM by keyboard and closes audio on edits', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    handlers.onCheckAudioTiming
      .mockResolvedValueOnce(report)
      .mockResolvedValueOnce(preview);
    const values = new Float32Array(24000);
    const start = vi.fn();
    const close = vi.fn().mockResolvedValue(undefined);
    const createBuffer = vi.fn(() => ({ getChannelData: () => values }));
    vi.stubGlobal(
      'AudioContext',
      class {
        createBuffer = createBuffer;
        createBufferSource = () => ({ connect: vi.fn(), start });
        resume = async () => {};
        close = close;
      },
    );
    try {
      const offset = screen.getByRole('textbox', { name: 'WAV offset (ms)' });
      await user.type(offset, '-500');
      await user.click(
        screen.getByRole('button', { name: 'Check audio timing' }),
      );
      expect(handlers.onCheckAudioTiming).toHaveBeenCalledTimes(1);
      expect(screen.queryByRole('slider')).toBeNull();
      screen.getByRole('button', { name: 'Prepare sample' }).focus();
      await user.keyboard('{Enter}');
      expect(handlers.onCheckAudioTiming).toHaveBeenLastCalledWith(
        handlers.onCheckAudioTiming.mock.calls[0][0],
        expect.any(String),
        { token: 'review', cursorMs: 0 },
      );
      expect(createBuffer).not.toHaveBeenCalled();
      expect(screen.getByRole('button', { name: 'Play sample' })).toHaveFocus();
      await user.keyboard(' ');
      expect(createBuffer).toHaveBeenCalledWith(1, 24000, 16000);
      expect(values[0]).toBe(-1);
      expect(start).toHaveBeenCalledOnce();
      await user.click(screen.getByRole('button', { name: 'Stop sample' }));
      expect(close).toHaveBeenCalledOnce();
      await user.keyboard('{Enter}');
      await user.clear(offset);
      expect(close).toHaveBeenCalledTimes(2);
      expect(screen.queryByRole('region', { name: 'Audio sample' })).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('maps the last sample position to the recording and rejects stale and short replies', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    const long = {
      ...report,
      timeline: {
        ...report.timeline,
        recordingMs: 20000,
        audioMs: 16000,
        offsetMs: 500,
        recordingStartMs: 500,
        audioStartMs: 0,
        overlapMs: 16000,
      },
    };
    const reply = {
      ...long,
      sample: { ...preview.sample, recordingStartMs: 6500, audioStartMs: 6000 },
    };
    handlers.onCheckAudioTiming
      .mockResolvedValueOnce(long)
      .mockResolvedValueOnce({ ...reply, token: 'stale' })
      .mockResolvedValueOnce(reply);
    await user.click(
      screen.getByRole('button', { name: 'Check audio timing' }),
    );
    const slider = screen.getByRole('slider', { name: 'Sample start' });
    await user.tab();
    await user.tab();
    expect(slider).toHaveFocus();
    fireEvent.change(slider, { target: { value: '6000' } });
    expect(slider).toHaveAttribute('aria-valuetext', '0:06.500');
    expect(
      screen.getByText(/Audio sample · 0:06.500 to 0:16.500/),
    ).toBeVisible();
    const button = screen.getByRole('button', { name: 'Prepare sample' });
    await user.click(button);
    expect(handlers.onCheckAudioTiming.mock.calls[1][2]).toEqual({
      token: 'review',
      cursorMs: 6000,
    });
    expect(screen.getByRole('alert')).toHaveTextContent(/no longer matches/);
    await user.click(button);
    expect(screen.getByRole('alert')).toHaveTextContent(/Incomplete/);
    expect(screen.queryByRole('button', { name: 'Play sample' })).toBeNull();
  });

  it('cancels sample preparation and discards late replies', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    let finish!: (data: typeof preview) => void;
    handlers.onCheckAudioTiming
      .mockResolvedValueOnce(report)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          finish = resolve;
        }),
      );
    await user.click(
      screen.getByRole('button', { name: 'Check audio timing' }),
    );
    await user.click(screen.getByRole('button', { name: 'Prepare sample' }));
    expect(screen.getByText(/Preparing audio sample/)).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancel sample' }));
    expect(handlers.onCancelAudioTiming).toHaveBeenCalledWith(
      handlers.onCheckAudioTiming.mock.calls[1][1],
    );
    finish(preview);
    expect(await screen.findByText('Sample cancelled.')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Play sample' })).toBeNull();
  });

  it('checks a signed WAV offset by keyboard and binds it to the queued request', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    handlers.onCheckAudioTiming.mockResolvedValue(report);
    const offset = screen.getByRole('textbox', { name: 'WAV offset (ms)' });
    expect(offset).toHaveAccessibleDescription(/negative offset/);
    await user.type(offset, '-500');
    const queue = screen.getByRole('button', { name: 'Queue selected (1)' });
    expect(queue).toBeDisabled();
    await user.tab();
    expect(
      screen.getByRole('button', { name: 'Check audio timing' }),
    ).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(
      await screen.findByText(/Audio covers 0:00.000 to 0:01.500/),
    ).toBeVisible();
    expect(screen.getByText(/Uncovered at end · 0:01.500/)).toBeVisible();
    expect(
      screen.getByText(/Audio outside the recording · 0:00.500/),
    ).toBeVisible();
    await user.click(queue);
    expect(
      handlers.onQueue.mock.calls[0][0][0].configuration.audioInput.offsetMs,
    ).toBe(-500);
    await user.type(offset, '1');
    expect(screen.queryByText(/Audio covers/)).toBeNull();
    expect(queue).toBeDisabled();
    await user.click(
      screen.getByRole('button', { name: 'Clear timing check' }),
    );
    expect(queue).toBeEnabled();
  });

  it('rejects an invalid offset and clears failures when switching sources', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    handlers.onCheckAudioTiming.mockRejectedValue('No overlap');
    const offset = screen.getByRole('textbox', { name: 'WAV offset (ms)' });
    const button = screen.getByRole('button', { name: 'Check audio timing' });
    await user.type(offset, '3.5');
    expect(button).toBeDisabled();
    expect(offset).toHaveAttribute('aria-invalid', 'true');
    await user.clear(offset);
    await user.type(offset, '4500');
    await user.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('No overlap');
    expect(
      screen.getByRole('button', { name: 'Queue selected (1)' }),
    ).toBeDisabled();
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Transcript audio' }),
      'recording',
    );
    expect(screen.queryByRole('alert')).toBeNull();
    expect(
      screen.queryByRole('textbox', { name: 'WAV offset (ms)' }),
    ).toBeNull();
    await user.click(
      screen.getByRole('button', { name: 'Queue selected (1)' }),
    );
    expect(
      handlers.onQueue.mock.calls[0][0][0].configuration.audioInput,
    ).not.toHaveProperty('offsetMs');
  });

  it('cancels the active check and drops late results', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    let finish!: (data: typeof report) => void;
    handlers.onCheckAudioTiming.mockReturnValue(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    await user.click(
      screen.getByRole('button', { name: 'Check audio timing' }),
    );
    expect(screen.getByText(/Reading audio/)).toBeVisible();
    await user.click(
      screen.getByRole('button', { name: 'Cancel timing check' }),
    );
    expect(handlers.onCancelAudioTiming).toHaveBeenCalledWith(
      handlers.onCheckAudioTiming.mock.calls[0][1],
    );
    finish(report);
    expect(await screen.findByText('Timing check cancelled.')).toBeVisible();
    expect(screen.queryByText(/Audio covers/)).toBeNull();
  });

  it('labels assumed synchronization and discards the report on source changes', async () => {
    const user = userEvent.setup();
    const handlers = renderWorkspace(paired);
    handlers.onCheckAudioTiming.mockResolvedValue({
      ...report,
      basis: 'assumed',
      timeline: {
        ...report.timeline,
        audioStartMs: 0,
        offsetMs: 0,
        overlapMs: 2000,
      },
    });
    await user.click(
      screen.getByRole('button', { name: 'Check audio timing' }),
    );
    expect(
      await screen.findByText(/Assumes both files start together/),
    ).toBeVisible();
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Transcript audio' }),
      'recording',
    );
    expect(screen.queryByText(/Assumes both/)).toBeNull();
  });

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
