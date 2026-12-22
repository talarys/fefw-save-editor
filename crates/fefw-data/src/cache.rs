//! The on-disk cache of the built name tables: one file, named after the inputs it was built from.
use crate::error::{DataError, Result};
use crate::raw::Kind;
use crate::sources::Sources;
use crate::tables::NameTables;
use crate::{mods, msbt};
use fefw_save::hash::fnv1_64;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Bump when `NameTables` changes shape.
pub const FORMAT: u32 = 1;

/// Bump on any resolve/mods/flags/supports change: the key covers the input files, not the build
/// logic, so a logic change without a bump would keep serving stale tables.
pub const LOGIC: u32 = 2;

/// Upper bound for the decompressed cache, so a corrupt file cannot eat all memory.
const MAX_CACHE: u64 = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct CacheFile {
    format: u32,
    key: u64,
    tables: NameTables,
}

fn stamp(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let nanos = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            format!("{} {nanos}", m.len())
        }
        Err(_) => "missing".to_string(),
    }
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Hash over `FORMAT`, `LOGIC`, the crate version, the folders, and the path, size and modification time of every file the
/// build reads (all `GameData/*.bin`, the four English message files, every mod patch file).
pub fn input_key(src: &Sources) -> Result<u64> {
    input_key_with(src, LOGIC)
}

/// `input_key` with an explicit logic revision (so a test can show that `LOGIC` is part of the key).
pub fn input_key_with(src: &Sources, logic: u32) -> Result<u64> {
    let gd = src.romfs.join("GameData");
    let rd = std::fs::read_dir(&gd).map_err(|source| DataError::Io {
        path: gd.clone(),
        source,
    })?;
    let mut lines: Vec<String> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "bin") {
            lines.push(format!("{} {}", rel(&src.romfs, &p), stamp(&p)));
        }
    }
    let msg = src.romfs.join("Msg");
    match msbt::english_dir(&msg) {
        Some(dir) => {
            for kind in Kind::ALL {
                let p = dir.join(format!("{}.msbt.zst", kind.msg_stem()));
                lines.push(format!("{} {}", rel(&src.romfs, &p), stamp(&p)));
            }
        }
        None => lines.push("Msg missing".to_string()),
    }
    if let Some(m) = &src.mods {
        for p in mods::find_patch_files(m) {
            lines.push(format!("mods/{} {}", rel(m, &p), stamp(&p)));
        }
    }
    lines.sort();
    let mut text = format!(
        "format {FORMAT}\nlogic {logic}\nversion {}\nromfs {}\n",
        env!("CARGO_PKG_VERSION"),
        src.romfs.display()
    );
    match &src.mods {
        Some(m) => {
            let _ = writeln!(text, "mods {}", m.display());
        }
        None => text.push_str("mods none\n"),
    }
    for l in lines {
        text.push_str(&l);
        text.push('\n');
    }
    Ok(fnv1_64(text.as_bytes()))
}

pub fn path(dir: &Path, key: u64) -> PathBuf {
    dir.join(format!("names-{key:016x}.bin"))
}

fn io(path: &Path, source: std::io::Error) -> DataError {
    DataError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Writes the cache (to a `.tmp` file, then renamed over the real name) and deletes every
/// other `names-*.bin` and stale `names-*.tmp` (left by a crashed run) in `dir`.
pub fn store(dir: &Path, key: u64, t: &NameTables) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
    let json = serde_json::to_vec(&CacheFile {
        format: FORMAT,
        key,
        tables: t.clone(),
    })
    .map_err(|e| DataError::malformed("cache", &e.to_string()))?;
    let packed = zstd::encode_all(&json[..], 3).map_err(|e| io(dir, e))?;
    let target = path(dir, key);
    let tmp = dir.join(format!("names-{key:016x}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, packed).map_err(|e| io(&tmp, e))?;
    if let Err(e) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(&target, e));
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("names-")
                && (name.ends_with(".bin") || name.ends_with(".tmp"))
                && e.path() != target
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

/// The cached tables, or `None` for a missing, corrupt or mismatched file.
pub fn load(dir: &Path, key: u64) -> Option<NameTables> {
    let file = std::fs::File::open(path(dir, key)).ok()?;
    let dec = zstd::stream::read::Decoder::new(file).ok()?;
    let mut json = Vec::new();
    dec.take(MAX_CACHE + 1).read_to_end(&mut json).ok()?;
    if json.len() as u64 > MAX_CACHE {
        return None;
    }
    let c: CacheFile = serde_json::from_slice(&json).ok()?;
    (c.format == FORMAT && c.key == key).then_some(c.tables)
}
