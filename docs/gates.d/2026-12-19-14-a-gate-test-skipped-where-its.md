A gate test skipped where its precondition was missing (Wave 4's write-path test had no node in CI). CI and native-verify pass `require_node=1`, and a missing node fails instead of skipping.
