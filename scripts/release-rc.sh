#!/usr/bin/env bash
# Release candidate: Developer ID signed, notarized, stapled arm64 build.
# Needs, on this Mac only (never in the repo, logs or env files):
#   - a "Developer ID Application" identity in the login Keychain
#   - notary credentials saved once with
#       xcrun notarytool store-credentials branchdesk-notary --apple-id <id> --team-id <team>
#
#   scripts/release-rc.sh            # build, sign, notarize, staple, verify
#   NOTARY_PROFILE=other scripts/release-rc.sh
#
# Output: src-tauri/target-arm64/rc/BranchDesk-<version>-<rev>-arm64.zip (+ .sha256, + logs)
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$(pwd)
PROFILE=${NOTARY_PROFILE:-branchdesk-notary}

# shellcheck source=arm64-env.sh
. scripts/arm64-env.sh

# Tauri would try its own notarization if these are set; this script notarizes
# with the Keychain profile instead, so no password ever sits in the environment.
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD

ids=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | sort -u)
count=$(printf '%s\n' "$ids" | grep -c . || true)
if [ "$count" -ne 1 ]; then
  echo "need exactly one Developer ID Application identity in the Keychain, found $count" >&2
  exit 2
fi
IDENTITY=$ids
echo "identity: $IDENTITY"

if ! xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null 2>&1; then
  echo "notary profile '$PROFILE' is missing or invalid: run xcrun notarytool store-credentials $PROFILE --apple-id <id> --team-id <team>" >&2
  exit 2
fi

if [ -n "$(git status --porcelain)" ]; then
  echo "warning: the working tree has uncommitted changes; the RC is built from them" >&2
fi
REV=$(git rev-parse --short HEAD)$([ -n "$(git status --porcelain)" ] && echo "+wt" || true)
VERSION=$(node -p "require('./src-tauri/tauri.conf.json').version")
OUT="$CARGO_TARGET_DIR/rc"
mkdir -p "$OUT"
NAME="BranchDesk-$VERSION-$REV-arm64"
APP="$CARGO_TARGET_DIR/release/bundle/macos/Branch Desk.app"

echo "== build (signed with Developer ID, hardened runtime)"
pnpm tauri build --bundles app --config "{\"bundle\":{\"macOS\":{\"signingIdentity\":\"$IDENTITY\"}}}"

echo "== release check (before notarization)"
node scripts/release-check.mjs "$APP"
codesign -dv --verbose=2 "$APP" 2>&1 | grep -E "^(Authority|TeamIdentifier|Runtime)" | head -5

echo "== notarize"
ditto -c -k --keepParent "$APP" "$OUT/$NAME-submit.zip"
xcrun notarytool submit "$OUT/$NAME-submit.zip" --keychain-profile "$PROFILE" --wait --output-format json | tee "$OUT/$NAME-notary.json"
STATUS=$(node -p "require('$OUT/$NAME-notary.json').status")
SUB_ID=$(node -p "require('$OUT/$NAME-notary.json').id")
xcrun notarytool log "$SUB_ID" --keychain-profile "$PROFILE" "$OUT/$NAME-notary-log.json" || true
if [ "$STATUS" != "Accepted" ]; then
  echo "notarization: $STATUS (log: $OUT/$NAME-notary-log.json)" >&2
  exit 1
fi
rm -f "$OUT/$NAME-submit.zip"

echo "== staple and verify"
xcrun stapler staple "$APP"
xcrun stapler validate "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
spctl --assess --type execute --verbose=4 "$APP"
node scripts/release-check.mjs "$APP" --json "$OUT/$NAME-release-check.json"

ditto -c -k --keepParent "$APP" "$OUT/$NAME.zip"
(cd "$OUT" && shasum -a 256 "$NAME.zip" | tee "$NAME.zip.sha256")
echo "RC ready: $OUT/$NAME.zip"
