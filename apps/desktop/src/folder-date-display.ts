export type FolderDateDisplay =
  'original' | 'readable' | 'long' | 'numeric' | 'iso';

const PREFIX = /^(\d{4})(\d{2})(\d{2})(.*)$/;

function validDate(year: number, month: number, day: number): boolean {
  const candidate = new Date(0);
  candidate.setUTCFullYear(year, month - 1, day);
  return (
    year > 0 &&
    candidate.getUTCFullYear() === year &&
    candidate.getUTCMonth() === month - 1 &&
    candidate.getUTCDate() === day
  );
}

function formatComponent(component: string, mode: FolderDateDisplay): string {
  if (mode === 'original') return component;
  const match = PREFIX.exec(component);
  if (!match) return component;
  const [, yearText, monthText, dayText, suffix] = match;
  const year = Number(yearText);
  const month = Number(monthText);
  const day = Number(dayText);
  if (!validDate(year, month, day)) return component;

  if (mode === 'iso') return `${yearText}-${monthText}-${dayText}${suffix}`;
  if (mode === 'numeric') return `${dayText}/${monthText}/${yearText}${suffix}`;

  const date = new Date(0);
  date.setUTCFullYear(year, month - 1, day);
  const formatted = new Intl.DateTimeFormat(undefined, {
    day: 'numeric',
    month: mode === 'long' ? 'long' : 'short',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(date);
  return `${formatted}${suffix}`;
}

/** Presentation only: never use this value as a path, key, or sort input. */
export function formatFolderDatePath(
  path: string,
  mode: FolderDateDisplay = 'original',
): string {
  if (path === 'All media' || path === 'Master Bin root') return path;
  return path
    .split(/([/\\])/)
    .map((component, index) =>
      index % 2 === 0 ? formatComponent(component, mode) : component,
    )
    .join('');
}
