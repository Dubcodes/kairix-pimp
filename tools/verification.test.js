import { describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import {
  runMandatoryCommands,
  verificationPlan,
  verifyRelease,
} from './verify-release.mjs';
import { verifyMediaTools } from './verify-media-tools.mjs';

describe('mandatory release verification', () => {
  it('stops immediately after a mandatory command fails', () => {
    const commands = [
      { label: 'tests', program: 'test-command', args: [] },
      { label: 'intentional failure', program: 'fail-command', args: [] },
      { label: 'packaging', program: 'package-command', args: [] },
      { label: 'publication', program: 'publish-command', args: [] },
    ];
    const attempted = [];

    expect(() =>
      runMandatoryCommands(commands, (command) => {
        attempted.push(command.label);
        return { status: command.label === 'intentional failure' ? 19 : 0 };
      }),
    ).toThrow('Verification stopped');

    expect(attempted).toEqual(['tests', 'intentional failure']);
  });

  it('validates media tools before any web verification command', () => {
    const order = [];
    verifyRelease('--web', {
      verifyMediaTools: () => order.push('media preflight'),
      runner: (command) => {
        order.push(command.label);
        return { status: 0 };
      },
    });
    expect(order[0]).toBe('media preflight');
    expect(order.slice(1)).toEqual(
      verificationPlan('--web').map(({ label }) => label),
    );
  });

  it('fails when FFmpeg or FFprobe cannot start', () => {
    expect(() =>
      verifyMediaTools((program) => {
        if (program === 'ffprobe') throw new Error('ffprobe is unavailable');
        return 'libx264 libx265 h264 hevc';
      }),
    ).toThrow('ffprobe is unavailable');
  });

  it('requires both H.264 and H.265 encoders and decoders', () => {
    const run = vi.fn((_program, args) =>
      args.includes('-encoders') ? 'libx264' : 'h264 hevc',
    );
    expect(() => verifyMediaTools(run)).toThrow('encoder libx265');
  });

  it('places fail-fast verification before packaging in every release workflow', () => {
    const expectations = [
      ['.github/workflows/ci.yml', 'node tools/verify-release.mjs --web', null],
      [
        '.github/workflows/windows-beta.yml',
        'node tools/verify-release.mjs --all',
        'npm run tauri -- build',
      ],
      [
        '.github/workflows/public-beta-release.yml',
        'node tools/verify-release.mjs --all',
        'npm run tauri -- build',
      ],
      [
        '.github/workflows/signed-beta-update.yml',
        'node tools/verify-release.mjs --all',
        'npm run tauri -- build',
      ],
    ];

    for (const [path, verification, packaging] of expectations) {
      const workflow = readFileSync(path, 'utf8');
      const verificationOffset = workflow.indexOf(verification);
      expect(
        verificationOffset,
        `${path} must run shared verification`,
      ).toBeGreaterThan(-1);
      if (packaging) {
        expect(workflow.indexOf(packaging)).toBeGreaterThan(verificationOffset);
      }
    }
  });
});
