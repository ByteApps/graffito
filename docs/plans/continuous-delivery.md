# Ship every merge to main to testers

Status: requested by the maintainer (2026-12-11, by voice): every merge to
main goes to Google Play testing and TestFlight, and the Mac installer goes
up as a GitHub Release whose notes link to the TestFlight and Play tests.

## Intent
Releases were cut by hand from the maintainer's Mac
(`scripts/play-release.sh`, `scripts/ios-archive-upload.sh`), signed with
keys in the private companion checkout. Testers only saw a build when
someone ran those scripts. With CI (PR 57) and the merge queue in place, main
is always tested, so it can ship to testers on every merge.

## What runs (`.github/workflows/deliver.yml`, on push to main)
- **setup:** works out the build number and which platforms have their
  secrets. A platform without secrets is skipped with a notice, not failed,
  so this can merge before the secrets exist.
- **Android to Google Play:** `scripts/build-play-bundle.sh` (unchanged
  pipeline: cargo-apk, unstripped symbols zip, stripped .so, Gradle
  `bundleRelease` signed with the upload key), then `fastlane android beta`
  uploads the .aab and its native symbols in one Play edit to the track in
  `PLAY_TRACK` (default `beta`, which is open testing). The store listing is not touched
  (`SUPPLY_SKIP_LISTING=1`); "What's new" is the merge's commit subject.
- **iOS to TestFlight:** `scripts/ci/ios-testflight.sh` archives with
  manual signing (Apple Distribution certificate + App Store profile) and
  uploads with the App Store Connect API key. The archive's dSYMs are kept
  as a 90-day workflow artifact for crash symbolication.
- **Mac to GitHub Releases:** `scripts/ci/mac-dmg.sh` archives the
  `graffito-mac` target, signs it with Developer ID (same sandbox and
  Hardened Runtime as the App Store build), builds a .dmg, notarizes and
  staples it, and publishes it as release `build-N`, marked latest so it
  shows on the repo's front page. The notes link to TestFlight and Play
  when `TESTFLIGHT_PUBLIC_LINK` and `PLAY_TESTING_LINK` are set.

Runs are queued, never cancelled midway, so build numbers reach each store
in order.

## Build numbers
`BUILD_NUMBER_OFFSET` (default 100) + the workflow's run number. It is the
Play versionCode, the iOS/Mac `CURRENT_PROJECT_VERSION` and the release
tag. 100 is above everything shipped by hand (Play versionCode 20,
TestFlight build about 76). A re-run reuses its number: Play's "already
used" answer is treated as done, App Store Connect rejects the duplicate,
and the GitHub Release gets its .dmg replaced. The Android `versionName`
and Apple `MARKETING_VERSION` stay as committed; set the repo variable
`APPLE_MARKETING_VERSION` if App Store Connect has closed the committed
version (1.0) for new builds.

## Secrets and variables to add (Settings > Secrets and variables > Actions)
Never committed; each comes from the private companion or the Apple and
Google consoles.

Secrets, Android:
- `ANDROID_UPLOAD_KEYSTORE_BASE64`: `base64 -i <upload keystore>` of the
  file `ANDROID_UPLOAD_KEYSTORE` points at in `private/graffito/android-signing.env`.
- `ANDROID_UPLOAD_KEYSTORE_PASSWORD`: `ANDROID_UPLOAD_KEYSTORE_PASSWORD`
  from the same file.
- `PLAY_SERVICE_ACCOUNT_JSON`: the contents of
  `private/graffito/play/play-supply-key.json`.

Secrets, Apple (iOS and Mac):
- `ASC_KEY_ID`, `ASC_ISSUER_ID`: from `appstore/config.local.env`.
- `ASC_KEY_P8`: the contents of the `.p8` file `ASC_KEY_PATH` points at.

Secrets, iOS:
- `IOS_DISTRIBUTION_CERT_P12_BASE64`, `IOS_DISTRIBUTION_CERT_PASSWORD`:
  Keychain Access > the "Apple Distribution" certificate with its key >
  Export as .p12 with a password, then `base64 -i cert.p12`.
- `IOS_APPSTORE_PROFILE_BASE64`: an App Store provisioning profile for
  `com.byteapps.graffito` with iCloud (key-value storage), from
  developer.apple.com > Profiles, then `base64 -i <file>.mobileprovision`.

Secrets, Mac:
- `MAC_DEVELOPER_ID_CERT_P12_BASE64`, `MAC_DEVELOPER_ID_CERT_PASSWORD`: the
  "Developer ID Application" certificate exported the same way.
- `MAC_DEVELOPER_ID_PROFILE_BASE64`: a Developer ID provisioning profile for
  `com.byteapps.graffito` (macOS), needed because the app uses
  keychain-access-groups and iCloud key-value storage.

Variables:
- `APPLE_TEAM_ID` (required for iOS and Mac): the team id in `signing.env`.
- `PLAY_TRACK`: `beta` (open testing, default), or `internal`/`alpha`/`production`. Open testing must be active (not paused) in Play Console for testers to get the build.
- `TESTFLIGHT_PUBLIC_LINK`, `PLAY_TESTING_LINK`: tester invite links for
  the release notes. Today they are `https://testflight.apple.com/join/WctNAbGu`
  (the Public Beta group's public link) and
  `https://play.google.com/apps/testing/com.byteapps.graffito` (Play open
  testing, which only lets testers in while that track is active).
- Optional: `BUILD_NUMBER_OFFSET`, `APPLE_MARKETING_VERSION`,
  `ANDROID_UPLOAD_KEY_ALIAS` (default `upload`).

## Not included, on purpose
- No store listing, screenshots or App Review submission: those stay
  deliberate local runs (`fastlane ios submit`, `fastlane android metadata`).
- TestFlight external groups and Beta App Review: the build lands in
  TestFlight for internal testers; adding it to the Public Beta group stays
  `scripts/testflight-attach.sh` until that is wanted on every merge.
- Mac App Store upload: the Mac build here is the direct download.

## Risks
- The workflow only runs on main, so this pull request's CI does not
  exercise it; the first merge with secrets set is its real test.
  `workflow_dispatch` lets it be run by hand.
- cargo-apk on the runner uses the image's newest NDK, which may differ from
  the maintainer's Mac.
- Developer ID signing of a sandboxed app with iCloud key-value storage and
  a keychain access group needs a Developer ID profile that carries those
  entitlements. If Apple's profile can't, the Mac job fails at export and
  the Mac build needs those entitlements trimmed for the download build.
- Certificates and profiles expire (a year); the jobs then fail at signing
  until the secrets are refreshed. The signing step prints the profile's expiry date.
- The keystore, keys and certificates are readable by any workflow on main.
  Only maintainers can change main, through the merge queue.
