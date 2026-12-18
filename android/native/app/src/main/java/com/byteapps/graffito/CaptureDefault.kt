package com.byteapps.graffito

/**
 * Settings → "Block screenshots" when `config.json` holds no saved choice
 * (Sal, 2026-12-18): ON in a release build, so the secret screens are
 * capture-proof out of the box; OFF in a debuggable (debug / test) build, where
 * blocked screens would capture black and break screenshots, walk-throughs and
 * bug reports. A saved choice always wins (the shell's
 * `block_screenshots_from_config`).
 */
fun blockScreenshotsDefaultFor(debuggable: Boolean): Boolean = !debuggable
