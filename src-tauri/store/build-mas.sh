#!/usr/bin/env bash
# NRL Pulse — Mac App Store 签名打包脚本
#
# 前置：先构建 MAS 版 .app（未签名、无私有 API、无内置更新、App Sandbox）：
#   make build-mas
# 等价于：
#   pnpm build && ./node_modules/.bin/tauri build \
#     --config src-tauri/tauri.mas.json \
#     --target universal-apple-darwin --bundles app -- --no-default-features
#
# 必需环境变量：
#   APPLE_DISTRIBUTION_IDENTITY   应用签名身份，如 "3rd Party Mac Developer Application: 名称 (TEAMID)"
#                                 或 "Apple Distribution: 名称 (TEAMID)"
#   APPLE_INSTALLER_IDENTITY      pkg 签名身份，如 "3rd Party Mac Developer Installer: 名称 (TEAMID)"
#   MAS_PROVISIONING_PROFILE      Mac App Store 描述文件路径（.provisionprofile）
# 可选：
#   MAS_APP_PATH                  .app 路径（默认 universal 构建产物）
#   MAS_OUT_DIR                   输出目录（默认 src-tauri/target/mas）
#
# 产物：$MAS_OUT_DIR/NRL-Pulse_<版本>.pkg，用 Transporter 上传到 App Store Connect
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

fail() { echo "ERROR: $*" >&2; exit 1; }

BUNDLE_DIR="src-tauri/target/universal-apple-darwin/release/bundle/macos"
if [ -z "${MAS_APP_PATH:-}" ]; then
  APP=$(find "$BUNDLE_DIR" -maxdepth 1 -name "*.app" 2>/dev/null | head -1)
  [ -n "$APP" ] || fail "在 $BUNDLE_DIR 找不到 .app，请先执行 make build-mas"
else
  APP="$MAS_APP_PATH"
fi
BASE_ENTITLEMENTS="src-tauri/entitlements.mas.plist"
OUT_DIR="${MAS_OUT_DIR:-src-tauri/target/mas}"

[ -d "$APP" ] || fail "找不到 $APP，请先执行 make build-mas"
[ -f "$BASE_ENTITLEMENTS" ] || fail "找不到 $BASE_ENTITLEMENTS"
[ -n "${APPLE_DISTRIBUTION_IDENTITY:-}" ] || fail "未设置 APPLE_DISTRIBUTION_IDENTITY"
[ -n "${APPLE_INSTALLER_IDENTITY:-}" ] || fail "未设置 APPLE_INSTALLER_IDENTITY"
[ -n "${MAS_PROVISIONING_PROFILE:-}" ] && [ -f "$MAS_PROVISIONING_PROFILE" ] || fail "MAS_PROVISIONING_PROFILE 未指向有效描述文件"

# 版本以构建产物为准（MAS 版通过 tauri.mas.json 覆盖为 1.0.0）
VERSION=$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")
PKG="$OUT_DIR/NRL-Pulse_${VERSION}.pkg"

mkdir -p "$OUT_DIR"

# 注意：仓库中的 entitlements.mas.plist 保持最小权限（不含硬编码 Team ID）。
# 签名时由本脚本用 PlistBuddy 从 embedded.provisionprofile 动态提取
# com.apple.application-identifier / com.apple.developer.team-identifier（及 beta-reports-active）
# 合并到临时 entitlements 文件中，以同时通过 App Store 校验与 TestFlight 90886 检查。

echo "==> 嵌入 provisioning profile"
# macOS 官方要求的文件名是 Contents/embedded.provisionprofile（无 "ing"！）。
# 若误写为 embedded.provisioningprofile，codesign 会把它当作未签名杂散组件拒签
# （迫使回退 --deep），且 App Store Connect / TestFlight 会报 ITMS-90889 警告。
rm -f "$APP/Contents/embedded.provisioningprofile"
cp "$MAS_PROVISIONING_PROFILE" "$APP/Contents/embedded.provisionprofile"

