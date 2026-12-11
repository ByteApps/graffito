#!/usr/bin/env bash
# CI only (.github/workflows/deliver.yml): put one signing certificate and its
# provisioning profile where xcodebuild finds them on a throwaway runner.
#
#   scripts/ci/apple-signing.sh setup   # needs the env below
#   scripts/ci/apple-signing.sh cleanup # deletes the keychain and the profile
#
# Env for setup (all from GitHub Actions secrets, never from the repo):
#   CERT_P12_BASE64   the .p12 export of the certificate + its private key
#   CERT_PASSWORD     the password set when exporting that .p12
#   PROFILE_BASE64    the matching .mobileprovision / .provisionprofile
#   PROFILE_EXT       mobileprovision (iOS) or provisionprofile (macOS)
#
# Writes to $GITHUB_ENV: SIGNING_KEYCHAIN, PROFILE_UUID, PROFILE_NAME, and
# SIGNING_IDENTITY (the certificate's SHA-1, so codesign never has to guess
# between two identities with the same common-name prefix).
#
# Local builds do not use this: they sign through the Xcode session (see
# scripts/ios-archive-upload.sh).
set -euo pipefail

cmd="${1:-}"
: "${RUNNER_TEMP:?run this on a GitHub Actions runner}"
KEYCHAIN="$RUNNER_TEMP/graffito-signing.keychain-db"
PROFILE_DIRS=(
  "$HOME/Library/MobileDevice/Provisioning Profiles"
  "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
)

case "$cmd" in
setup)
  for v in CERT_P12_BASE64 CERT_PASSWORD PROFILE_BASE64 PROFILE_EXT; do
    [ -n "${!v:-}" ] || { echo "!! $v is empty" >&2; exit 1; }
  done

  # A random password for a keychain that lives only as long as this job.
  KC_PASS="$(openssl rand -hex 24)"
  echo "::add-mask::$KC_PASS"
  P12="$RUNNER_TEMP/signing-cert.p12"
  printf '%s' "$CERT_P12_BASE64" | base64 --decode > "$P12"

  security create-keychain -p "$KC_PASS" "$KEYCHAIN"
  security set-keychain-settings -lut 21600 "$KEYCHAIN"
  security unlock-keychain -p "$KC_PASS" "$KEYCHAIN"
  security import "$P12" -k "$KEYCHAIN" -P "$CERT_PASSWORD" -f pkcs12 \
    -T /usr/bin/codesign -T /usr/bin/security -T /usr/bin/productbuild
  rm -f "$P12"
  # Let codesign use the key without a UI prompt.
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KC_PASS" "$KEYCHAIN" >/dev/null
  # Search the new keychain first, keep the runner's own after it.
  # shellcheck disable=SC2046
  security list-keychains -d user -s "$KEYCHAIN" $(security list-keychains -d user | tr -d '"')

  IDENTITY="$(security find-identity -v -p codesigning "$KEYCHAIN" | awk 'NR==1 && $2 ~ /^[0-9A-F]{40}$/ {print $2}')"
  [ -n "$IDENTITY" ] || { echo "!! no code-signing identity in the imported .p12" >&2; exit 1; }
  echo "== signing identity: $(security find-identity -v -p codesigning "$KEYCHAIN" | sed -n 1p)"

  PROFILE="$RUNNER_TEMP/signing.$PROFILE_EXT"
  printf '%s' "$PROFILE_BASE64" | base64 --decode > "$PROFILE"
  PLIST="$RUNNER_TEMP/signing-profile.plist"
  security cms -D -i "$PROFILE" > "$PLIST"
  UUID="$(/usr/libexec/PlistBuddy -c 'Print :UUID' "$PLIST")"
  NAME="$(/usr/libexec/PlistBuddy -c 'Print :Name' "$PLIST")"
  EXPIRES="$(/usr/libexec/PlistBuddy -c 'Print :ExpirationDate' "$PLIST")"
  echo "== provisioning profile: $NAME ($UUID), expires $EXPIRES"
  for d in "${PROFILE_DIRS[@]}"; do
    mkdir -p "$d"
    cp "$PROFILE" "$d/$UUID.$PROFILE_EXT"
  done
  rm -f "$PROFILE" "$PLIST"

  {
    echo "SIGNING_KEYCHAIN=$KEYCHAIN"
    echo "SIGNING_IDENTITY=$IDENTITY"
    echo "PROFILE_UUID=$UUID"
    echo "PROFILE_NAME=$NAME"
  } >> "$GITHUB_ENV"
  ;;
cleanup)
  security delete-keychain "$KEYCHAIN" 2>/dev/null || true
  for d in "${PROFILE_DIRS[@]}"; do
    [ -n "${PROFILE_UUID:-}" ] && rm -f "$d/$PROFILE_UUID".* || true
  done
  ;;
*)
  echo "usage: $0 setup|cleanup" >&2
  exit 2
  ;;
esac
