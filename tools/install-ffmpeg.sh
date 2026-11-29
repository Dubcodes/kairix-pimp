#!/usr/bin/env bash
set -euo pipefail

if node tools/verify-media-tools.mjs >/dev/null 2>&1; then
  node tools/verify-media-tools.mjs
  exit 0
fi

maximum_attempts=3
for attempt in $(seq 1 "$maximum_attempts"); do
  if sudo apt-get update && sudo apt-get install --yes ffmpeg; then
    node tools/verify-media-tools.mjs
    exit 0
  fi
  if [[ "$attempt" -lt "$maximum_attempts" ]]; then
    delay_seconds=$((attempt * 10))
    echo "FFmpeg installation attempt $attempt failed; retrying in $delay_seconds seconds." >&2
    sleep "$delay_seconds"
  fi
done

echo "FFmpeg installation or capability validation failed after $maximum_attempts attempts." >&2
exit 1
