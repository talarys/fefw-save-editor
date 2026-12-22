#![allow(dead_code)]
use std::path::PathBuf;

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every file in `fixtures/slots/`, sorted by name. Empty when there are no saves.
pub fn fixture_slots() -> Vec<(String, Vec<u8>)> {
    let dir = repo_root().join("fixtures").join("slots");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        eprintln!("note: {} missing, fixture tests skipped", dir.display());
        return Vec::new();
    };
    let mut out: Vec<(String, Vec<u8>)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            std::fs::read(e.path()).ok().map(|b| (name, b))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    if out.is_empty() {
        eprintln!("note: no fixture slots, fixture tests skipped");
    }
    out
}

/// The oracle JSON for one slot (`fixtures/oracle/<slot>.json`).
pub fn oracle(slot: &str) -> serde_json::Value {
    let path = repo_root()
        .join("fixtures")
        .join("oracle")
        .join(format!("{slot}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
