$ErrorActionPreference = 'Stop'

try {
  node tools/verify-media-tools.mjs
  if ($LASTEXITCODE -ne 0) { throw 'Existing media tools failed validation.' }
  exit 0
} catch {
  Write-Host 'A complete FFmpeg installation is not already available; installing it with bounded retries.'
}

$maximumAttempts = 3
for ($attempt = 1; $attempt -le $maximumAttempts; $attempt++) {
  & choco install ffmpeg --no-progress --yes
  if ($LASTEXITCODE -eq 0) {
    node tools/verify-media-tools.mjs
    if ($LASTEXITCODE -eq 0) { exit 0 }
  }
  if ($attempt -lt $maximumAttempts) {
    $delaySeconds = 10 * $attempt
    Write-Warning "FFmpeg installation attempt $attempt failed; retrying in $delaySeconds seconds."
    Start-Sleep -Seconds $delaySeconds
  }
}

throw "FFmpeg installation or capability validation failed after $maximumAttempts attempts."
