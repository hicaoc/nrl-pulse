#!/usr/bin/env bash
# NRL Pulse (Pure-Rust GPUI) — Mac App Store Signing & Packaging Script
#
# Required env vars:
#   APPLE_DISTRIBUTION_IDENTITY   e.g. "Apple Distribution: Name (TEAMID)"
#   APPLE_INSTALLER_IDENTITY      e.g. "3rd Party Mac Developer Installer: Name (TEAMID)"
#   MAS_PROVISIONING_PROFILE      Path to .provisionprofile
# Optional:
#   MAS_APP_PATH                  Default: rust-desktop/target/mas-stage/NRL互联.app
#   MAS_OUT_DIR                   Default: rust-desktop/target/mas
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

fail() { echo "ERROR: $*" >&2; exit 1; }

APP="${MAS_APP_PATH:-rust-desktop/target/mas-stage/NRL互联.app}"
BASE_ENTITLEMENTS="packaging/store/entitlements.mas.plist"
OUT_DIR="${MAS_OUT_DIR:-rust-desktop/target/mas}"

[ -d "$APP" ] || fail "App bundle not found: $APP"
[ -f "$BASE_ENTITLEMENTS" ] || fail "Entitlements not found: $BASE_ENTITLEMENTS"
[ -n "${APPLE_DISTRIBUTION_IDENTITY:-}" ] || fail "APPLE_DISTRIBUTION_IDENTITY is not set"
[ -n "${APPLE_INSTALLER_IDENTITY:-}" ] || fail "APPLE_INSTALLER_IDENTITY is not set"
[ -n "${MAS_PROVISIONING_PROFILE:-}" ] && [ -f "$MAS_PROVISIONING_PROFILE" ] || fail "MAS_PROVISIONING_PROFILE is invalid"

VERSION=$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")
PKG="$OUT_DIR/NRL-Pulse_${VERSION}.pkg"

mkdir -p "$OUT_DIR"

echo "==> Embedding provisioning profile"
rm -f "$APP/Contents/embedded.provisioningprofile"
cp "$MAS_PROVISIONING_PROFILE" "$APP/Contents/embedded.provisionprofile"

BUNDLE_ID=$(plutil -extract CFBundleIdentifier raw "$APP/Contents/Info.plist" 2>/dev/null || true)
WORK_TMP="${RUNNER_TEMP:-/tmp}"
PROFILE_PLIST="$WORK_TMP/mas-profile-check.plist"
SIGN_ENTITLEMENTS="$WORK_TMP/mas-entitlements-merged.plist"
trap 'rm -f "$PROFILE_PLIST" "$SIGN_ENTITLEMENTS"' EXIT
cp "$BASE_ENTITLEMENTS" "$SIGN_ENTITLEMENTS"

if ! security cms -D -i "$APP/Contents/embedded.provisionprofile" > "$PROFILE_PLIST" 2>/dev/null; then
  fail "Failed to decode $APP/Contents/embedded.provisionprofile"
fi

PROFILE_APP_ID=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:com.apple.application-identifier" "$PROFILE_PLIST" 2>/dev/null || true)
PROFILE_TEAM_ID=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:com.apple.developer.team-identifier" "$PROFILE_PLIST" 2>/dev/null || true)
BETA_ACTIVE=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:beta-reports-active" "$PROFILE_PLIST" 2>/dev/null || true)

if [[ "$PROFILE_APP_ID" == *".*" ]] && [ -n "$BUNDLE_ID" ]; then
  EFFECTIVE_APP_ID="${PROFILE_APP_ID%\*}${BUNDLE_ID}"
else
  EFFECTIVE_APP_ID="$PROFILE_APP_ID"
fi

echo "    bundleId=${BUNDLE_ID:-unknown} effectiveAppId=${EFFECTIVE_APP_ID:-unknown} teamId=${PROFILE_TEAM_ID:-unknown} beta-reports-active=${BETA_ACTIVE:-unset}"

if [ -n "$EFFECTIVE_APP_ID" ]; then
  /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $EFFECTIVE_APP_ID" "$SIGN_ENTITLEMENTS"
fi
if [ -n "$PROFILE_TEAM_ID" ]; then
  /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $PROFILE_TEAM_ID" "$SIGN_ENTITLEMENTS"
fi
if [ "$BETA_ACTIVE" = "true" ] || [ "$BETA_ACTIVE" = "TRUE" ]; then
  /usr/libexec/PlistBuddy -c "Add :beta-reports-active bool true" "$SIGN_ENTITLEMENTS"
fi

if [ -d "$APP/Contents/Frameworks" ]; then
  echo "==> Signing Frameworks"
  find "$APP/Contents/Frameworks" -maxdepth 1 \( -name "*.dylib" -o -name "*.framework" \) -print0 |
    while IFS= read -r -d '' item; do
      codesign --force --sign "$APPLE_DISTRIBUTION_IDENTITY" \
        --options runtime --timestamp "$item"
    done
fi

echo "==> Signing app ($APPLE_DISTRIBUTION_IDENTITY)"
if ! codesign --force --sign "$APPLE_DISTRIBUTION_IDENTITY" \
  --entitlements "$SIGN_ENTITLEMENTS" --options runtime --timestamp "$APP" 2>/tmp/mas-codesign.err; then
  echo "    WARN: Standard codesign failed ($(head -2 /tmp/mas-codesign.err | tail -1)), retrying with --deep"
  codesign --force --deep --sign "$APPLE_DISTRIBUTION_IDENTITY" \
    --entitlements "$SIGN_ENTITLEMENTS" --options runtime --timestamp "$APP"
fi

echo "==> Verifying signature"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --entitlements :- "$APP" 2>/dev/null || true

echo "==> Building pkg ($APPLE_INSTALLER_IDENTITY)"
rm -f "$OUT_DIR"/NRL-Pulse_*.pkg
productbuild --component "$APP" /Applications \
  --sign "$APPLE_INSTALLER_IDENTITY" --timestamp "$PKG"

echo ""
echo "Done: $PKG"
