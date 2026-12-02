import { describe, expect, it } from 'vitest';
import { currentProjectUsageForLogicalRecording } from './projectUsage';

describe('logical recording project usage', () => {
  const evidence = [
    {
      projectId: 'project-a',
      mediaId: 'video',
      category: 'unverified' as const,
      historical: false,
      uncertain: false,
    },
    {
      projectId: 'project-a',
      mediaId: 'audio',
      category: 'timeline' as const,
      historical: false,
      uncertain: false,
    },
    {
      projectId: 'project-b',
      mediaId: 'video',
      category: 'imported' as const,
      historical: false,
      uncertain: false,
    },
  ];

  it('uses explicit precedence across paired physical files regardless of order', () => {
    expect(
      currentProjectUsageForLogicalRecording(
        'project-a',
        ['video', 'audio'],
        evidence,
      ),
    ).toBe('timeline');
    expect(
      currentProjectUsageForLogicalRecording(
        'project-a',
        ['audio', 'video'],
        [...evidence].reverse(),
      ),
    ).toBe('timeline');
  });

  it('keeps evidence independent for each project and ignores history-only rows', () => {
    expect(
      currentProjectUsageForLogicalRecording(
        'project-b',
        ['video', 'audio'],
        evidence,
      ),
    ).toBe('imported');
    expect(
      currentProjectUsageForLogicalRecording(
        'project-c',
        ['video'],
        [
          {
            projectId: 'project-c',
            mediaId: 'video',
            historical: true,
            uncertain: false,
          },
        ],
      ),
    ).toBeUndefined();
  });
});
