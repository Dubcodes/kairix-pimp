# Windows releases and signed updates

Kairix PIMP separates internal CI builds from approved public releases. Pull requests may create short-lived unsigned MSI and NSIS artifacts for verification, but anything offered to users must be promoted as a permanent [GitHub Release](https://github.com/Dubcodes/kairix-pimp/releases).

The [v0.6.1 signed update retry](https://github.com/Dubcodes/kairix-pimp/actions/runs/49191914599) stopped before channel promotion. GitHub lists `Kairix.PIMP_0.6.1_x64-setup.nsis.zip` while the original checksum names `Kairix PIMP_0.6.1_x64-setup.nsis.zip`. The revised workflow stages the dotted name before upload and uses it in the manifest. Only the v0.6.1 checksum may use the original spelling. Retries require exactly one complete set and verify the published bytes, signature and signed version. A successful local fixture run does not publish a channel.

Dispatch checks out the selected tag, including its locked dependencies. The original v0.6.1 lockfile failed the December 26 dependency audit. Keep the release gate intact and use a newly reviewed higher version containing the dependency fixes.

## Signing-key continuity and recovery

The updater public key embedded in an installed build defines that installation's trust continuity. Every later automatic-update payload must be signed by the matching protected private key; rotating or regenerating a key does not transparently migrate existing installations. The encrypted private key and its recovery material must therefore have an access-controlled, tested offline backup owned by the release operator, with documented custodians and restoration drills outside this public repository.

If the signing key or password is lost, do not regenerate a replacement under the same channel and do not publish unverifiable payloads. Freeze signed-channel promotion, preserve existing immutable releases, document the incident, and ship a manually reviewed installer bootstrap that embeds a newly approved public key. If private material may be compromised, revoke channel publication access immediately and treat every not-yet-independently-reviewed signed artifact as untrusted. Keys, passwords, recovery material and private-key fingerprints tied to secret storage never belong in source, logs, issues, prompts or release assets.

## Version and classification policy

Repository metadata uses three-component SemVer. The UI hides a zero patch (`1.22.0` is shown as `1.22`), and components are compared as integers, so `1.22` is newer than `1.3`.

- Stable milestones use a whole major number such as `1.0.0` or `2.0.0` and require an explicit protected Stable approval.
- Intermediate releases such as `0.4.0`, `1.1.0`, and `1.2.0` are Development releases.
- Numeric shape never promotes a build by itself. A release carries an explicit `Development` or `Stable` classification.
- Legacy prerelease versions such as `0.1.1-5` remain parseable for upgrade comparison.

`npm run release:validate -- <version> <classification>` verifies package, desktop, Cargo, Tauri and both lockfiles plus the classification rules.

For 0.6.2, the public build uses the same native key parser as signed packaging whenever an updater public key is configured. Both Windows workflows use `tools/verify-windows-installers.ps1` to select exact versioned filenames and inspect the product and version inside the application, NSIS executable and MSI database before staging. These checks do not run the installers.

## Public promotion

The **Publish approved public Windows release** workflow accepts an exact version and classification, runs the full JavaScript and Rust verification matrix, verifies that the selected source is current `main`, builds both installers, checks package identity and SHA-256 evidence, and creates a draft release before read-back verification. After publication it downloads the recommended installer through the anonymous permanent asset URL and compares its size and SHA-256 with the reviewed asset. It refuses an existing immutable tag or public release. A Development promotion becomes a prerelease; Stable additionally requires the exact `APPROVE STABLE <version>` phrase and the `stable-release` protected environment. Repository settings must make the release environment genuinely protected; the workflow name alone is not an approval control. No pull-request workflow receives signing secrets.

Public release assets include the recommended plainly named per-user NSIS installer, MSI alternative, `SHA256SUMS.txt`, `BUILD-INFO.txt`, release notes and classification. Installers are currently not Authenticode signed, so Windows SmartScreen may warn. Tauri updater signatures authenticate updater payloads; they are distinct from Windows code signing.

Settings also has a manual fallback that does not depend on an embedded updater key. It queries the unauthenticated public GitHub Releases API, filters the selected Development/Stable classification and accepts only a permanent non-draft release with a valid numeric tag plus nonempty NSIS, `SHA256SUMS.txt` and `BUILD-INFO.txt` assets under this repository's official release-download path. It displays the installed version/build identity, publication date, notes and whether release SemVer is newer, equal or older. Equal SemVer explicitly requires comparison with `BUILD-INFO.txt` because it cannot prove equal executable bytes. **Download update** opens only the strictly allowlisted official installer asset in the user's browser. PIMP does not download or execute it and does not call it signed or verified; verify the published SHA-256 before manual installation.

## Development and Stable channels

Installed builds select a device-local channel:

- **Development** follows `development-channel` and may receive approved Development releases or a newer Stable milestone.
- **Stable** follows `stable-channel` and rejects a manifest classified Development.

The Tauri endpoint is `https://github.com/Dubcodes/kairix-pimp/releases/download/{{target}}/latest.json`; the native host supplies the selected channel target only after validating the embedded public key. Channel changes never bypass Tauri version ordering and therefore cannot downgrade the application. Existing settings default conservatively to Development because all current testers are on development-era builds.

Signed packaging preflights `PIMP_UPDATER_PUBLIC_KEY` and writes a runner-local Tauri configuration override. The override supplies the same base64-wrapped minisign document (comment and encoded key lines) to `plugins.updater.pubkey` that the application embeds at build time. The checked-in base configuration remains usable for keyless builds. The signed workflow preserves the existing NSIS ZIP artifact format, checks the configuration again before packaging, and independently verifies the signature and signed version before uploading a new payload.

The published v0.6.0 bootstrap's [BUILD-INFO.txt](https://github.com/Dubcodes/kairix-pimp/releases/download/v0.6.0/BUILD-INFO.txt) records that automatic updates were configured with the validated repository public key. It can accept a higher Development update through its existing channel when the matching signing identity is retained and a verified manifest is published. The build record does not identify the key fingerprint, and an installed v0.6.0-to-v0.6.1 handoff still requires acceptance testing.

When enabled, PIMP checks shortly after startup and every six hours, with a manual check always available. Offline failures, timeouts, malformed classifications and missing signing configuration fail closed without blocking normal use. The update client keeps one check and one installation attempt in flight. A failed or interrupted download is discarded and must be checked and signature-verified again.

The protected **Publish signed automatic update** workflow runs for an approved published release or an explicit existing tag. Release publication and signed-channel publication each use a repository-wide non-cancelling concurrency group, so duplicate events and different versions cannot race. It verifies source reachability, version/classification agreement, public installer checksums and build identity before signing. Versioned updater assets are immutable: a retry either verifies and reuses the complete existing signed set or stops on a partial/ambiguous set. The workflow downloads the published payload again, compares SHA-256, independently verifies the signature, and promotes the channel manifest last. It compares integer SemVer components against the current channel and refuses rollback or same-version different bytes. Stable manifests contain both Stable and Development target entries before the same verified payload advances both channels.

The public-release workflow also serializes promotion. A retry may resume only an existing draft for the same tag and source commit, and every pre-existing asset must match the newly reviewed bytes after read-back. A published release, a tag naming another commit, or differing draft bytes fails closed; automation never uses `--clobber` for versioned release assets.

Every CI, installer and publication workflow now uses the same fail-fast verification runner. Media tests begin only after FFmpeg, FFprobe and the H.264/H.265 fixture codecs are validated; dependency installation has three bounded attempts. A failed test, audit, release-policy check, native check or build prevents every dependent packaging/publication step. This corrects the `v0.3.0` publication run, where a Chocolatey HTTP 504 led to two FFmpeg test failures but a later successful PowerShell command masked the nonzero exit. Existing `v0.3.0` assets remain immutable.

The native operation gate refuses installation while ingest, backup, verification, discovery, enrichment or derivative filesystem work is active. PIMP does not claim success until the updater hands off to the installer; the reopened version remains the confirmation boundary.

## Owner configuration checklist

1. Retain the existing signing pair and its protected backup for installations that already trust it.
2. Set repository variable `PIMP_UPDATER_PUBLIC_KEY` to the matching single-line base64 value emitted by the Tauri signer, including the encoded comment.
3. Configure protected environments `public-beta-release`, `stable-release`, and `beta-release`; require owner review, prevent self-review where available, and restrict deployments to trusted `main` revisions.
4. Add `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` only to `beta-release`.
5. Never place private material in Git, workflow inputs, issues, prompts, release assets or logs.
6. Promote and manually install the first reviewed public-key-enabled NSIS build. Keyless legacy installations cannot authenticate an update and require this one-time bootstrap.
7. Promote a higher signed Development release and complete the installed A-to-B acceptance matrix, including tamper rejection, interrupted-download retry, critical-operation refusal, restart, and preservation of settings, device ID, catalogue and recoverable jobs.

For A-to-B acceptance, start from the immutable v0.6.0 NSIS bootstrap and use a strictly higher reviewed Development release signed by the existing key.
