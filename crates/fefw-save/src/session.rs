//! A save folder opened for editing: every slot in memory, verified edits with one undo
//! history across slots, and saves that back up first and never overwrite a slot the game
//! wrote after we loaded it unless asked to.
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::backup;
use crate::blocks::Payload;
use crate::container::SlotFile;
use crate::convoy::{self, Convoy};
use crate::error::{Result, SaveError};
use crate::flags;
use crate::player::{self, Settings, Wallet};
use crate::supports::{self, LEVEL_POINTS};
use crate::tree::Tree;
use crate::units::{self, Unit, UnitEdit};

/// Highest level the game allows.
pub const LEVEL_MAX: u8 = 99;
/// Highest stat gain the editor writes (the reference's limit; records with 300+ don't parse).
pub const STAT_MAX: i16 = 255;
/// Highest max HP the editor writes (the reference treats larger values as no unit).
pub const HP_MAX: u32 = 999;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotKind {
    Auto,
    Route { lord: String },
    Chapter { lord: String, part: u8, chapter: u8 },
    Part { lord: String, part: u8 },
    Manual(u8),
    Other,
}

impl SlotKind {
    /// Kind of a slot from its file name (`Auto`, `Route_Ism`, `Chapter_Kai_1_9`,
    /// `Part_Kai_2`, `Manual1`).
    pub fn parse(name: &str) -> SlotKind {
        let parts: Vec<&str> = name.split('_').collect();
        let num = |s: &str| s.parse::<u8>().ok();
        let kind = match parts.as_slice() {
            ["Auto"] => Some(SlotKind::Auto),
            ["Route", lord] => Some(SlotKind::Route {
                lord: (*lord).to_string(),
            }),
            ["Chapter", lord, part, chapter] => {
                num(part)
                    .zip(num(chapter))
                    .map(|(part, chapter)| SlotKind::Chapter {
                        lord: (*lord).to_string(),
                        part,
                        chapter,
                    })
            }
            ["Part", lord, part] => num(part).map(|part| SlotKind::Part {
                lord: (*lord).to_string(),
                part,
            }),
            [one] => one
                .strip_prefix("Manual")
                .and_then(num)
                .map(SlotKind::Manual),
            _ => None,
        };
        kind.unwrap_or(SlotKind::Other)
    }
}

/// Size and modification time of a slot file when we last read or wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskStamp {
    pub len: u64,
    pub modified: SystemTime,
}

