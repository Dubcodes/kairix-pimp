import { useEffect, useRef, useState } from 'react';
import type { AudioTimingReport, ProcessingRequest } from '../bridge';
import type { TimingActions } from './AudioTiming';

const sampleRate = 16000;
const limitMs = 10000;

function readSample(
  review: AudioTimingReport,
  response: AudioTimingReport,
  cursor: number,
) {
  const t = review.timeline;
  const sample = response.sample;
  const expected = Math.min(limitMs, t.overlapMs - cursor) * 32;
  if (
    !sample ||
    !review.token ||
    review.token !== response.token ||
    sample.recordingStartMs !== t.recordingStartMs + cursor ||
    sample.audioStartMs !== t.audioStartMs + cursor ||
    sample.sampleRate !== sampleRate ||
    sample.pcm.length > 4 * Math.ceil(expected / 3)
  )
    throw new Error(
      'Audio no longer matches this review. Check audio timing again.',
    );
  const bytes = atob(sample.pcm);
  if (
    !bytes.length ||
    bytes.length % 2 ||
    bytes.length > expected ||
    expected - bytes.length >= 32
  )
    throw new Error('Incomplete audio sample. Check audio timing again.');
  const values = new Float32Array(bytes.length / 2);
  const peaks = new Float32Array(180);
  for (let i = 0; i < values.length; i++) {
    const word = bytes.charCodeAt(i * 2) | (bytes.charCodeAt(i * 2 + 1) << 8);
    values[i] = (word >= 32768 ? word - 65536 : word) / 32768;
    const bin = Math.floor((i * peaks.length) / values.length);
    peaks[bin] = Math.max(peaks[bin], Math.abs(values[i]));
  }
  const path = Array.from(
    peaks,
    (p, i) => 'M' + i + ' ' + (50 - p * 50) + 'v' + 100 * p,
  ).join(' ');
  return { values, path, silent: !peaks.some(Boolean) };
}

function Player({
  data,
  focus,
}: {
  data: ReturnType<typeof readSample>;
  focus: boolean;
}) {
  const current = useRef<AudioContext | undefined>(undefined);
  const [playing, setPlaying] = useState(false);
  const [failed, setFailed] = useState(false);

  function release() {
    const context = current.current;
    current.current = undefined;
    if (context) void context.close().catch(() => undefined);
  }
  useEffect(() => release, []);

  async function toggle() {
    if (current.current) {
      release();
      setPlaying(false);
      return;
    }
    setFailed(false);
    let context: AudioContext | undefined;
    try {
      context = new AudioContext();
      current.current = context;
      const buffer = context.createBuffer(1, data.values.length, sampleRate);
      buffer.getChannelData(0).set(data.values);
      const source = context.createBufferSource();
      source.buffer = buffer;
      source.connect(context.destination);
      source.onended = () => {
        if (current.current !== context) return;
        release();
        setPlaying(false);
      };
      setPlaying(true);
      await context.resume();
      if (current.current === context) source.start();
    } catch {
      if (current.current !== context) return;
      release();
      setPlaying(false);
      setFailed(true);
    }
  }

  return (
    <>
      <svg viewBox="-1 0 181 100" preserveAspectRatio="none" aria-hidden="true">
        <path d={data.path} stroke="currentColor" strokeWidth="0.8" />
      </svg>
      <div className="timing-controls">
        <button type="button" autoFocus={focus} onClick={() => void toggle()}>
          {playing ? 'Stop sample' : 'Play sample'}
        </button>
        <span role="status">
          {data.silent
            ? 'This sample is silent.'
            : 'Mono · 16 kHz · In memory only'}
        </span>
      </div>
      {failed && (
        <p role="alert">
          Cannot play this sample. Check your audio output and try again.
        </p>
      )}
    </>
  );
}

interface Props {
  request: ProcessingRequest;
  report: AudioTimingReport;
  check: TimingActions['onCheckAudioTiming'];
  cancel: TimingActions['onCancelAudioTiming'];
  busy: boolean;
  stamp: (ms: number) => string;
}

export function AudioSample({
  request,
  report,
  check,
  cancel,
  busy,
  stamp,
}: Props) {
  const [cursor, setCursor] = useState(0);
  const prepareButton = useRef<HTMLButtonElement>(null);
  const [data, setData] = useState<
    ReturnType<typeof readSample> & { focus: boolean }
  >();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');
  const active = useRef<string | undefined>(undefined);
  const t = report.timeline;
  const max = Math.max(0, t.overlapMs - limitMs);
  const start = t.recordingStartMs + cursor;
  const end = start + Math.min(limitMs, t.overlapMs - cursor);

  useEffect(
    () => () => {
      const id = active.current;
      active.current = undefined;
      if (id) void cancel(id).catch(() => undefined);
    },
    [cancel],
  );

  async function prepare() {
    if (busy || active.current) return;
    const id = crypto.randomUUID();
    active.current = id;
    setPending(true);
    setError('');
    setStatus('Preparing audio sample…');
    try {
      const result = await check(request, id, {
        token: report.token,
        cursorMs: cursor,
      });
      if (active.current === id)
        setData({
          ...readSample(report, result, cursor),
          focus: document.activeElement === prepareButton.current,
        });
    } catch (reason) {
      if (active.current === id)
        setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      if (active.current === id) {
        active.current = undefined;
        setPending(false);
        setStatus('');
      }
    }
  }

  async function stop() {
    const id = active.current;
    if (!id) return;
    active.current = undefined;
    setStatus('Cancelling sample…');
    try {
      await cancel(id);
      setStatus('Sample cancelled.');
    } catch {
      setStatus('');
      setError(
        'Could not confirm cancellation. Wait for the audio check to finish.',
      );
    } finally {
      setPending(false);
    }
  }

  return (
    <section className="audio-sample" aria-label="Audio sample">
      <strong>
        Audio sample · {stamp(start)} to {stamp(end)}
      </strong>
      {max > 0 && (
        <label>
          Sample start
          <input
            type="range"
            min={0}
            max={max}
            step={1}
            value={cursor}
            aria-valuetext={stamp(start)}
            disabled={pending || busy}
            onChange={(e) => {
              setCursor(e.target.valueAsNumber);
              setData(undefined);
              setError('');
              setStatus('');
            }}
          />
        </label>
      )}
      {data ? (
        <Player data={data} focus={data.focus} />
      ) : (
        <div className="timing-controls">
          <button
            type="button"
            ref={prepareButton}
            disabled={busy && !pending}
            onClick={() => void (pending ? stop() : prepare())}
          >
            {pending ? 'Cancel sample' : 'Prepare sample'}
          </button>
          <span role="status">{status}</span>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
