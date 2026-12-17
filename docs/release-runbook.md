# Branch Desk — release runbook

Three different things, never mixed up:

| Kind | Who can make it | Signed | Notarized | May leave the team |
|---|---|---|---|---|
| **Internal build** | anyone, `pnpm bundle` or the `macos` CI job | ad-hoc (linker) only | no | no — internal testers only, who open it with right-click › Open |
| **Release candidate (RC)** | maintainer with the Developer ID certificate | Developer ID Application, hardened runtime | yes, stapled | to named beta testers |
| **Public release** | maintainer, after the RC checks below pass | as RC (same bits) | yes | yes |

Nothing in this repo publishes anything: no step pushes, uploads or creates a GitHub release.

## Version

`package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` carry the same version. Proposed first beta: **`0.1.0-beta.1`**, then `-beta.2`… and `0.1.0` for the public release. The bundle identifier stays **`dev.branchdesk.desktop`** (changing it would orphan users' data directory and Keychain items); `scripts/release-check.mjs` fails if it changes.

> Observed 2026-12-17 (Tauri 2.11.6): `0.1.0-beta.1` is copied into both `CFBundleShortVersionString` and `CFBundleVersion`. Check before the RC: macOS `CFBundleShortVersionString` must be numeric (`0.1.0`). Confirm how Tauri 2.11 maps a semver prerelease into `Info.plist` on a build before tagging; if it copies `-beta.1` into the short version string, keep `0.1.0` there and carry the beta number in `bundle.macOS.bundleVersion` (`CFBundleVersion`).

## 1. Internal build (any Mac, no certificate)

```sh
pnpm install --frozen-lockfile
pnpm check && pnpm test                     # gates; cargo test runs with --features test-harness
. scripts/arm64-env.sh                     # only on a Mac whose default rustc is x86_64 (see CLAUDE.md)
pnpm bundle                                 # tauri build --bundles app && release-check
node scripts/override-probe.mjs "$CARGO_TARGET_DIR/release/bundle/macos/Branch Desk.app" --expect release
ditto -c -k --keepParent "<app>" BranchDesk-<ver>-internal-<rev>-arm64-unsigned.zip
shasum -a 256 BranchDesk-*.zip > BranchDesk-*.zip.sha256
```

Internal builds are signed **ad-hoc for the whole bundle** (`bundle.macOS.signingIdentity: "-"`). Without that, only the executable carries a linker signature and a downloaded copy reads as "damaged"; `release-check` now fails on that (`bundle signature valid`).

**Opening an internal build (testers):** macOS 26 blocks and removes a downloaded, un-notarized app on first launch. After unzipping, either open **System Settings › Privacy & Security › Open Anyway**, or run `xattr -dr com.apple.quarantine "Branch Desk.app"`, then open it. Observed 2026-12-17 (`docs/perf/release-c/gatekeeper-internal-adhoc.txt`).

`release-check` must print `release check passed`: no test-harness marker, bundle id unchanged, Agent chat unreachable, CSP and capabilities exactly as reviewed. Record its `--json` output, the archs and the SHA-256 with the build.

## 2. Release candidate (needs the certificate — maintainer only)

Tauri 2 signs and notarizes during `tauri build` when these are set (from <https://v2.tauri.app/distribute/sign/macos/>):

- signing: `APPLE_SIGNING_IDENTITY` (or `bundle.macOS.signingIdentity`); in CI `APPLE_CERTIFICATE` (base64 `.p12`) + `APPLE_CERTIFICATE_PASSWORD`
- notarization, API key: `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`; or Apple ID: `APPLE_ID`, `APPLE_PASSWORD` (app-specific), `APPLE_TEAM_ID`

Keep them in the maintainer's Keychain / CI secrets, never in the repo or logs. Then build `--bundles app,dmg` and verify on the built artifact (Apple tools, not in Tauri's docs):

```sh
codesign --verify --deep --strict --verbose=2 "Branch Desk.app"
codesign -d --entitlements - --verbose=4 "Branch Desk.app"   # Developer ID, runtime flag, entitlements
spctl --assess --type execute --verbose "Branch Desk.app"    # accepted, source=Notarized Developer ID
xcrun stapler validate "Branch Desk.app"
node scripts/release-check.mjs "Branch Desk.app"
```

## 3. RC checks (each recorded separately in docs/release-readiness.md)

1. **Build** — gates + release-check on the RC revision.
2. **Signing** — `codesign --verify` output.
3. **Notarization** — `spctl` + `stapler validate`.
4. **Clean install** — a Mac (or new macOS user) that never ran Branch Desk: download the zip/dmg, open with a double-click (no right-click), first launch, Gatekeeper dialog text, data dir created, quit, reopen.
5. **VoiceOver** — top bar, sidebar, Compare timeline (Jump to first difference, row selection, Inspector tabs), Live start/stop, Review list, Guide; record what is announced.
6. **Guide smoke** — Help › Branch Desk Guide (⇧⌘?), Take the tour, Get started checklist ticks.
7. **Robustness on the RC** — `pnpm load` (10 min), kill loop, disk-full gate, against the RC bits.

Only an RC that passes 1–7 becomes the public release, with the same bits (no rebuild).
