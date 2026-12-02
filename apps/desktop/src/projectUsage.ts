import type { ProjectUsageEvidence } from './bridge';

export type CurrentProjectUsage = 'unverified' | 'imported' | 'timeline';

const rank: Record<CurrentProjectUsage, number> = {
  unverified: 1,
  imported: 2,
  timeline: 3,
};

export function currentProjectUsageForLogicalRecording(
  projectId: string,
  physicalMediaIds: Iterable<string>,
  evidence: ProjectUsageEvidence[],
): CurrentProjectUsage | undefined {
  const physical = new Set(physicalMediaIds);
  let current: CurrentProjectUsage | undefined;
  for (const entry of evidence) {
    if (
      entry.projectId !== projectId ||
      !physical.has(entry.mediaId) ||
      !entry.category
    )
      continue;
    if (!current || rank[entry.category] > rank[current]) {
      current = entry.category;
    }
  }
  return current;
}
