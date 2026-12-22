//! The front door: name lookups that never fail.
use crate::cache;
use crate::sources::Sources;
use crate::supports::SupportNames;
use crate::tables::{BuildReport, Entry, ItemInfo, Label, NameTables, resolve};
use crate::{base, mods};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub enum Origin {
    Cache,
    Built,
    /// No usable dump; the text says why (for the app's banner).
    IdsOnly(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Unit,
    Class,
    Item,
    Skill,
    Flag,
}

#[derive(Debug, Clone)]
pub struct Names {
    pub tables: Option<NameTables>,
    pub origin: Origin,
}

impl Names {
    pub fn ids_only(reason: &str) -> Names {
        Names {
            tables: None,
            origin: Origin::IdsOnly(reason.to_string()),
        }
    }

    /// Builds the tables from the dump (base tables, then every data mod's patches).
    pub fn build(src: &Sources) -> NameTables {
        let mut raw = base::read_base(&src.romfs);
        if let Some(m) = &src.mods {
            mods::apply_all(&mut raw, m);
        }
        resolve(raw)
    }

    /// Cache if it matches the inputs, else a fresh build (stored when there is a cache folder).
    /// Never fails: without a usable dump the result is ids-only.
    pub fn load_or_build(src: Option<&Sources>, cache_dir: Option<&Path>) -> Names {
        Names::prepare(src, cache_dir, true)
    }

    /// Like `load_or_build` but skips reading the cache.
    pub fn rebuild(src: &Sources, cache_dir: Option<&Path>) -> Names {
        Names::prepare(Some(src), cache_dir, false)
    }

    fn prepare(src: Option<&Sources>, cache_dir: Option<&Path>, read_cache: bool) -> Names {
        let Some(src) = src else {
            return Names::ids_only("no dump found");
        };
        if !src.romfs.join("GameData").is_dir() {
            return Names::ids_only("the romfs folder has no GameData folder");
        }
        let key = cache::input_key(src).ok();
        if read_cache
            && let (Some(dir), Some(key)) = (cache_dir, key)
            && let Some(tables) = cache::load(dir, key)
        {
            return Names {
                tables: Some(tables),
                origin: Origin::Cache,
            };
        }
        let mut tables = Names::build(src);
        if let (Some(dir), Some(key)) = (cache_dir, key)
            && let Err(e) = cache::store(dir, key, &tables)
        {
            tables
                .report
                .warnings
                .push(format!("cache not written: {e}"));
        }
        Names {
            tables: Some(tables),
            origin: Origin::Built,
        }
    }

    fn map(&self, cat: Category) -> Option<&HashMap<u32, Entry>> {
        let t = self.tables.as_ref()?;
        Some(match cat {
            Category::Unit => &t.units,
            Category::Class => &t.classes,
            Category::Item => &t.items,
            Category::Skill => &t.skills,
            Category::Flag => &t.flags,
        })
    }

    pub fn label(&self, cat: Category, id: u32) -> Label {
        Label::from_entry(id, self.map(cat).and_then(|m| m.get(&id)))
    }

    pub fn unit(&self, id: u32) -> Label {
        self.label(Category::Unit, id)
    }
    pub fn class(&self, id: u32) -> Label {
        self.label(Category::Class, id)
    }
    pub fn item(&self, id: u32) -> Label {
        self.label(Category::Item, id)
    }
    pub fn skill(&self, id: u32) -> Label {
        self.label(Category::Skill, id)
    }
    pub fn flag(&self, id: u32) -> Label {
        self.label(Category::Flag, id)
    }

    /// Every entry of a category, sorted by label text (then id), for pickers.
    pub fn all(&self, cat: Category) -> Vec<(u32, Label)> {
        let Some(m) = self.map(cat) else {
            return Vec::new();
        };
        let mut v: Vec<(u32, Label)> = m
            .iter()
            .map(|(&id, e)| (id, Label::from_entry(id, Some(e))))
            .collect();
        v.sort_by(|a, b| a.1.text.cmp(&b.1.text).then(a.0.cmp(&b.0)));
        v
    }

    pub fn item_info(&self, id: u32) -> Option<&ItemInfo> {
        self.tables.as_ref()?.item_info.get(&id)
    }

    pub fn supports(&self) -> &SupportNames {
        static EMPTY: OnceLock<SupportNames> = OnceLock::new();
        match &self.tables {
            Some(t) => &t.supports,
            None => EMPTY.get_or_init(SupportNames::default),
        }
    }

    /// Entries over all categories.
    pub fn count(&self) -> usize {
        [
            Category::Unit,
            Category::Class,
            Category::Item,
            Category::Skill,
            Category::Flag,
        ]
        .into_iter()
        .filter_map(|c| self.map(c))
        .map(HashMap::len)
        .sum()
    }

    pub fn report(&self) -> Option<&BuildReport> {
        self.tables.as_ref().map(|t| &t.report)
    }
}
