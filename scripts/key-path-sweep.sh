#!/usr/bin/env bash
# List every tracked Rust, Kotlin, Java, Swift and Slint file (plus the Android manifests and the
# entitlements) that uses a key, encryption, randomness, secret-handling, storage or signing term but
# is neither on the key list (scripts/key-paths.txt) nor exempted with a reason in
# scripts/key-paths-not-listed.txt. Exit 1 when any is printed. The logic lives in
# scripts/check-key-review.py (sweep()), which `--lint` also runs and `--self-test` tests.
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
exec python3 -I "$root/scripts/check-key-review.py" --sweep --repo "$root"
