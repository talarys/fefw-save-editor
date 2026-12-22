//! The app's state: the open session, the names, and the save flow.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fefw_data::{Names, Origin, Sources};
use fefw_save::error::{Result as SaveResult, SaveError};
use fefw_save::session::{SaveReport, Session};
use fefw_save::units;

use super::messages::user_message;
use super::stats::Budget;

pub struct Loaded {
    pub session: Session,
    pub names: Names,
}

/// Opens the folder and builds the names (blocking; the UI runs it on a background thread).
pub fn load(dir: &Path, src: Option<Sources>, cache: Option<PathBuf>) -> Result<Loaded, String> {
    let session = Session::open(dir).map_err(|e| user_message(&e))?;
    let names = Names::load_or_build(src.as_ref(), cache.as_deref());
    Ok(Loaded { session, names })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    IdsOnly(String),
    LoadErrors(Vec<(String, String)>),
    ChangedOnDisk(Vec<String>),
}

#[derive(Debug)]
pub enum SaveOutcome {
    Saved(SaveReport),
    NothingToSave,
    ChangedOnDisk(Vec<String>),
    GameRunning,
    Failed(String),
}

pub struct AppState {
    pub session: Session,
    pub names: Names,
    pub slot: usize,
    pub status: String,
    pub banner: Option<Banner>,
    /// Stat budget setting (the shell copies it from the config).
    pub budget: Budget,
    /// Per slot: each unit's nine stats as of the last load or save of that slot.
    stat_baseline: Vec<BTreeMap<u32, [i16; 9]>>,
}

fn base_banner(session: &Session, names: &Names) -> Option<Banner> {
    if !session.errors.is_empty() {
        return Some(Banner::LoadErrors(session.errors.clone()));
    }
    match &names.origin {
        Origin::IdsOnly(why) => Some(Banner::IdsOnly(why.clone())),
        _ => None,
    }
}

impl AppState {
    pub fn new(l: Loaded) -> AppState {
        let slot = l
            .session
            .slots()
            .iter()
            .position(|s| s.name == "Auto")
            .unwrap_or(0);
        let mut st = AppState {
            banner: base_banner(&l.session, &l.names),
            session: l.session,
            names: l.names,
            slot,
            status: String::new(),
            budget: Budget::default(),
            stat_baseline: Vec::new(),
        };
        st.refresh_baselines();
        st
    }

    /// Re-captures the stat baseline of every slot that has no unsaved edits (an edited slot
    /// keeps the values it had when it was loaded or last saved).
    pub fn refresh_baselines(&mut self) {
        let n = self.session.slots().len();
        self.stat_baseline.resize_with(n, BTreeMap::new);
        for (i, s) in self.session.slots().iter().enumerate() {
            if s.dirty {
                continue;
            }
            let mut m = BTreeMap::new();
            for u in units::list(&s.payload).unwrap_or_default() {
                m.entry(u.person).or_insert(u.stats);
            }
            self.stat_baseline[i] = m;
        }
    }

    /// The unit's nine stats as of the last load or save of its slot.
    pub fn baseline_stats(&self, slot: usize, person: u32) -> Option<[i16; 9]> {
        self.stat_baseline.get(slot)?.get(&person).copied()
    }

    pub fn undo(&mut self) -> Option<String> {
        let l = self.session.undo()?;
        self.status = format!("Undid {l}");
        Some(l)
    }

    pub fn redo(&mut self) -> Option<String> {
        let l = self.session.redo()?;
        self.status = format!("Redid {l}");
        Some(l)
    }

    /// Number of slots with unsaved edits.
    pub fn dirty_count(&self) -> usize {
        self.session.slots().iter().filter(|s| s.dirty).count()
    }

    fn dirty_changed_names(&self) -> Vec<String> {
        let slots = self.session.slots();
        self.session
            .changed_on_disk()
            .into_iter()
            .filter(|&i| slots[i].dirty)
            .map(|i| slots[i].name.clone())
            .collect()
    }

