//! Settings file, command-line arguments and save-folder discovery.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::stats::{Budget, PER_LEVEL_DEFAULT, PER_LEVEL_MAX, PER_LEVEL_MIN};

pub const DEFAULT_INI: &str = r"S:\Recomps\Fire Emblem Fortune's Weave\fefw.ini";
/// Title id folder the Eden emulator keeps this game's saves under.
const EDEN_TITLE: &str = "04007EF01F8AE000";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub last_dir: Option<PathBuf>,
    pub theme: Theme,
    pub accent: Option<String>,
    /// A `fefw.ini` the user picked (recomp folder), used when no `--ini` is given.
    pub ini: Option<PathBuf>,
    /// Limit each unit's stat points to level x `points_per_level`.
    pub stat_budget: bool,
    /// A value that is not a number loads as the default.
    #[serde(deserialize_with = "per_level_or_default")]
    pub points_per_level: u16,
}

fn per_level_or_default<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_u64()
        .map_or(PER_LEVEL_DEFAULT, |n| n.min(u64::from(u16::MAX)) as u16))
}

impl Default for Config {
    fn default() -> Config {
        Config {
            last_dir: None,
            theme: Theme::default(),
            accent: None,
            ini: None,
            stat_budget: false,
            points_per_level: PER_LEVEL_DEFAULT,
        }
    }
}

impl Config {
    pub fn budget(&self) -> Budget {
        Budget {
            on: self.stat_budget,
            per_level: self.points_per_level.clamp(PER_LEVEL_MIN, PER_LEVEL_MAX),
        }
    }

    /// Reads `settings.json` in `dir`; a missing or bad file gives the defaults.
    pub fn load(dir: &Path) -> Config {
        std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Writes `settings.json` in `dir` (to a `.tmp` first, then renamed over it).
    pub fn store(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("settings.json.tmp");
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, dir.join("settings.json"))
    }
}

/// The app's own folder, `%APPDATA%\fefw-save-editor`.
pub fn app_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("fefw-save-editor"))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Args {
    pub dir: Option<PathBuf>,
    pub ini: Option<PathBuf>,
}

const USAGE: &str = "usage: fefw-save-editor [--dir <save folder>] [--ini <fefw.ini>]";

impl Args {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Args, String> {
        let mut out = Args::default();
        let mut it = args;
        while let Some(a) = it.next() {
            let slot = match a.as_str() {
                "--dir" => &mut out.dir,
                "--ini" => &mut out.ini,
                _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
            };
            match it.next() {
                Some(v) => *slot = Some(PathBuf::from(v)),
                None => return Err(format!("`{a}` needs a value\n{USAGE}")),
            }
        }
        Ok(out)
    }
}

fn is_slot_name(n: &str) -> bool {
    n == "Auto"
        || ["Route_", "Chapter_", "Part_", "Manual"]
            .iter()
            .any(|p| n.starts_with(p))
}

/// Every `recomp/save/account/*/000` that holds at least one slot file, sorted.
pub fn save_dirs_under(recomp: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(recomp.join("save").join("account")) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("000"))
        .filter(|d| {
            std::fs::read_dir(d).is_ok_and(|rd| {
                rd.filter_map(|e| e.ok()).any(|e| {
                    e.path().is_file()
                        && e.file_name().to_str().is_some_and(|n| {
                            is_slot_name(n) && !n.contains(".bak") && !n.ends_with(".tmp")
                        })
                })
            })
        })
        .collect();
    out.sort();
    out
}

/// Where the Eden emulator keeps NAND saves (the places the reference editor checks).
pub fn eden_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(a) = std::env::var_os("APPDATA") {
        let a = PathBuf::from(a);
        for n in ["eden", "Eden"] {
            roots.push(a.join(n).join("nand").join("user").join("save"));
        }
    }
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let h = PathBuf::from(h);
        roots.push(h.join(".local/share/eden/nand/user/save"));
        roots.push(h.join("AppData/Roaming/eden/nand/user/save"));
    }
    roots.retain(|r| r.is_dir());
    roots.dedup();
    roots
}

/// Save folders (with an `Auto` slot) under the title-id folder inside an Eden save root,
/// newest `Auto` first.
pub fn eden_save_dirs(roots: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, found: &mut Vec<(std::time::SystemTime, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(EDEN_TITLE))
            {
                for c in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                    let auto = c.path().join("Auto");
                    if let Ok(m) = std::fs::metadata(&auto).and_then(|m| m.modified()) {
                        found.push((m, c.path()));
                    }
                }
            } else if depth < 6 {
                walk(&p, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    for r in roots {
        walk(r, 0, &mut found);
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// `args.dir`, then `cfg.last_dir` if it still exists, then the first save folder found under
/// any of the `candidates` (recomp folders), else `None` (the UI shows a folder picker).
pub fn find_save_dir(args: &Args, cfg: &Config, candidates: &[PathBuf]) -> Option<PathBuf> {
    if let Some(d) = &args.dir {
        return Some(d.clone());
    }
    if let Some(d) = cfg.last_dir.as_ref().filter(|d| d.is_dir()) {
        return Some(d.clone());
    }
    candidates
        .iter()
        .find_map(|c| save_dirs_under(c).into_iter().next())
}

/// Recomp folders to look in: the folders of `--ini`, of `FEFW_INI` and of the default ini.
pub fn recomp_candidates(args: &Args) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let env = std::env::var_os("FEFW_INI").map(PathBuf::from);
    for ini in [args.ini.clone(), env, Some(PathBuf::from(DEFAULT_INI))]
        .into_iter()
        .flatten()
    {
        if let Some(p) = ini.parent() {
            out.push(p.to_path_buf());
        }
    }
    out
}
