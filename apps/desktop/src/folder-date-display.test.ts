import { describe, expect, it } from 'vitest';
import { formatFolderDatePath } from './folder-date-display';

describe('folder date display', () => {
  it('formats valid prefixes while preserving suffixes and nesting', () => {
    expect(formatFolderDatePath('20261207 - DJI/Camera A', 'iso')).toBe(
      '2026-12-07 - DJI/Camera A',
    );
    expect(
      formatFolderDatePath('20261207 - DJI\\20261208 selects', 'numeric'),
    ).toBe('07/12/2026 - DJI\\08/12/2026 selects');
  });

  it('leaves invalid dates and original labels unchanged', () => {
    expect(formatFolderDatePath('20260230 footage', 'iso')).toBe(
      '20260230 footage',
    );
    expect(formatFolderDatePath('20261207 footage', 'original')).toBe(
      '20261207 footage',
    );
    expect(formatFolderDatePath('Master Bin root', 'long')).toBe(
      'Master Bin root',
    );
  });
});
