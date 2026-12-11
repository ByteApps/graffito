#!/usr/bin/env bash
# CI only (.github/workflows/deliver.yml): archive the iOS app, sign it for
# the App Store with the certificate and profile that apple-signing.sh set
# up, and upload it to App Store Connect, where it lands in TestFlight once
# Apple has processed it.
#
# Differs from the local scripts/ios-archive-upload.sh on purpose: that one
# signs through the Xcode Apple-ID session, which a runner does not have.
# Here signing is manual (Apple Distribution certificate + App Store
# provisioning profile from secrets), and the App Store Connect API key only
# uploads.
#
# Env: APPLE_TEAM_ID, ASC_KEY_ID, ASC_ISSUER_ID, ASC_KEY_PATH, BUILD_NUMBER,
#      PROFILE_UUID + SIGNING_KEYCHAIN (from apple-signing.sh setup),
#      MARKETING_VERSION (optional; project.yml's value when unset).
set -euo pipefail
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO"

for v in APPLE_TEAM_ID ASC_KEY_ID ASC_ISSUER_ID ASC_KEY_PATH BUILD_NUMBER PROFILE_UUID SIGNING_KEYCHAIN; do
  [ -n "${!v:-}" ] || { echo "!! $v is empty" >&2; exit 1; }
done
[ -s "$ASC_KEY_PATH" ] || { echo "!! no App Store Connect key at $ASC_KEY_PATH" >&2; exit 1; }

BUNDLE_ID=com.byteapps.graffito
BUILD_DIR="$REPO/build/ci-ios"
ARCHIVE="$BUILD_DIR/graffito.xcarchive"
EXPORT_DIR="$BUILD_DIR/export"
EXPORT_OPTS="$BUILD_DIR/ExportOptions.plist"
LOG="$BUILD_DIR/archive.log"
rm -rf "$BUILD_DIR"; mkdir -p "$BUILD_DIR"

echo "==> xcodegen generate (team $APPLE_TEAM_ID)"
DEVELOPMENT_TEAM="$APPLE_TEAM_ID" xcodegen generate --spec "$REPO/project.yml"

VERSION_ARGS=( CURRENT_PROJECT_VERSION="$BUILD_NUMBER" )
[ -n "${MARKETING_VERSION:-}" ] && VERSION_ARGS+=( MARKETING_VERSION="$MARKETING_VERSION" )

archive() {
  echo "==> xcodebuild archive, build $BUILD_NUMBER"
  xcodebuild \
    -project "$REPO/graffito.xcodeproj" \
    -scheme graffito \
    -configuration Release \
    -destination 'generic/platform=iOS' \
    -archivePath "$ARCHIVE" \
    CODE_SIGN_STYLE=Manual \
    DEVELOPMENT_TEAM="$APPLE_TEAM_ID" \
    CODE_SIGN_IDENTITY="Apple Distribution" \
    PROVISIONING_PROFILE_SPECIFIER="$PROFILE_UUID" \
    OTHER_CODE_SIGN_FLAGS="--keychain $SIGNING_KEYCHAIN" \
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
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>upload</string>
  <key>signingStyle</key><string>manual</string>
  <key>signingCertificate</key><string>Apple Distribution</string>
  <key>teamID</key><string>$APPLE_TEAM_ID</string>
  <key>provisioningProfiles</key>
  <dict><key>$BUNDLE_ID</key><string>$PROFILE_UUID</string></dict>
  <key>uploadSymbols</key><true/>
  <!-- CI sets the build number itself (BUILD_NUMBER); don't let Xcode change it. -->
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict>
</plist>
PLIST

echo "==> export + upload to App Store Connect"
xcodebuild -exportArchive \
  -archivePath "$ARCHIVE" \
  -exportOptionsPlist "$EXPORT_OPTS" \
  -exportPath "$EXPORT_DIR" \
  -authenticationKeyPath "$ASC_KEY_PATH" \
  -authenticationKeyID "$ASC_KEY_ID" \
  -authenticationKeyIssuerID "$ASC_ISSUER_ID" 2>&1 | tee "$BUILD_DIR/upload.log"
if ! grep -q "EXPORT SUCCEEDED" "$BUILD_DIR/upload.log"; then
  # A re-run of a job whose upload already went through: App Store Connect
  # refuses the same build number twice. The build is there, so carry on to
  # the TestFlight step instead of failing.
  if grep -qiE "bundle version must be higher|has already been (uploaded|used)|DUPLICATE" "$BUILD_DIR/upload.log"; then
    echo "::notice::build $BUILD_NUMBER is already on App Store Connect (a re-run of a finished upload)."
  else
    echo "!! upload did not succeed" >&2; exit 1
  fi
fi

# The version Apple files this build under (CFBundleShortVersionString), for
# the TestFlight step that adds it to the Public Beta group.
APP_VERSION="$(/usr/libexec/PlistBuddy -c "Print :ApplicationProperties:CFBundleShortVersionString" "$ARCHIVE/Info.plist")"
[ -n "${GITHUB_ENV:-}" ] && echo "APP_VERSION=$APP_VERSION" >> "$GITHUB_ENV"
echo "✅ build $APP_VERSION ($BUILD_NUMBER) uploaded; it appears in TestFlight after Apple finishes processing it."