    pub fn save(&mut self, overwrite_newer: bool) -> SaveOutcome {
        let dirty: Vec<String> = self
            .session
            .slots()
            .iter()
            .filter(|s| s.dirty)
            .map(|s| s.name.clone())
            .collect();
        if dirty.is_empty() {
            return SaveOutcome::NothingToSave;
        }
        if !overwrite_newer {
            let changed = self.dirty_changed_names();
            if !changed.is_empty() {
                return SaveOutcome::ChangedOnDisk(changed);
            }
        }
        match self.session.save(overwrite_newer) {
            Ok(r) => {
                self.status = format!("Saved {} slot(s)", r.saved.len());
                self.refresh_baselines();
                if matches!(self.banner, Some(Banner::ChangedOnDisk(_))) {
                    self.banner = base_banner(&self.session, &self.names);
                }
                SaveOutcome::Saved(r)
            }
            Err(SaveError::Rejected(m)) if m.starts_with("changed on disk") => {
                SaveOutcome::ChangedOnDisk(self.dirty_changed_names())
            }
            Err(SaveError::Partial { written, source }) => {
                let rest: Vec<&str> = dirty
                    .iter()
                    .map(String::as_str)
                    .filter(|n| !written.iter().any(|w| w == n))
                    .collect();
                SaveOutcome::Failed(format!(
                    "Written: {}. Not written: {}. {}",
                    if written.is_empty() {
                        "nothing".to_string()
                    } else {
                        written.join(", ")
                    },
                    rest.join(", "),
                    user_message(&source)
                ))
            }
            Err(e) => SaveOutcome::Failed(user_message(&e)),
        }
    }

    /// Window focus: re-reads unedited slots that changed on disk; returns the edited slots
    /// that changed (for the warning banner).
    pub fn on_focus(&mut self) -> Vec<String> {
        if let Err(e) = self.session.reload_unedited() {
            self.status = user_message(&e);
        }
        self.refresh_baselines();
        let changed = self.dirty_changed_names();
        if !changed.is_empty() {
            self.banner = Some(Banner::ChangedOnDisk(changed.clone()));
        }
        changed
    }

    /// Re-opens the folder, dropping every edit (the caller asks first when `dirty_count() > 0`).
    pub fn reload_all(&mut self, dir: &Path) -> Result<(), String> {
        let session = Session::open(dir).map_err(|e| user_message(&e))?;
        let name = self.session.slots().get(self.slot).map(|s| s.name.clone());
        self.session = session;
        self.stat_baseline.clear();
        self.refresh_baselines();
        self.slot = name
            .and_then(|n| self.session.slots().iter().position(|s| s.name == n))
            .unwrap_or(0);
        self.banner = base_banner(&self.session, &self.names);
        self.status = "Reloaded".into();
        Ok(())
    }

    /// Re-reads only the edited slots that changed on disk, dropping their edits; edits in
    /// other slots and their undo history stay. Returns the names reloaded.
    pub fn reload_changed(&mut self) -> Result<Vec<String>, String> {
        let todo: Vec<usize> = {
            let slots = self.session.slots();
            self.session
                .changed_on_disk()
                .into_iter()
                .filter(|&i| slots[i].dirty)
                .collect()
        };
        let mut names = Vec::new();
        for i in todo {
            names.push(self.session.slots()[i].name.clone());
            self.session.reload_slot(i).map_err(|e| user_message(&e))?;
        }
        self.refresh_baselines();
        if matches!(self.banner, Some(Banner::ChangedOnDisk(_))) {
            self.banner = base_banner(&self.session, &self.names);
        }
        self.status = format!("Reloaded {}", names.join(", "));
        Ok(names)
    }

    /// Replaces the names (after a rebuild) and recomputes the ids-only banner.
    pub fn set_names(&mut self, names: Names) {
        self.names = names;
        if !matches!(self.banner, Some(Banner::ChangedOnDisk(_))) {
            self.banner = base_banner(&self.session, &self.names);
        }
    }

    /// Shows the outcome of an edit: the status line on success, the message on failure.
    pub fn apply(&mut self, r: SaveResult<()>, what: &str) -> Result<(), String> {
        match r {
            Ok(()) => {
                self.status = what.to_string();
                Ok(())
            }
            Err(e) => Err(user_message(&e)),
        }
    }
}

pub fn save_flow(
    st: &mut AppState,
    game_running: bool,
    confirmed_running: bool,
    overwrite_newer: bool,
) -> SaveOutcome {
    if game_running && !confirmed_running && st.dirty_count() > 0 {
        return SaveOutcome::GameRunning;
    }
    st.save(overwrite_newer)
}

/// True while `fefw.exe` is running (Windows only; elsewhere always false).
pub fn game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq fefw.exe", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("fefw.exe"))
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
