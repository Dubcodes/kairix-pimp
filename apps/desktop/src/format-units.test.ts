import { describe, expect, it } from 'vitest';
import {
  formatDecimalBytes,
  formatEta,
  formatTransferBytes,
  formatTransferRate,
} from './format-units';

describe('decimal transfer presentation', () => {
  it('uses decimal units and includes MB alongside large GB totals', () => {
    expect(formatDecimalBytes(25_000_000)).toBe('25.0 MB');
    expect(formatTransferBytes(12_345_000_000)).toBe('12.35 GB (12,345 MB)');
  });

  it('keeps rates in MB/s and long ETAs readable', () => {
    expect(formatTransferRate(125_000_000)).toBe('125.0 MB/s');
    expect(formatTransferRate(0)).toBe('0.00 MB/s');
    expect(formatEta(45)).toBe('45 sec');
    expect(formatEta(125)).toBe('3 min');
    expect(formatEta(7_501)).toBe('2 hr 6 min');
  });
});
