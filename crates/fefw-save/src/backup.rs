//! Backups made before a slot is overwritten: `<name>.bak` once, then `<name>.bak1`,
//! `<name>.bak2`, ... keeping the 9 newest numbered ones. `.bak` is never deleted.
use std::path::Path;

use crate::error::Result;

const KEEP: usize = 9;

/// Numbers of the existing `<name>.bak<N>` files, ascending.
fn numbered(dir: &Path, name: &str) -> Result<Vec<u64>> {
    let prefix = format!("{name}.bak");
    let mut out: Vec<u64> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let f = e.file_name().into_string().ok()?;
            let n = f.strip_prefix(&prefix)?;
            (!n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
                .then(|| n.parse().ok())
                .flatten()
        })
        .collect();
    out.sort_unstable();
    Ok(out)
}

/// Copies the slot file `dir/name` to its next backup; returns the backup's file name, or
/// `None` when there is no file to back up.
pub fn make(dir: &Path, name: &str) -> Result<Option<String>> {
    let src = dir.join(name);
    if !src.is_file() {
        return Ok(None);
    }
    let first = format!("{name}.bak");
    if !dir.join(&first).exists() {
        std::fs::copy(&src, dir.join(&first))?;
        return Ok(Some(first));
    }
    let next = numbered(dir, name)?.last().map_or(1, |n| n + 1);
    let file = format!("{name}.bak{next}");
    std::fs::copy(&src, dir.join(&file))?;
    let all = numbered(dir, name)?;
    for n in all.iter().take(all.len().saturating_sub(KEEP)) {
        std::fs::remove_file(dir.join(format!("{name}.bak{n}")))?;
    }
    Ok(Some(file))
}
