import { spawnSync } from 'node:child_process';
import console from 'node:console';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

export const REQUIRED_MEDIA_CAPABILITIES = Object.freeze([
  { kind: 'encoder', name: 'libx264' },
  { kind: 'encoder', name: 'libx265' },
  { kind: 'decoder', name: 'h264' },
  { kind: 'decoder', name: 'hevc' },
]);

function run(program, args) {
  const result = spawnSync(program, args, {
    encoding: 'utf8',
    windowsHide: true,
  });
  if (result.error) {
    throw new Error(`${program} is unavailable: ${result.error.message}`);
  }
  if (result.status !== 0) {
    const detail = (result.stderr || result.stdout || '').trim();
    throw new Error(
      `${program} ${args.join(' ')} failed with exit code ${result.status}${detail ? `: ${detail}` : ''}`,
    );
  }
  return `${result.stdout || ''}\n${result.stderr || ''}`;
}

export function verifyMediaTools(runCommand = run) {
  runCommand('ffmpeg', ['-version']);
  runCommand('ffprobe', ['-version']);
  const encoders = runCommand('ffmpeg', ['-hide_banner', '-encoders']);
  const decoders = runCommand('ffmpeg', ['-hide_banner', '-decoders']);

  for (const capability of REQUIRED_MEDIA_CAPABILITIES) {
    const output = capability.kind === 'encoder' ? encoders : decoders;
    const expression = new RegExp(`(^|\\s)${capability.name}(\\s|$)`, 'm');
    if (!expression.test(output)) {
      throw new Error(
        `FFmpeg is missing required ${capability.kind} ${capability.name}.`,
      );
    }
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  verifyMediaTools();
  console.log('FFmpeg, FFprobe, H.264 and H.265 capabilities are available.');
}
