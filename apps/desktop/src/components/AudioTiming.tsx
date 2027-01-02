import { useEffect, useRef, useState } from 'react';
import { AudioSample } from './AudioSample';
import type {
  AudioSampleRequest,
  AudioTimingReport,
  ProcessingRequest,
} from '../bridge';

export interface TimingActions {
  onCheckAudioTiming: (
    request: ProcessingRequest,
    operationId: string,
    sample?: AudioSampleRequest,
  ) => Promise<AudioTimingReport>;
  onCancelAudioTiming: (operationId: string) => Promise<void>;
}

function stamp(ms: number) {
  const seconds = Math.floor(ms / 1000);
  return (
    Math.floor(seconds / 60) +
    ':' +
    String(seconds % 60).padStart(2, '0') +
    '.' +
    String(ms % 1000).padStart(3, '0')
  );
}

function renderCoverage(report: AudioTimingReport) {
  const { timeline: t, basis } = report;
  const end = t.recordingStartMs + t.overlapMs;
  const before = t.recordingStartMs;
  const after = t.recordingMs - end;
  const unused = t.audioMs - t.overlapMs;
  return (
    <div className="timing-coverage">
      <strong>
        Audio covers {stamp(before)} to {stamp(end)} of {stamp(t.recordingMs)}
      </strong>
      <div className="timing-track" aria-hidden="true">
        <div
          style={{
            marginLeft: (before / t.recordingMs) * 100 + '%',
            width: (t.overlapMs / t.recordingMs) * 100 + '%',
          }}
        />
      </div>
      <span>
        Stream {t.streamIndex} · {report.codec} ·{' '}
        {report.sampleRate.toLocaleString()} Hz · {report.channels}{' '}
        {report.channels === 1 ? 'channel' : 'channels'} · Audio length{' '}
        {stamp(t.audioMs)}
      </span>
      <span>
        {basis === 'assumed'
          ? 'Assumes both files start together. Confirm sync before relying on these times.'
          : basis === 'manual'
            ? 'WAV offset ' + t.offsetMs + ' ms'
            : basis === 'embedded'
              ? 'Embedded audio offset ' + t.offsetMs + ' ms'
              : 'Audio is the recording.'}
      </span>
      {before > 0 && <span>Uncovered at start · {stamp(before)}</span>}
      {after > 0 && <span>Uncovered at end · {stamp(after)}</span>}
      {unused > 0 && <span>Audio outside the recording · {stamp(unused)}</span>}
    </div>
  );
}

interface Check {
  key: string;
  offset: string;
  operationId?: string;
  report?: AudioTimingReport;
  error?: string;
  cancelled?: boolean;
}

export function useAudioTiming(
  request: ProcessingRequest | undefined,
  busy: boolean,
  check: TimingActions['onCheckAudioTiming'],
  cancel: TimingActions['onCancelAudioTiming'],
) {
  const audio = request?.configuration.audioInput;
  const paired = audio && audio.mediaId !== request?.mediaId;
  const key = JSON.stringify([
    request?.mediaId,
    request?.contentSha256,
    audio?.mediaId,
    audio?.contentSha256,
  ]);
  const [saved, setSaved] = useState<Check>();
  const state: Check = saved?.key === key ? saved : { key, offset: '' };
  const active = useRef<string | undefined>(undefined);
  useEffect(() => {
    return () => {
      const id = active.current;
      active.current = undefined;
      if (id) void cancel(id).catch(() => undefined);
    };
  }, [key, cancel]);
  // A previous source's offset must not reappear after switching back.
  if (saved && saved.key !== key) setSaved(undefined);

  const manual = !!paired && state.offset !== '';
  const ms = Number(state.offset);
  const invalid =
    manual &&
    (!/^-?\d+$/.test(state.offset) ||
      !Number.isSafeInteger(ms) ||
      Math.abs(ms) > 86400000);
  const pending = !!state.operationId;
  const configured =
    manual && request && audio
      ? {
          ...request,
          configuration: {
            ...request.configuration,
            audioInput: { ...audio, offsetMs: ms },
          },
        }
      : request;

  async function inspect() {
    if (!configured || pending || busy || invalid || active.current) return;
    const id = crypto.randomUUID();
    active.current = id;
    setSaved({ key, offset: state.offset, operationId: id });
    try {
      const report = await check(configured, id);
      if (active.current === id)
        setSaved({ key, offset: state.offset, report });
    } catch (reason) {
      if (active.current === id)
        setSaved({
          key,
          offset: state.offset,
          error: reason instanceof Error ? reason.message : String(reason),
        });
    } finally {
      if (active.current === id) active.current = undefined;
    }
  }
  async function stop() {
    const id = active.current;
    if (!id) return;
    active.current = undefined;
    setSaved({ key, offset: state.offset, cancelled: true });
    try {
      await cancel(id);
    } catch {
      setSaved((old) =>
        old?.key === key && old.cancelled
          ? {
              key,
              offset: state.offset,
              error:
                'Could not confirm cancellation. Wait for the check to finish.',
            }
          : old,
      );
    }
  }
  const panel = request && audio && (
    <section className="timing-panel" aria-label="Audio timing">
      <div className="timing-controls">
        {paired && (
          <label>
            WAV offset (ms)
            <input
              type="text"
              inputMode="text"
              placeholder="Assume 0"
              value={state.offset}
              disabled={pending || busy}
              aria-invalid={invalid}
              aria-describedby="timing-hint"
              onChange={(e) => setSaved({ key, offset: e.target.value })}
            />
          </label>
        )}
        {pending ? (
          <button type="button" onClick={() => void stop()}>
            Cancel timing check
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void inspect()}
            disabled={busy || invalid}
          >
            Check audio timing
          </button>
        )}
        {!pending && (state.offset !== '' || state.report || state.error) && (
          <button
            type="button"
            disabled={busy}
            onClick={() => setSaved(undefined)}
          >
            Clear timing check
          </button>
        )}
      </div>
      {paired && (
        <p id="timing-hint">
          Use a negative offset if the WAV starts earlier, positive if it starts
          later. Check the offset before queueing.
        </p>
      )}
      <div role="status" aria-atomic="true">
        {pending && 'Reading audio and recording timestamps…'}
        {state.cancelled && 'Timing check cancelled.'}
        {state.report && renderCoverage(state.report)}
      </div>
      {state.report && configured && (
        <AudioSample
          key={state.report.token}
          report={state.report}
          request={configured}
          check={check}
          cancel={cancel}
          busy={busy}
          stamp={stamp}
        />
      )}
      {invalid && (
        <p role="alert">
          Enter whole milliseconds within 24 hours of the recording start.
        </p>
      )}
      {state.error && <p role="alert">{state.error}</p>}
    </section>
  );
  return {
    panel,
    blocked: pending || !!state.error || (manual && !state.report),
    configured,
  };
}
