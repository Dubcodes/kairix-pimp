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

  it('validates the public installer key with the verifier before building', () => {
    const workflow = readFileSync(
      '.github/workflows/public-beta-release.yml',
      'utf8',
    );
    const preflight = workflow.slice(
      workflow.indexOf('Validate optional automatic-update bootstrap key'),
      workflow.indexOf('Build public unsigned MSI and NSIS installers'),
    );
    expect(preflight).toContain(
      '--example verify_update -- --write-packaging-config $configPath',
    );
    expect(preflight).toContain("throw 'The configured updater public key");
    expect(preflight).not.toContain('cargo test');
    expect(verificationPlan('--native')).toContainEqual(
      expect.objectContaining({
        program: 'cargo',
        args: expect.arrayContaining([
          'test',
          '--locked',
          '--example',
          'verify_update',
        ]),
      }),
    );
  });

  it('checks installer identities before staging or uploading Windows builds', () => {
    for (const [name, handoff] of [
      ['public-beta-release', 'Copy-Item -LiteralPath $bundles.Nsis.FullName'],
      ['windows-beta', 'Upload unsigned Windows installers'],
    ]) {
      const workflow = readFileSync(`.github/workflows/${name}.yml`, 'utf8');
      const check = workflow.indexOf(
        'verify-windows-installers.ps1 -Version $version',
      );
      expect(check).toBeGreaterThan(
        workflow.indexOf('build --bundles msi,nsis'),
      );
      expect(workflow.indexOf(handoff)).toBeGreaterThan(check);
    }
  });

  it('preflights the same public-key config that signed NSIS packaging consumes', () => {
    const workflow = readFileSync(
      '.github/workflows/signed-beta-update.yml',
      'utf8',
    );
    const configPath = "Join-Path $env:RUNNER_TEMP 'pimp-signed-updater.json'";
    const preflight = workflow.slice(
      workflow.indexOf(
        'Validate updater key and prepare Tauri packaging configuration',
      ),
      workflow.indexOf('Install FFmpeg for mandatory media tests'),
    );
    const build = workflow.slice(
      workflow.indexOf('Build signed NSIS updater payload'),
      workflow.indexOf('Resolve immutable versioned signed assets'),
    );
    expect(preflight).toContain('--write-packaging-config $configPath');
    expect(preflight).toContain(configPath);
    expect(preflight).not.toContain('TAURI_SIGNING_PRIVATE_KEY');
    expect(build).toContain(configPath);
    expect(build).toContain(
      '$config.plugins.updater.pubkey -cne $env:PIMP_UPDATER_PUBLIC_KEY',
    );
    expect(build).toContain('build --bundles nsis --config $configPath');
    expect(
      workflow.indexOf('New updater assets fail signature verification'),
    ).toBeLessThan(workflow.indexOf('gh release upload $env:RELEASE_TAG'));
  });
});