impl DiskStamp {
    fn of(path: &Path) -> Result<DiskStamp> {
        let m = std::fs::metadata(path)?;
        Ok(DiskStamp {
            len: m.len(),
            modified: m.modified()?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub name: String,
    pub path: PathBuf,
    pub kind: SlotKind,
    /// The file as last read from or written to disk.
    pub file: SlotFile,
    /// The payload with the edits made since.
    pub payload: Payload,
    pub disk: DiskStamp,
    pub dirty: bool,
}

impl Slot {
    fn load(dir: &Path, name: &str) -> Result<Slot> {
        let path = dir.join(name);
        // stamp first: a write by the game during our read then shows as a change
        let disk = DiskStamp::of(&path)?;
        let file = SlotFile::read(&std::fs::read(&path)?)?;
        let payload = Payload::parse(file.payload.clone())?;
        Tree::read(&payload.bytes)?;
        Ok(Slot {
            name: name.to_string(),
            kind: SlotKind::parse(name),
            path,
            file,
            payload,
            disk,
            dirty: false,
        })
    }

    fn set_payload(&mut self, p: Payload) {
        self.dirty = p.bytes != self.file.payload;
        self.payload = p;
    }
}

/// One check an edit declares about its result.
pub enum Check {
    /// A whole value (a list, say) read back must print the same as the requested one.
    Text {
        what: &'static str,
        read: TextReader,
        want: String,
    },
    UnitCount(usize),
    FlagCount {
        map: usize,
        count: usize,
    },
    Value {
        what: &'static str,
        read: Reader,
        want: i64,
    },
}

pub type Expect = Vec<Check>;

/// Reads one value back from an edited payload.
pub type TextReader = Box<dyn Fn(&Payload) -> Option<String>>;

pub type Reader = Box<dyn Fn(&Payload) -> Option<i64>>;

impl Check {
    fn verify(&self, p: &Payload) -> Result<()> {
        if let Check::Text { what, read, want } = self {
            let got = read(p);
            return if got.as_deref() == Some(want.as_str()) {
                Ok(())
            } else {
                Err(SaveError::Rejected(format!(
                    "edit check failed: {what} read back differently than requested"
                )))
            };
        }
        let (what, got, want) = match self {
            Check::Text { .. } => return Ok(()), // handled above
            Check::UnitCount(n) => (
                "unit count",
                units::list(p).ok().map(|u| u.len() as i64),
                *n as i64,
            ),
            Check::FlagCount { map, count } => (
                "flag count",
                flags::maps(p).get(*map).map(|m| m.flags.len() as i64),
                *count as i64,
            ),
            Check::Value { what, read, want } => (*what, read(p), *want),
        };
        if got == Some(want) {
            Ok(())
        } else {
            Err(SaveError::Rejected(format!(
                "edit check failed: {what} is {} instead of {want}",
                got.map_or("unreadable".to_string(), |g| g.to_string())
            )))
        }
    }
}

struct Step {
    slot: usize,
    payload: Payload,
    label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    /// Each slot written, with the name of the backup made of it.
    pub saved: Vec<(String, Option<String>)>,
}

pub struct Session {
    pub dir: PathBuf,
    slots: Vec<Slot>,
    /// Slot files that could not be read: (file name, message).
    pub errors: Vec<(String, String)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

fn is_slot_name(name: &str) -> bool {
    !(name == "Global" || name.contains(".bak") || name.ends_with(".tmp") || name.starts_with('.'))
}

fn rejected(msg: impl Into<String>) -> SaveError {
    SaveError::Rejected(msg.into())
}

impl Session {
    /// Loads every slot file in `dir`; files that fail to read go to `errors`.
    pub fn open(dir: &Path) -> Result<Session> {
        let mut names: Vec<String> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_slot_name(n))
            .collect();
        names.sort();
        let mut slots = Vec::new();
        let mut errors = Vec::new();
        for name in names {
            match Slot::load(dir, &name) {
                Ok(s) => slots.push(s),
                Err(e) => errors.push((name, e.to_string())),
            }
        }
        Ok(Session {
            dir: dir.to_path_buf(),
            slots,
            errors,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Runs an edit on one slot. The result must re-parse (block table and object tree) and
    /// pass every check the edit declares; only then it replaces the slot's payload and goes
    /// on the undo history. An edit that changes nothing is accepted and not recorded.
    pub fn edit(
        &mut self,
        slot: usize,
        label: &str,
        f: impl FnOnce(&Payload) -> Result<(Vec<u8>, Expect)>,
    ) -> Result<()> {
        let s = self
            .slots
            .get(slot)
            .ok_or_else(|| rejected("no such slot"))?;
        let (bytes, expect) = f(&s.payload)?;
        if bytes == s.payload.bytes {
            return Ok(());
        }
        let p = Payload::parse(bytes)?;
        Tree::read(&p.bytes)?;
        for c in &expect {
            c.verify(&p)?;
        }
        let s = &mut self.slots[slot];
        let old = std::mem::replace(&mut s.payload, p.clone());
        s.set_payload(p);
        self.undo.push(Step {
            slot,
            payload: old,
            label: label.to_string(),
        });
        self.redo.clear();
        Ok(())
    }

    fn step(&mut self, back: bool) -> Option<String> {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let st = from.pop()?;
        let s = self.slots.get_mut(st.slot)?;
        let cur = std::mem::replace(&mut s.payload, st.payload.clone());
        s.set_payload(st.payload);
        to.push(Step {
            slot: st.slot,
            payload: cur,
            label: st.label.clone(),
        });
        Some(st.label)
    }

    /// Undoes the last edit (in any slot); returns its label.
    pub fn undo(&mut self) -> Option<String> {
        self.step(true)
    }

    /// Redoes the last undone edit; returns its label.
    pub fn redo(&mut self) -> Option<String> {
        self.step(false)
    }

    fn stamp_changed(&self, i: usize) -> bool {
        let s = &self.slots[i];
        DiskStamp::of(&s.path).map_or(true, |d| d != s.disk)
    }

    /// Slots whose file changed on disk (or vanished) since we read or wrote it.
    pub fn changed_on_disk(&self) -> Vec<usize> {
        (0..self.slots.len())
            .filter(|&i| self.stamp_changed(i))
            .collect()
    }

    /// Re-reads every slot without edits whose file changed on disk; returns their indices.
    /// Their undo history is dropped. If any of them fails to read, nothing is reloaded.
    pub fn reload_unedited(&mut self) -> Result<Vec<usize>> {
        let todo: Vec<usize> = self
            .changed_on_disk()
            .into_iter()
            .filter(|&i| !self.slots[i].dirty)
            .collect();
        let fresh = todo
            .iter()
            .map(|&i| Slot::load(&self.dir, &self.slots[i].name))
            .collect::<Result<Vec<_>>>()?;
        for (&i, s) in todo.iter().zip(fresh) {
            self.slots[i] = s;
        }
        self.undo.retain(|st| !todo.contains(&st.slot));
        self.redo.retain(|st| !todo.contains(&st.slot));
        Ok(todo)
    }

    /// Re-reads one slot from disk, dropping its edits and its undo/redo steps. Other slots and
    /// their history stay as they are. If the file fails to read, nothing changes.
    pub fn reload_slot(&mut self, slot: usize) -> Result<()> {
        let name = self
            .slots
            .get(slot)
            .ok_or_else(|| rejected("no such slot"))?
            .name
            .clone();
        let fresh = Slot::load(&self.dir, &name)?;
        self.slots[slot] = fresh;
        self.undo.retain(|st| st.slot != slot);
        self.redo.retain(|st| st.slot != slot);
        Ok(())
    }

    /// Writes every slot with edits. A slot whose file changed on disk since we loaded it is
    /// refused (nothing is written) unless `overwrite_newer`. Each file is rebuilt, verified
    /// by reading it back, backed up, written to `<name>.tmp` and renamed over the slot.
    pub fn save(&mut self, overwrite_newer: bool) -> Result<SaveReport> {
        let dirty: Vec<usize> = (0..self.slots.len())
            .filter(|&i| self.slots[i].dirty)
            .collect();
        let newer: Vec<&str> = dirty
            .iter()
            .filter(|&&i| self.stamp_changed(i))
            .map(|&i| self.slots[i].name.as_str())
            .collect();
        if !newer.is_empty() && !overwrite_newer {
            return Err(rejected(format!(
                "changed on disk since it was loaded: {}",
                newer.join(", ")
            )));
        }
        let mut built = Vec::new();
        for &i in &dirty {
            let s = &self.slots[i];
            let file = SlotFile {
                header: s.file.header,
                payload: s.payload.bytes.clone(),
            };
            let bytes = file.to_bytes()?;
            let back = SlotFile::read(&bytes)?;
            let p = Payload::parse(back.payload.clone())?;
            Tree::read(&p.bytes)?;
            // the file must hold exactly the edited payload (plus recomputed embedded hashes)
            if back.payload != file.hashed_payload() {
                return Err(SaveError::Corrupt(format!(
                    "{}: the written file reads back differently",
                    s.name
                )));
            }
            built.push((i, bytes, back, p));
        }
        let mut saved: Vec<(String, Option<String>)> = Vec::new();
        for (i, bytes, back, p) in built {
            let name = self.slots[i].name.clone();
            let partial = |saved: &[(String, Option<String>)], e: SaveError| {
                let written = saved.iter().map(|(n, _)| n.clone()).collect();
                SaveError::Partial {
                    written,
                    source: Box::new(e),
                }
            };
            let bak = match backup::make(&self.dir, &name) {
                Ok(b) => b,
                Err(e) => return Err(partial(&saved, e)),
            };
            if let Err(e) = write_atomic(&self.dir, &name, &bytes) {
                return Err(partial(&saved, e));
            }
            // the file is on disk: record that first, so a failing stamp can't leave this
            // slot looking dirty
            let s = &mut self.slots[i];
            s.file = back;
            s.set_payload(p);
            saved.push((name, bak));
            match DiskStamp::of(&s.path) {
                Ok(d) => s.disk = d,
                Err(e) => return Err(partial(&saved, e)),
            }
        }
        Ok(SaveReport { saved })
    }

    // ---- edit helpers: each validates its input and declares its own checks ----

    fn unit_count(p: &Payload) -> Result<Check> {
        Ok(Check::UnitCount(units::list(p)?.len()))
    }

    pub fn edit_wallet(&mut self, slot: usize, w: Wallet) -> Result<()> {
        self.edit(slot, "Change wallet", |p| {
            let mut q = p.clone();
            player::set_wallet(&mut q, w)?;
            let read = |f: fn(&Wallet) -> u32| -> Reader {
                Box::new(move |p| player::wallet(p).map(|w| i64::from(f(&w))))
            };
            let expect = vec![
                Self::unit_count(p)?,
                Check::Value {
                    what: "gold",
                    read: read(|w| w.gold),
                    want: i64::from(w.gold),
                },
                Check::Value {
                    what: "renown",
                    read: read(|w| w.renown),
                    want: i64::from(w.renown),
                },
                Check::Value {
                    what: "karma shards",
                    read: read(|w| w.karma),
                    want: i64::from(w.karma),
                },
            ];
            Ok((q.bytes, expect))
        })
    }

    pub fn edit_settings(&mut self, slot: usize, st: Settings) -> Result<()> {
        self.edit(slot, "Change difficulty and mode", |p| {
            let mut q = p.clone();
            player::set_settings(&mut q, st)?;
            let copies = player::settings_offsets(p)?.len();
            let want = vec![(st.mode, st.difficulty); copies];
            let expect = vec![
                Self::unit_count(p)?,
                Check::Text {
                    what: "mode and difficulty in every copy",
                    read: Box::new(|p| {
                        let offs = player::settings_offsets(p).ok()?;
                        let v: Option<Vec<(u8, u8)>> = offs
                            .iter()
                            .map(|&o| Some((*p.bytes.get(o)?, *p.bytes.get(o + 1)?)))
                            .collect();
                        Some(format!("{:?}", v?))
                    }),
                    want: format!("{want:?}"),
                },
                Check::Value {
                    what: "mode",
                    read: Box::new(|p| player::settings(p).map(|s| i64::from(s.mode))),
                    want: i64::from(st.mode),
                },
                Check::Value {
                    what: "difficulty",
                    read: Box::new(|p| player::settings(p).map(|s| i64::from(s.difficulty))),
                    want: i64::from(st.difficulty),
                },
            ];
            Ok((q.bytes, expect))
        })
    }

    /// Edits the unit starting at `unit_start`, after checking the value's range.
    pub fn edit_unit(&mut self, slot: usize, unit_start: usize, edit: UnitEdit) -> Result<()> {
        self.edit(slot, "Edit unit", |p| {
            let all = units::list(p)?;
            let u = all
                .iter()
                .find(|u| u.start == unit_start)
                .ok_or_else(|| rejected("no unit at that position"))?;
            validate_unit_edit(u, &edit)?;
            let field = |f: fn(&Unit) -> Option<i64>| -> Reader {
                Box::new(move |p| {
                    units::list(p)
                        .ok()?
                        .iter()
                        .find(|u| u.start == unit_start)
                        .and_then(f)
                })
            };
            let check = match &edit {
                UnitEdit::Level(v) => Check::Value {
                    what: "level",
                    read: field(|u| Some(i64::from(u.level))),
                    want: i64::from(*v),
                },
                UnitEdit::Exp(v) => Check::Value {
                    what: "EXP",
                    read: field(|u| Some(i64::from(u.exp))),
                    want: i64::from(*v),
                },
                UnitEdit::Stat(i, v) => {
                    let i = *i;
                    Check::Value {
                        what: "stat",
                        read: Box::new(move |p| {
                            let all = units::list(p).ok()?;
                            let u = all.iter().find(|u| u.start == unit_start)?;
                            u.stats.get(i).map(|&s| i64::from(s))
                        }),
                        want: i64::from(*v),
                    }
                }
                UnitEdit::Class(v) => Check::Value {
                    what: "class",
                    read: field(|u| Some(i64::from(u.class))),
                    want: i64::from(*v),
                },
                UnitEdit::Classes(cl) => Check::Text {
                    what: "class list",
                    read: Box::new(move |p| {
                        let all = units::list(p).ok()?;
                        let u = all.iter().find(|u| u.start == unit_start)?;
                        Some(format!("{:?}", u.classes))
                    }),
                    want: format!("{cl:?}"),
                },
                UnitEdit::Items(items) => Check::Text {
                    what: "item list",
                    read: Box::new(move |p| {
                        let all = units::list(p).ok()?;
                        let u = all.iter().find(|u| u.start == unit_start)?;
                        Some(format!("{:?}", u.items))
                    }),
                    want: format!("{items:?}"),
                },
                UnitEdit::SkillList(i, ids) => {
                    let i = *i;
                    Check::Text {
                        what: "skill list",
                        read: Box::new(move |p| {
                            let all = units::list(p).ok()?;
                            let u = all.iter().find(|u| u.start == unit_start)?;
                            u.skill_lists.get(i).map(|l| format!("{l:?}"))
                        }),
                        want: format!("{ids:?}"),
                    }
                }
            };
            let bytes = units::apply(p, unit_start, edit)?;
            Ok((bytes, vec![Check::UnitCount(all.len()), check]))
        })
    }

    /// Replaces the whole convoy slot list (same length as read).
    pub fn edit_convoy(&mut self, slot: usize, c: &Convoy) -> Result<()> {
        self.edit(slot, "Edit convoy", |p| {
            let bytes = convoy::write(p, c)?;
            let expect = vec![
                Self::unit_count(p)?,
                Check::Text {
                    what: "convoy slots (quantity, item and forge data)",
                    read: Box::new(|p| Some(format!("{:?}", convoy::read(p).ok()??.slots))),
                    want: format!("{:?}", c.slots),
                },
            ];
            Ok((bytes, expect))
        })
    }

    pub fn edit_flag(&mut self, slot: usize, map: usize, hash: u32, value: i32) -> Result<()> {
        self.edit(slot, "Change flag", |p| {
            let count = flags::maps(p)
                .get(map)
                .map(|m| m.flags.len())
                .ok_or_else(|| rejected("no such flag map"))?;
            let bytes = flags::set(p, map, hash, value)?;
            let expect = vec![
                Self::unit_count(p)?,
                Check::FlagCount { map, count },
                Check::Value {
                    what: "flag value",
                    read: Box::new(move |p| {
                        let m = flags::maps(p);
                        let f = m.get(map)?.flags.iter().find(|f| f.hash == hash)?;
                        Some(i64::from(f.value))
                    }),
                    want: i64::from(value),
                },
            ];
            Ok((bytes, expect))
        })
    }

    /// Sets the points of the support row of `pair`, which the caller read at `offset`
    /// (0 to the top level's requirement). The table is found again inside the edit; if the
    /// pair is no longer at `offset` (the payload moved since) the edit is refused.
    pub fn edit_support(
        &mut self,
        slot: usize,
        offset: usize,
        pair: u32,
        known_pairs: &HashSet<u32>,
        points: u32,
    ) -> Result<()> {
        let max = LEVEL_POINTS[LEVEL_POINTS.len() - 1];
        if points > max {
            return Err(rejected(format!("support points must be from 0 to {max}")));
        }
        self.edit(slot, "Change support points", |p| {
            let rows = supports::find_table(p, known_pairs)
                .ok_or_else(|| rejected("no support table found"))?;
            let row = rows
                .iter()
                .find(|r| r.pair == pair)
                .ok_or_else(|| rejected("no support row for that pair"))?;
            if row.offset != offset {
                return Err(rejected("the support row moved since it was read"));
            }
            let mut q = p.clone();
            supports::set_points(&mut q, row.offset, points)?;
            let others: Vec<(u32, u32, u32)> = rows
                .iter()
                .filter(|r| r.pair != pair)
                .map(|r| (r.pair, r.points, r.extra))
                .collect();
            let known = known_pairs.clone();
            let expect = vec![
                Self::unit_count(p)?,
                Check::Value {
                    what: "support points",
                    read: Box::new({
                        let known = known.clone();
                        move |p| {
                            let t = supports::find_table(p, &known)?;
                            t.iter().find(|r| r.pair == pair).map(|r| i64::from(r.points))
                        }
                    }),
                    want: i64::from(points),
                },
                Check::Value {
                    what: "other support rows unchanged",
                    read: Box::new(move |p| {
                        let t = supports::find_table(p, &known)?;
                        let now: Vec<(u32, u32, u32)> = t
                            .iter()
                            .filter(|r| r.pair != pair)
                            .map(|r| (r.pair, r.points, r.extra))
                            .collect();
                        Some(i64::from(now == others))
                    }),
                    want: 1,
                },
            ];
            Ok((q.bytes, expect))
        })
    }
}

/// Range checks for a unit edit, so nothing the game can't hold is written.
fn validate_unit_edit(u: &Unit, edit: &UnitEdit) -> Result<()> {
    match edit {
        UnitEdit::Level(v) if !(1..=LEVEL_MAX).contains(v) => {
            Err(rejected(format!("level must be from 1 to {LEVEL_MAX}")))
        }
        UnitEdit::Exp(v) => {
            let lo = units::raw_exp(u.level, 0);
            if (lo..=lo + 99).contains(v) {
                Ok(())
            } else {
                Err(rejected("EXP within the level must be from 0 to 99"))
            }
        }
        UnitEdit::Stat(i, v) => {
            let old = *u.stats.get(*i).ok_or_else(|| rejected("no such stat"))?;
            if !(0..=STAT_MAX).contains(v) {
                return Err(rejected(format!("stat gains must be from 0 to {STAT_MAX}")));
            }
            if *i == 0 {
                let hp = i64::from(u.max_hp) + i64::from(*v) - i64::from(old);
                if !(1..=i64::from(HP_MAX)).contains(&hp) {
                    return Err(rejected(format!("max HP must be from 1 to {HP_MAX}")));
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Writes `dir/<name>.tmp`, flushes it to disk and renames it over `dir/<name>`.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, dir.join(name))
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(res?)
}
