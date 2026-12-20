Two verify runs at once (two workers' pgrep checks raced). `native-verify.sh` holds a machine-wide lock, and a later run waits.
