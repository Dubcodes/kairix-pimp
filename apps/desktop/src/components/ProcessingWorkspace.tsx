import { useMemo, useState } from 'react';
import type {
  AnalysisResult,
  MediaItem,
  ProcessingConfiguration,
  ProcessingJob,
} from '../bridge';

interface Props {
  media: MediaItem[];
  selectedMediaIds: string[];
  jobs: ProcessingJob[];
  results: AnalysisResult[];
  backgroundPaused: boolean;
  busy: boolean;
  onQueue: (
    mediaIds: string[],
    configuration: ProcessingConfiguration,
  ) => Promise<void>;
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
  media,
  selectedMediaIds,
  jobs,
  results,
  backgroundPaused,
  busy,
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
  const selectedAvailable = selectedMediaIds.filter(
    (id) => mediaById.get(id)?.available,
  );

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
          <button
            type="button"
            disabled={
              busy || selectedAvailable.length === 0 || (!transcript && !visual)
            }
            onClick={() =>
              void onQueue(selectedAvailable, {
                schemaVersion: 1,
                execution: 'local-only',
                transcript,
                visualObservations: visual,
              })
            }
          >
            Queue selected ({selectedAvailable.length})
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
            Select recordings in Library, then queue them here. Jobs wait for a
            separately compatible local worker; this milestone performs no
            inference.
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
                        busy || !job.configuration || !currentContent(job)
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
                {result.summary && <p>{result.summary}</p>}
                {[...result.transcript]
                  .sort((a, b) => a.startSeconds - b.startSeconds)
                  .map((segment, index) => (
                    <button
                      type="button"
                      className="analysis-observation"
                      disabled={!currentContent(result)}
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
                      disabled={!currentContent(result)}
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
