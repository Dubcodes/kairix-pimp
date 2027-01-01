import { useMemo, useState } from 'react';
import type {
  AnalysisResult,
  MediaItem,
  ProcessingConfiguration,
  ProcessingRequest,
  ProcessingJob,
} from '../bridge';

import { useAudioTiming, type TimingActions } from './AudioTiming';

interface Props extends TimingActions {
  recovery?: import('react').ReactNode;
  media: MediaItem[];
  selectedMediaIds: string[];
  jobs: ProcessingJob[];
  results: AnalysisResult[];
  backgroundPaused: boolean;
  busy: boolean;
  onQueue: (requests: ProcessingRequest[]) => Promise<void>;
  onPauseJob: (jobId: string) => Promise<void>;
  onRetryJob: (jobId: string) => Promise<void>;
  onCancelJob: (jobId: string) => Promise<void>;
  onSetBackgroundPaused: (paused: boolean) => Promise<void>;
  onOpenTimecode: (mediaId: string, seconds: number) => void;
}

const timecode = (seconds: number) => {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
};

export function ProcessingWorkspace({
  recovery,
  media,
  selectedMediaIds,
  jobs,
  results,
  backgroundPaused,
  busy,
  onCheckAudioTiming,
  onCancelAudioTiming,
  onQueue,
  onPauseJob,
  onRetryJob,
  onCancelJob,
  onSetBackgroundPaused,
  onOpenTimecode,
}: Props) {
  const [transcript, setTranscript] = useState(true);
  const [visual, setVisual] = useState(true);
  const [query, setQuery] = useState('');
  const mediaById = useMemo(
    () => new Map(media.map((item) => [item.id, item])),
    [media],
  );
  const currentContent = (item: ProcessingJob | AnalysisResult) =>
    mediaById.get(item.mediaId)?.sha256.toLowerCase() ===
    item.contentSha256.toLowerCase();
  const canPlay = (result: AnalysisResult) =>
    currentContent(result) && mediaById.get(result.mediaId)?.available;
  const currentCount = results.filter(currentContent).length;
  const searchable = query.trim().toLocaleLowerCase();
  const visibleResults = useMemo(
    () =>
      results.filter((result) => {
        if (!searchable) return true;
        const filename = mediaById.get(result.mediaId)?.originalFilename ?? '';
        return [
          filename,
          result.summary,
          result.provenance.pipeline,
          ...result.transcript.map((segment) => segment.text),
          ...result.visualObservations.flatMap((item) => [
            item.kind,
            item.label,
            item.detail,
          ]),
        ].some((value) => value.toLocaleLowerCase().includes(searchable));
      }),
    [mediaById, results, searchable],
  );
  const [preferWav, setPreferWav] = useState(true);
  const { requests, issues, paired, unconfirmed } = useMemo(() => {
    const requests: ProcessingRequest[] = [];
    const issues: string[] = [];
    let paired = 0;
    let unconfirmed = 0;
    for (const id of selectedMediaIds) {
      const item = mediaById.get(id);
      if (!item?.available || item.needsReview) {
        issues.push(
          (item?.originalFilename ?? id) +
            ' needs review or is offline. Check the Library selection.',
        );
        continue;
      }
      const configuration: ProcessingConfiguration = {
        schemaVersion: 1,
        execution: 'local-only',
        transcript,
        visualObservations: visual,
      };
      if (transcript) {
        const usePair = preferWav && !!item.attachedAudioId;
        const audio = usePair ? mediaById.get(item.attachedAudioId!) : item;
        if (
          !audio?.available ||
          audio.needsReview ||
          audio.technical.hasAudio === false ||
          (usePair && audio.fileType.toLowerCase() !== 'wav')
        ) {
          issues.push(
            item.originalFilename +
              (usePair
                ? ' needs its paired WAV. Reconnect it or choose recording audio.'
                : ' has no usable audio. Choose a paired WAV or turn off Transcript.'),
          );
          continue;
        }
        if (usePair) paired++;
        if (audio.technical.hasAudio == null) unconfirmed++;
        configuration.audioInput = {
          mediaId: audio.id,
          contentSha256: audio.sha256.toLowerCase(),
        };
      }
      requests.push({
        mediaId: id,
        contentSha256: item.sha256.toLowerCase(),
        configuration,
      });
    }
    return { requests, issues, paired, unconfirmed };
  }, [selectedMediaIds, mediaById, transcript, visual, preferWav]);

  const timing = useAudioTiming(
    transcript && selectedMediaIds.length === 1 ? requests[0] : undefined,
    busy,
    onCheckAudioTiming,
    onCancelAudioTiming,
  );
  const inputIssue = (job: ProcessingJob) => {
    const item = mediaById.get(job.mediaId);
    if (!item?.available || item.needsReview)
      return 'Check recording availability in the Library.';
    if (!job.configuration?.transcript) return;
    const input = job.configuration.audioInput;
    if (!input) return 'Choose the transcript audio by queueing a new request.';
    const audio = mediaById.get(input.mediaId);
    if (
      !audio ||
      (audio.id !== item.id && item.attachedAudioId !== audio.id) ||
      audio.sha256.toLowerCase() !== input.contentSha256.toLowerCase()
    )
      return 'Audio changed or unpaired. Queue a new request.';
    if (
      !audio.available ||
      audio.needsReview ||
      audio.technical.hasAudio === false
    )
      return 'Check the saved audio source in the Library.';
  };

  return (
    <section className="processing-workspace" aria-label="Local processing">
      <div className="section-head processing-head">
        <div>
          <h2>Local processing</h2>
          <span>
            Persistent, low-priority jobs and compatible result review. PIMP
            Light contains no models or inference runtime.
          </span>
        </div>
        <div className="processing-actions">
          <label>
            <input
              type="checkbox"
              disabled={busy}
              checked={transcript}
              onChange={(event) => setTranscript(event.target.checked)}
            />{' '}
            Transcript
          </label>
          <label>
            <input
              type="checkbox"
              disabled={busy}
              checked={visual}
              onChange={(event) => setVisual(event.target.checked)}
            />{' '}
            Visual observations
          </label>
          {transcript && (
            <label>
              Transcript audio
              <select
                value={preferWav ? 'paired' : 'recording'}
                disabled={busy}
                onChange={(event) =>
                  setPreferWav(event.target.value === 'paired')
                }
              >
                <option value="paired">Prefer paired WAV</option>
                <option value="recording">Recording audio</option>
              </select>
            </label>
          )}
          <button
            type="button"
            disabled={
              busy ||
              timing.blocked ||
              requests.length === 0 ||
              issues.length > 0 ||
              (!transcript && !visual)
            }
            onClick={() =>
              void onQueue(timing.configured ? [timing.configured] : requests)
            }
          >
            Queue selected ({selectedMediaIds.length})
          </button>
          <button
            type="button"
            aria-pressed={backgroundPaused}
            disabled={busy}
            onClick={() => void onSetBackgroundPaused(!backgroundPaused)}
          >
            {backgroundPaused
              ? 'Resume background work'
              : 'Pause background work'}
          </button>
        </div>
      </div>

      {selectedMediaIds.length > 0 && (transcript || issues.length > 0) && (
        <div role="status" className="processing-inputs">
          {transcript && requests.length > 0 && (
            <span>
              {paired} paired WAV · {requests.length - paired} recording audio
              {requests.length === 1 &&
                ' · ' +
                  mediaById.get(requests[0].configuration.audioInput!.mediaId)
                    ?.originalFilename}
              {unconfirmed > 0 &&
                ' · Audio stream unconfirmed for ' + unconfirmed}
            </span>
          )}
          {issues.length > 0 && (
            <span>
              {issues[0]}
              {issues.length > 1 &&
                ' And ' + (issues.length - 1) + ' more.'}{' '}
              Nothing will be queued until resolved.
            </span>
          )}
        </div>
      )}

      {timing.panel}
      <div className="processing-summary" role="status">
        <span>
          {jobs.filter((job) => job.state === 'queued').length} queued
        </span>
        <span>
          {jobs.filter((job) => job.state === 'paused').length} paused
        </span>
        <span>{currentCount} current results</span>
        {currentCount < results.length && (
          <span>{results.length - currentCount} historical results</span>
        )}
      </div>

      {recovery}
      <section
        className="panel processing-panel"
        aria-labelledby="processing-jobs-title"
      >
        <div className="section-head">
          <div>
            <h3 id="processing-jobs-title">Queue</h3>
            <span>
              Retry uses the saved settings for the same recording content.
            </span>
          </div>
        </div>
        {jobs.length === 0 ? (
          <p className="empty-state">
            Select recordings in Library to queue them here. New jobs wait for a
            compatible local worker.
          </p>
        ) : (
          <div className="processing-list">
            {jobs.map((job) => (
              <article key={job.id} className="processing-row">
                <div>
                  <strong>
                    {mediaById.get(job.mediaId)?.originalFilename ??
                      job.mediaId}
                  </strong>
                  <span>
                    {job.state} · {job.stage} · attempt {job.attempt}
                  </span>
                  {job.configuration ? (
                    <small>
                      {[
                        job.configuration.transcript && 'Transcript',
                        job.configuration.visualObservations &&
                          'Visual observations',
                      ]
                        .filter(Boolean)
                        .join(' · ')}{' '}
                      · Local only
                    </small>
                  ) : (
                    <small>Original settings unavailable</small>
                  )}
                  {job.configuration?.audioInput && (
                    <small>
                      {job.configuration.audioInput.mediaId === job.mediaId
                        ? 'Recording audio'
                        : 'Paired WAV'}{' '}
                      ·{' '}
                      {mediaById.get(job.configuration.audioInput.mediaId)
                        ?.originalFilename ??
                        job.configuration.audioInput.mediaId}
                      {job.configuration.audioInput.offsetMs != null &&
                        ' · WAV offset ' +
                          job.configuration.audioInput.offsetMs +
                          ' ms'}
                    </small>
                  )}
                  {job.state !== 'completed' && currentContent(job) && (
                    <small>{inputIssue(job)}</small>
                  )}
                  {!currentContent(job) && (
                    <small>Historical job · Recording changed or missing</small>
                  )}
                  {job.error && <small role="alert">{job.error}</small>}
                </div>
                <progress
                  aria-label={`Processing progress for ${mediaById.get(job.mediaId)?.originalFilename ?? job.mediaId}`}
                  max={1}
                  value={job.progress}
                />
                <div className="processing-row-actions">
                  {['queued', 'running', 'interrupted'].includes(job.state) && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void onPauseJob(job.id)}
                    >
                      Pause
                    </button>
                  )}
                  {['paused', 'interrupted', 'failed', 'cancelled'].includes(
                    job.state,
                  ) && (
                    <button
                      type="button"
                      disabled={
                        busy ||
                        !job.configuration ||
                        !currentContent(job) ||
                        !!inputIssue(job)
                      }
                      onClick={() => void onRetryJob(job.id)}
                    >
                      Retry
                    </button>
                  )}
                  {!['completed', 'cancelled'].includes(job.state) && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void onCancelJob(job.id)}
                    >
                      Cancel
                    </button>
                  )}
                </div>
              </article>
            ))}
          </div>
        )}
      </section>

      <section
        className="panel processing-panel"
        aria-labelledby="analysis-results-title"
      >
        <div className="section-head processing-results-head">
          <div>
            <h3 id="analysis-results-title">Results</h3>
            <span>Read-only transcript and visual observations.</span>
          </div>
          <label>
            <span className="sr-only">Search analysis results</span>
            <input
              type="search"
              value={query}
              placeholder="Search transcripts and observations"
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>
        </div>
        {visibleResults.length === 0 ? (
          <p className="empty-state">
            {results.length === 0
              ? 'No compatible analysis results are registered on this device.'
              : 'No results match this search.'}
          </p>
        ) : (
          <div className="processing-results">
            {visibleResults.map((result) => (
              <article key={result.id} className="analysis-result">
                <header>
                  <div>
                    <strong>
                      {mediaById.get(result.mediaId)?.originalFilename ??
                        result.mediaId}
                    </strong>
                    <span>
                      {result.provenance.pipeline}{' '}
                      {result.provenance.pipelineVersion} ·{' '}
                      {result.provenance.modelId}{' '}
                      {result.provenance.modelVersion}
                    </span>
                  </div>
                  <time dateTime={result.completedAt}>
                    {new Date(result.completedAt).toLocaleString()}
                  </time>
                </header>
                {!currentContent(result) && (
                  <p>
                    Historical result · Recording changed or missing. Timecode
                    navigation is unavailable.
                  </p>
                )}
                {currentContent(result) && !canPlay(result) && (
                  <p>
                    Recording offline · Reconnect the recording to jump to a
                    timecode.
                  </p>
                )}
                {result.summary && <p>{result.summary}</p>}
                {[...result.transcript]
                  .sort((a, b) => a.startSeconds - b.startSeconds)
                  .map((segment, index) => (
                    <button
                      type="button"
                      className="analysis-observation"
                      disabled={!canPlay(result)}
                      key={`${segment.startSeconds}-${index}`}
                      onClick={() =>
                        onOpenTimecode(result.mediaId, segment.startSeconds)
                      }
                    >
                      <time>{timecode(segment.startSeconds)}</time>
                      <span>{segment.text}</span>
                    </button>
                  ))}
                {[...result.visualObservations]
                  .sort((a, b) => a.timestampSeconds - b.timestampSeconds)
                  .map((observation, index) => (
                    <button
                      type="button"
                      className="analysis-observation"
                      disabled={!canPlay(result)}
                      key={`${observation.timestampSeconds}-${index}`}
                      onClick={() =>
                        onOpenTimecode(
                          result.mediaId,
                          observation.timestampSeconds,
                        )
                      }
                    >
                      <time>{timecode(observation.timestampSeconds)}</time>
                      <span>
                        {observation.label}
                        {observation.detail ? ` — ${observation.detail}` : ''}
                      </span>
                    </button>
                  ))}
              </article>
            ))}
          </div>
        )}
      </section>
    </section>
  );
}
