#!/usr/bin/env bash
# CI only (.github/workflows/deliver.yml): build the Mac app for download
# outside the Mac App Store. Archives the graffito-mac target, signs it with
# the Developer ID Application certificate and Developer ID provisioning
# profile that apple-signing.sh set up, wraps it in a .dmg, has Apple
# notarize the .dmg and staples the ticket, so Gatekeeper opens it without a
# warning. Same app, same sandbox and Hardened Runtime as the App Store
# build; only the signature differs.
#
# Env: APPLE_TEAM_ID, ASC_KEY_ID, ASC_ISSUER_ID, ASC_KEY_PATH, BUILD_NUMBER,
#      PROFILE_UUID + SIGNING_KEYCHAIN + SIGNING_IDENTITY (apple-signing.sh),
#      MARKETING_VERSION (optional), DMG_NAME (output file name).
# Output: build/ci-mac/$DMG_NAME
set -euo pipefail
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO"

for v in APPLE_TEAM_ID ASC_KEY_ID ASC_ISSUER_ID ASC_KEY_PATH BUILD_NUMBER PROFILE_UUID SIGNING_KEYCHAIN SIGNING_IDENTITY DMG_NAME; do
  [ -n "${!v:-}" ] || { echo "!! $v is empty" >&2; exit 1; }
done

BUNDLE_ID=com.byteapps.graffito
BUILD_DIR="$REPO/build/ci-mac"
ARCHIVE="$BUILD_DIR/graffito-mac.xcarchive"
EXPORT_DIR="$BUILD_DIR/export"
EXPORT_OPTS="$BUILD_DIR/ExportOptions.plist"
LOG="$BUILD_DIR/archive.log"
DMG="$BUILD_DIR/$DMG_NAME"
rm -rf "$BUILD_DIR"; mkdir -p "$BUILD_DIR"

echo "==> xcodegen generate (team $APPLE_TEAM_ID)"
DEVELOPMENT_TEAM="$APPLE_TEAM_ID" xcodegen generate --spec "$REPO/project.yml"

VERSION_ARGS=( CURRENT_PROJECT_VERSION="$BUILD_NUMBER" )
[ -n "${MARKETING_VERSION:-}" ] && VERSION_ARGS+=( MARKETING_VERSION="$MARKETING_VERSION" )

archive() {
  echo "==> xcodebuild archive (universal), build $BUILD_NUMBER"
  xcodebuild \
    -project "$REPO/graffito.xcodeproj" \
    -scheme graffito-mac \
    -configuration Release \
    -destination 'generic/platform=macOS' \
    -archivePath "$ARCHIVE" \
    CODE_SIGN_STYLE=Manual \
    DEVELOPMENT_TEAM="$APPLE_TEAM_ID" \
    CODE_SIGN_IDENTITY="Developer ID Application" \
    PROVISIONING_PROFILE_SPECIFIER="$PROFILE_UUID" \
    OTHER_CODE_SIGN_FLAGS="--keychain $SIGNING_KEYCHAIN --timestamp" \
    "${VERSION_ARGS[@]}" \
    archive 2>&1 | tee "$LOG"
  grep -q "ARCHIVE SUCCEEDED" "$LOG"
}
if ! archive; then
  if grep -q "missing Metal Toolchain" "$LOG"; then
    echo "==> Metal Toolchain missing; downloading and retrying once"
    xcodebuild -downloadComponent MetalToolchain || true
    rm -rf "$ARCHIVE"; archive
  else
    echo "!! archive failed" >&2; exit 1
  fi
fi

cat > "$EXPORT_OPTS" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>developer-id</string>
  <key>destination</key><string>export</string>
  <key>signingStyle</key><string>manual</string>
  <key>signingCertificate</key><string>Developer ID Application</string>
  <key>teamID</key><string>$APPLE_TEAM_ID</string>
  <key>provisioningProfiles</key>
  <dict><key>$BUNDLE_ID</key><string>$PROFILE_UUID</string></dict>
</dict>
</plist>
PLIST

echo "==> export (Developer ID)"
xcodebuild -exportArchive \
  -archivePath "$ARCHIVE" \
  -exportOptionsPlist "$EXPORT_OPTS" \
  -exportPath "$EXPORT_DIR"
APP="$EXPORT_DIR/Graffito.app"
[ -d "$APP" ] || { echo "!! no Graffito.app in $EXPORT_DIR" >&2; ls -la "$EXPORT_DIR" >&2; exit 1; }
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --entitlements - "$APP" | head -40 || true

echo "==> build $DMG_NAME"
STAGE="$BUILD_DIR/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/$(basename "$APP")"
ln -s /Applications "$STAGE/Applications"
# hdiutil's own size guess for -srcfolder can come out too small for this
# app ("No space left on device" while copying, seen on the first CI run),
# so size the image from the staged folder plus headroom. UDZO compresses
# the result, so the extra space costs nothing in the download.
STAGE_MB="$(du -sm "$STAGE" | cut -f1)"
DMG_MB=$(( STAGE_MB + STAGE_MB / 5 + 64 ))
echo "    staged ${STAGE_MB} MB, image ${DMG_MB} MB"
hdiutil create -volname Graffito -srcfolder "$STAGE" -fs HFS+ -size "${DMG_MB}m" -ov -format UDZO "$DMG"
codesign --sign "$SIGNING_IDENTITY" --keychain "$SIGNING_KEYCHAIN" --timestamp "$DMG"

echo "==> notarize (waits for Apple)"
NOTARY_JSON="$BUILD_DIR/notary.json"
xcrun notarytool submit "$DMG" \
  --key "$ASC_KEY_PATH" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID" \
  --wait --timeout 45m --output-format json | tee "$NOTARY_JSON"
STATUS="$(/usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("status",""))' "$NOTARY_JSON")"
if [ "$STATUS" != "Accepted" ]; then
  ID="$(/usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("id",""))' "$NOTARY_JSON")"
  echo "!! notarization status: ${STATUS:-unknown}" >&2
  [ -n "$ID" ] && xcrun notarytool log "$ID" \
    --key "$ASC_KEY_PATH" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID" >&2 || true
  exit 1
fi
xcrun stapler staple "$DMG"
xcrun stapler validate "$DMG"
spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
echo "✅ $DMG signed, notarized and stapled"
