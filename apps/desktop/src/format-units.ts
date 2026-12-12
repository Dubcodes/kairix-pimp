const decimal = (value: number, digits: number) => value.toFixed(digits);

export const formatDecimalBytes = (bytes: number) => {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  if (safe < 1_000) return `${Math.round(safe)} B`;
  if (safe < 1_000_000) return `${decimal(safe / 1_000, 1)} KB`;
  if (safe < 1_000_000_000) return `${decimal(safe / 1_000_000, 1)} MB`;
  if (safe < 1_000_000_000_000) return `${decimal(safe / 1_000_000_000, 2)} GB`;
  return `${decimal(safe / 1_000_000_000_000, 2)} TB`;
};

export const formatTransferBytes = (bytes: number) => {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  if (safe < 1_000_000_000) return formatDecimalBytes(safe);
  const megabytes = Math.round(safe / 1_000_000).toLocaleString('en-US');
  return `${decimal(safe / 1_000_000_000, 2)} GB (${megabytes} MB)`;
};

export const formatTransferRate = (bytesPerSecond: number) => {
  const safe =
    Number.isFinite(bytesPerSecond) && bytesPerSecond > 0 ? bytesPerSecond : 0;
  return `${decimal(safe / 1_000_000, safe < 10_000_000 ? 2 : 1)} MB/s`;
};

export const formatEta = (seconds: number) => {
  const safe = Number.isFinite(seconds) && seconds > 0 ? Math.ceil(seconds) : 0;
  if (safe < 60) return `${safe} sec`;
  if (safe < 3_600) return `${Math.ceil(safe / 60)} min`;
  const hours = Math.floor(safe / 3_600);
  const minutes = Math.ceil((safe % 3_600) / 60);
  return minutes > 0 ? `${hours} hr ${minutes} min` : `${hours} hr`;
};
