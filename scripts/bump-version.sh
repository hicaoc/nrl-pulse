#!/usr/bin/env bash
# Usage: ./scripts/bump-version.sh [major|minor|patch]
set -euo pipefail

TYPE=${1:-patch}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

CURRENT=$(grep -m1 '^version' rust-desktop/nrl-gpui/Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
IFS='.' read -r MAJOR MINOR PATCH <<< "$CURRENT"

case "$TYPE" in
  major) MAJOR=$((MAJOR+1)); MINOR=0; PATCH=0 ;;
  minor) MINOR=$((MINOR+1)); PATCH=0 ;;
  patch) PATCH=$((PATCH+1)) ;;
  *) echo "Usage: $0 [major|minor|patch]"; exit 1 ;;
esac

NEW="$MAJOR.$MINOR.$PATCH"
echo "Version: $CURRENT -> $NEW"

sed -i.bak -E "0,/^version = \"$CURRENT\"/s//version = \"$NEW\"/" rust-desktop/nrl-core/Cargo.toml
sed -i.bak -E "0,/^version = \"$CURRENT\"/s//version = \"$NEW\"/" rust-desktop/nrl-gpui/Cargo.toml
rm -f rust-desktop/nrl-core/Cargo.toml.bak rust-desktop/nrl-gpui/Cargo.toml.bak

if [ -f packaging/store/mas-bundle-version.txt ]; then
  CUR_BUILD=$(tr -d '[:space:]' < packaging/store/mas-bundle-version.txt)
  NEXT_BUILD=$((CUR_BUILD + 1))
  echo "$NEXT_BUILD" > packaging/store/mas-bundle-version.txt
  echo "MAS bundleVersion: $CUR_BUILD -> $NEXT_BUILD"
fi

echo "Updated Cargo.toml versions to $NEW."
echo "Next:"
echo "  git add rust-desktop/nrl-core/Cargo.toml rust-desktop/nrl-gpui/Cargo.toml packaging/store/mas-bundle-version.txt"
echo "  git commit -m \"release: v$NEW\""
echo "  git push origin main"
