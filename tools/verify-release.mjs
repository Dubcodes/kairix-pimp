import { spawnSync } from 'node:child_process';
import console from 'node:console';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { verifyMediaTools } from './verify-media-tools.mjs';

export const WEB_COMMANDS = Object.freeze([
  { label: 'frontend and integration tests', program: 'npm', args: ['test'] },
  { label: 'lint', program: 'npm', args: ['run', 'lint'] },
  { label: 'format check', program: 'npm', args: ['run', 'format'] },
  { label: 'production web build', program: 'npm', args: ['run', 'build'] },
  {
    label: 'high-severity dependency audit',
    program: 'npm',
    args: ['audit', '--audit-level=high'],
  },
]);

export const NATIVE_COMMANDS = Object.freeze([
  {
    label: 'native tests',
    program: 'cargo',
    args: ['test', '--locked', '--manifest-path', 'src-tauri/Cargo.toml'],
  },
  {
    label: 'updater packaging tests',
    program: 'cargo',
    args: [
      'test',
      '--locked',
      '--manifest-path',
      'src-tauri/Cargo.toml',
      '--example',
      'verify_update',
    ],
  },
  {
    label: 'native check',
    program: 'cargo',
    args: ['check', '--locked', '--manifest-path', 'src-tauri/Cargo.toml'],
  },
]);

function runProcess(command) {
  const executable = process.platform === 'win32' ? 'cmd.exe' : command.program;
  const args =
    process.platform === 'win32'
      ? ['/d', '/s', '/c', command.program, ...command.args]
      : command.args;
  return spawnSync(executable, args, {
    encoding: 'utf8',
    stdio: 'inherit',
    windowsHide: true,
  });
}

export function runMandatoryCommands(commands, runner = runProcess) {
  for (const command of commands) {
    console.log(`\n=== ${command.label} ===`);
    const result = runner(command);
    if (result.error) {
      throw new Error(
        `${command.label} could not start: ${result.error.message}`,
      );
    }
    if (result.status !== 0) {
      throw new Error(
        `${command.label} failed with exit code ${result.status ?? 'unknown'}. Verification stopped.`,
      );
    }
  }
}

export function verificationPlan(mode) {
  if (mode === '--web') return WEB_COMMANDS;
  if (mode === '--native') return NATIVE_COMMANDS;
  if (mode === '--all') return [...WEB_COMMANDS, ...NATIVE_COMMANDS];
  throw new Error('Usage: node tools/verify-release.mjs --web|--native|--all');
}

export function verifyRelease(mode, options = {}) {
  if (mode !== '--native') {
    (options.verifyMediaTools ?? verifyMediaTools)();
  }
  runMandatoryCommands(verificationPlan(mode), options.runner);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    verifyRelease(process.argv[2]);
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
