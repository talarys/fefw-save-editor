use crate::error::{DataError, Result};
use std::path::{Path, PathBuf};

/// Where the game data lives: the base romfs and, optionally, the mods folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    pub romfs: PathBuf,
    pub mods: Option<PathBuf>,
}

impl Sources {
    /// Reads `romfs` and `mods` from the `[fs]` section of a `fefw.ini`.
    pub fn from_ini(path: &Path) -> Result<Sources> {
        let bytes = std::fs::read(path).map_err(|source| DataError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let text = String::from_utf8_lossy(&bytes);
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
        let base = path.parent().unwrap_or_else(|| Path::new(""));
        let (mut romfs, mut mods) = (None, None);
        let mut in_fs = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                in_fs = section.trim().eq_ignore_ascii_case("fs");
                continue;
            }
            if !in_fs {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key.trim().to_ascii_lowercase().as_str() {
                "romfs" => romfs = Some(resolve(base, value)),
                "mods" => mods = Some(resolve(base, value)),
                _ => {}
            }
        }
        match romfs {
            Some(romfs) => Ok(Sources { romfs, mods }),
            None => Err(DataError::Missing(format!(
                "romfs entry in the [fs] section of {}",
                path.display()
            ))),
        }
    }

    /// Finds the dump: `FEFW_INI`, else `FEFW_ROMFS`, else `default_ini` (the caller's own
    /// location of `fefw.ini`, for example from its settings) if it exists.
    pub fn find(default_ini: Option<&Path>) -> Option<Sources> {
        let found = if let Some(ini) = std::env::var_os("FEFW_INI") {
            Sources::from_ini(Path::new(&ini)).ok()
        } else if let Some(romfs) = std::env::var_os("FEFW_ROMFS") {
            Some(Sources {
                romfs: PathBuf::from(romfs),
                mods: None,
            })
        } else {
            default_ini
                .filter(|p| p.is_file())
                .and_then(|p| Sources::from_ini(p).ok())
        };
        found.filter(|s| s.romfs.join("GameData").is_dir())
    }
}

fn resolve(base: &Path, value: &str) -> PathBuf {
    let p = PathBuf::from(value);
    if p.is_absolute() || value.starts_with('/') || value.starts_with('\\') {
        p
    } else {
        base.join(p)
    }
}

/// `%APPDATA%\fefw-save-editor`.
pub fn default_cache_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("fefw-save-editor"))
}