BUNDLE_ID=$(plutil -extract CFBundleIdentifier raw "$APP/Contents/Info.plist" 2>/dev/null || true)
WORK_TMP="${RUNNER_TEMP:-/tmp}"
PROFILE_PLIST="$WORK_TMP/mas-profile-check.plist"
SIGN_ENTITLEMENTS="$WORK_TMP/mas-entitlements-merged.plist"
trap 'rm -f "$PROFILE_PLIST" "$SIGN_ENTITLEMENTS"' EXIT
cp "$BASE_ENTITLEMENTS" "$SIGN_ENTITLEMENTS"

if ! security cms -D -i "$APP/Contents/embedded.provisionprofile" > "$PROFILE_PLIST" 2>/dev/null; then
  fail "security cms 无法解码 $APP/Contents/embedded.provisionprofile，请确认其为有效 Mac App Store 描述文件"
fi

PROFILE_APP_ID=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:com.apple.application-identifier" "$PROFILE_PLIST" 2>/dev/null || true)
PROFILE_TEAM_ID=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:com.apple.developer.team-identifier" "$PROFILE_PLIST" 2>/dev/null || true)
BETA_ACTIVE=$(/usr/libexec/PlistBuddy -c "Print :Entitlements:beta-reports-active" "$PROFILE_PLIST" 2>/dev/null || true)

if [[ "$PROFILE_APP_ID" == *".*" ]] && [ -n "$BUNDLE_ID" ]; then
  EFFECTIVE_APP_ID="${PROFILE_APP_ID%\*}${BUNDLE_ID}"
else
  EFFECTIVE_APP_ID="$PROFILE_APP_ID"
fi

echo "    bundleId=${BUNDLE_ID:-unknown} profileAppId=${PROFILE_APP_ID:-unknown} effectiveAppId=${EFFECTIVE_APP_ID:-unknown} teamId=${PROFILE_TEAM_ID:-unknown} beta-reports-active=${BETA_ACTIVE:-unset}"
if [ -n "$BUNDLE_ID" ] && [ -n "$EFFECTIVE_APP_ID" ] && [[ "$EFFECTIVE_APP_ID" != *".$BUNDLE_ID" ]]; then
  echo "    WARN: 描述文件 application-identifier ($EFFECTIVE_APP_ID) 与 CFBundleIdentifier ($BUNDLE_ID) 不匹配！"
fi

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
  echo "==> 签名 Frameworks"
  find "$APP/Contents/Frameworks" -maxdepth 1 \( -name "*.dylib" -o -name "*.framework" \) -print0 |
    while IFS= read -r -d '' item; do
      codesign --force --sign "$APPLE_DISTRIBUTION_IDENTITY" \
        --options runtime --timestamp "$item"
    done
fi

echo "==> 签名应用 ($APPLE_DISTRIBUTION_IDENTITY)"
# 使用标准文件名 Contents/embedded.provisionprofile 时，codesign 会原生将其作为描述文件封印，
# 无需 --deep 回退，TestFlight 可正常识别。保留 --deep 仅作为兜底保护。
if ! codesign --force --sign "$APPLE_DISTRIBUTION_IDENTITY" \
  --entitlements "$SIGN_ENTITLEMENTS" --options runtime --timestamp "$APP" 2>/tmp/mas-codesign.err; then
  echo "    WARN: 普通签名失败（$(head -2 /tmp/mas-codesign.err | tail -1)），回退 --deep（可能会导致 ITMS-90889）"
  codesign --force --deep --sign "$APPLE_DISTRIBUTION_IDENTITY" \
    --entitlements "$SIGN_ENTITLEMENTS" --options runtime --timestamp "$APP"
fi

echo "==> 校验签名"
codesign --verify --deep --strict --verbose=2 "$APP"
echo "==> 已签入的 entitlements"
codesign -d --entitlements :- "$APP" 2>/dev/null || true

echo "==> 打包 pkg ($APPLE_INSTALLER_IDENTITY)"
rm -f "$OUT_DIR"/NRL-Pulse_*.pkg
productbuild --component "$APP" /Applications \
  --sign "$APPLE_INSTALLER_IDENTITY" --timestamp "$PKG"

echo ""
echo "完成: $PKG"
echo "下一步：用 Transporter（Mac App Store）上传该 pkg，然后在 App Store Connect 提交审核"
