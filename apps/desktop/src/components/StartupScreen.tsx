import { useEffect, useState } from 'react';

const startupSteps = {
  settings: 'Loading device settings',
  ingest: 'Checking previous ingests',
  jobs: 'Restoring backup and processing queues',
  catalogue: 'Opening the media catalogue',
  refresh: 'Reading recent catalogue changes',
};
export type StartupStep = keyof typeof startupSteps;

export function StartupScreen({
  step,
  started,
  error,
  onRetry,
}: {
  step: StartupStep;
  started: number;
  error?: string;
  onRetry: () => void;
}) {
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    if (error) return;
    const tick = () =>
      setElapsed(Math.floor((performance.now() - started) / 1000));
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [error, started]);
  return (
    <main className="startup-screen">
      <section aria-labelledby="startup-title">
        <div className="startup-brand">
          <span aria-hidden="true">P</span>Kairix PIMP Light
        </div>
        <h1 id="startup-title">
          {error ? 'Startup paused' : 'Opening your workspace'}
        </h1>
        <p role="status" aria-atomic="true">
          {startupSteps[step]}
          {error ? '' : '…'}
        </p>
        {error ? (
          <>
            <p role="alert">{error}</p>
            <p>
              Check that your storage is connected and accessible, then try
              again.
            </p>
            <button className="primary" type="button" onClick={onRetry}>
              Retry startup
            </button>
          </>
        ) : (
          <>
            <div className="startup-track" aria-hidden="true" />
            <div className="startup-detail">
              <span>
                {elapsed >= 8
                  ? 'Still waiting for this step. Large libraries or waking drives can take longer.'
                  : 'Controls will appear when your workspace is ready.'}
              </span>
              <time aria-label="Startup time" dateTime={'PT' + elapsed + 'S'}>
                {elapsed}s
              </time>
            </div>
          </>
        )}
      </section>
    </main>
  );
}
