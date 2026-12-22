//! A test's data directory is named after the process id, which the system
//! reuses: without clearing it first, a test can start on the files an earlier
//! run left behind (2026-12-22: four tests failed on a directory two days old).

#[test]
fn every_process_id_directory_is_cleared_before_use() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests");
    let needle = concat!("process::", "id()");
    let (mut seen, mut bad) = (0, Vec::new());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, _) in lines.iter().enumerate().filter(|(_, l)| l.contains(needle)) {
            seen += 1;
            if !lines.get(i + 1).is_some_and(|l| l.contains("remove_dir_all(&dir)")) {
                bad.push(format!("{}:{}", path.display(), i + 1));
            }
        }
    }
    assert!(seen >= 30, "only {seen} directories found: did the pattern change?");
    assert!(bad.is_empty(), "clear the directory on the next line (remove_dir_all): {bad:?}");
}
