#![allow(dead_code)]
use fefw_data::{Names, Sources};
use fefw_save::session::Session;
use std::path::{Path, PathBuf};

pub fn slots_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/slots")
}

/// Copies `fixtures/slots/*` into a temp dir and opens it; `None` (with a skip note) when
/// there are no fixtures.
pub fn fixture_session() -> Option<(tempfile::TempDir, Session)> {
    let src = slots_dir();
    let Ok(rd) = std::fs::read_dir(&src) else {
        println!("skip: no fixtures");
        return None;
    };
    let tmp = tempfile::tempdir().ok()?;
    for e in rd.flatten().filter(|e| e.path().is_file()) {
        std::fs::copy(e.path(), tmp.path().join(e.file_name())).ok()?;
    }
    let s = Session::open(tmp.path()).ok()?;
    Some((tmp, s))
}

/// Names from the dump (cache in a temp folder), else ids-only.
pub fn names() -> Names {
    let src = Sources::find(Some(Path::new(
        r"S:\Recomps\Fire Emblem Fortune's Weave\fefw.ini",
    )));
    let cache = tempfile::tempdir().ok();
    Names::load_or_build(src.as_ref(), cache.as_ref().map(|c| c.path()))
}
