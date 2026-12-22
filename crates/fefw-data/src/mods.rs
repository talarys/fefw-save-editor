//! Applies data mods' JSON patches (`<mods>/*/romfs/GameData/Classes/*.json`) to a `RawData`.
//!
//! The files are data only: nothing in them is executed. Unknown or malformed parts are skipped
//! with a warning so every other patch in the file still applies.
use crate::error::{DataError, Result};
use crate::raw::{Kind, RawData, RawRow, Value};
use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};

/// Every `<mods>/*/romfs/GameData/Classes/*.json`, sorted by full path.
pub fn find_patch_files(mods: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(mods) else {
        return out;
    };
    for dir in dirs.flatten() {
        let classes = dir.path().join("romfs").join("GameData").join("Classes");
        let Ok(files) = std::fs::read_dir(&classes) else {
            continue;
        };
        for f in files.flatten() {
            let p = f.path();
            if p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Runs `apply_file` on every patch file; failures become warnings.
pub fn apply_all(raw: &mut RawData, mods: &Path) {
    let files = find_patch_files(mods);
    raw.report.mod_files = files.len();
    for f in files {
        if let Err(e) = apply_file(raw, &f) {
            raw.report.warnings.push(format!("{}: {e}", f.display()));
        }
    }
}

fn warn(raw: &mut RawData, file: &Path, what: &str, reason: &str) {
    raw.report
        .warnings
        .push(format!("{}: skipped {what} ({reason})", file.display()));
}

/// Parses one patch file and applies it. `Err` only when it is not JSON or not an object.
pub fn apply_file(raw: &mut RawData, path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).map_err(|source| DataError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    let json: Json = serde_json::from_str(text)
        .map_err(|e| DataError::malformed("patch file", &e.to_string()))?;
    let Json::Object(root) = json else {
        return Err(DataError::malformed("patch file", "not a JSON object"));
    };
    if let Some(Json::Object(tables)) = root.get("table_patches") {
        for (table, rows) in tables {
            apply_table(raw, path, table, rows);
        }
    }
    if let Some(Json::Object(stems)) = root.get("msbt_patches") {
        apply_msbt(raw, stems);
    }
    if let Some(Json::Array(skills)) = root.get("custom_skills") {
        for s in skills.iter().filter_map(Json::as_object) {
            apply_custom_skill(raw, s);
        }
    }
    if let Some(Json::Array(classes)) = root.get("classes") {
        for c in classes.iter().filter_map(Json::as_object) {
            let Some(key) = c.get("key").and_then(Json::as_str) else {
                continue;
            };
            let label = c.get("name_id").and_then(Json::as_str).map(str::to_string);
            let row = RawRow {
                key: key.to_string(),
                label,
                ..RawRow::default()
            };
            raw.upsert(Kind::Class, row);
        }
    }
    Ok(())
}

fn english(v: &Json) -> Option<&str> {
    ["EUen", "USen"].iter().find_map(|l| v.get(*l)?.as_str())
}

fn apply_msbt(raw: &mut RawData, stems: &Map<String, Json>) {
    for (stem, body) in stems {
        let Some(kind) = Kind::from_stem(stem) else {
            continue;
        };
        let Some(labels) = body.get("labels").and_then(Json::as_object) else {
            continue;
        };
        for (label, entry) in labels {
            if let Some(text) = entry.get("text").and_then(english) {
                raw.messages
                    .entry(kind)
                    .or_default()
                    .insert(label.clone(), text.to_string());
            }
        }
    }
}

fn apply_custom_skill(raw: &mut RawData, s: &Map<String, Json>) {
    let Some(key) = s.get("key").and_then(Json::as_str) else {
        return;
    };
    let name_id = s.get("name_id").and_then(Json::as_str);
    raw.upsert(
        Kind::Skill,
        RawRow {
            key: key.to_string(),
            label: name_id.map(str::to_string),
            ..RawRow::default()
        },
    );
    let name = s.get("localization").and_then(|l| {
        ["EUen", "USen"]
            .iter()
            .find_map(|k| l.get(*k)?.get("name")?.as_str())
    });
    if let (Some(id), Some(name)) = (name_id, name) {
        raw.messages
            .entry(Kind::Skill)
            .or_default()
            .insert(id.to_string(), name.to_string());
    }
}

fn value_of(v: &Json) -> Option<Value> {
    match v {
        Json::String(s) => Some(Value::Str(s.clone())),
        Json::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .map(Value::Int),
        _ => None,
    }
}

/// Sets the whitelisted columns (and the name label) of `row` from `index -> value` pairs.
fn set_columns<'a>(
    raw: &RawData,
    kind: Kind,
    row: &mut RawRow,
    cols: impl Iterator<Item = (&'a String, &'a Json)>,
) {
    let names = raw.field_names.get(&kind);
    for (idx, v) in cols {
        let Some(name) = idx.parse::<usize>().ok().and_then(|i| names?.get(i)) else {
            continue;
        };
        let Some(value) = value_of(v) else { continue };
        if name == "名前" {
            if let Value::Str(s) = value {
                row.label = Some(s);
            }
        } else if kind.whitelist().contains(&name.as_str()) {
            row.fields.insert(name.clone(), value);
        }
    }
}

fn apply_table(raw: &mut RawData, file: &Path, table: &str, patches: &Json) {
    let stem = table
        .rsplit('/')
        .next()
        .unwrap_or(table)
        .strip_suffix(".bin")
        .unwrap_or(table);
    let Some(kind) = Kind::from_stem(stem) else {
        return;
    };
    let Some(patches) = patches.as_array() else {
        return;
    };
    for p in patches {
        let Some(p) = p.as_object() else {
            warn(raw, file, "row", "not an object");
            continue;
        };
        if p.get("sheet").and_then(Json::as_i64).unwrap_or(0) != 0 {
            continue;
        }
        let Some(op) = p.get("op").and_then(Json::as_str) else {
            warn(raw, file, "row", "no op");
            continue;
        };
        let key = |name: &str| p.get(name).and_then(Json::as_str);
        match op {
            "UPSERT_KEYED_ROW" => {
                let Some(k) = key("key") else {
                    warn(raw, file, op, "no key");
                    continue;
                };
                let mut row = key("clone_from")
                    .and_then(|c| raw.row(kind, c))
                    .cloned()
                    .unwrap_or_default();
                row.key = k.to_string();
                if let Some(cols) = p.get("columns").and_then(Json::as_object) {
                    set_columns(raw, kind, &mut row, cols.iter());
                }
                raw.upsert(kind, row);
            }
            "PATCH_EXISTING_ROW" => {
                let Some(k) = key("target_key").or_else(|| key("key")) else {
                    warn(raw, file, op, "no key");
                    continue;
                };
                if raw.row(kind, k).is_none() {
                    warn(raw, file, op, "no such row");
                    continue;
                }
                let mut row = RawRow {
                    key: k.to_string(),
                    ..RawRow::default()
                };
                if let Some(cols) = p.get("columns").and_then(Json::as_object) {
                    set_columns(raw, kind, &mut row, cols.iter());
                }
                raw.upsert(kind, row);
            }
            "SET_GROUP_ROWS" | "INSERT_GROUP_ROW" | "APPEND_GROUP_ROWS" => {
                let mut entries: Vec<&Map<String, Json>> = Vec::new();
                if key("key").is_some() {
                    entries.push(p);
                }
                if let Some(rows) = p.get("rows").and_then(Json::as_array) {
                    entries.extend(rows.iter().filter_map(Json::as_object));
                }
                for e in entries {
                    let Some(k) = e
                        .get("key")
                        .or_else(|| e.get("_row_key"))
                        .and_then(Json::as_str)
                    else {
                        continue;
                    };
                    let mut row = RawRow {
                        key: k.to_string(),
                        ..RawRow::default()
                    };
                    match e.get("columns").and_then(Json::as_object) {
                        Some(cols) => set_columns(raw, kind, &mut row, cols.iter()),
                        None => set_columns(raw, kind, &mut row, e.iter()),
                    }
                    raw.upsert(kind, row);
                }
            }
            other => warn(raw, file, other, "unknown op"),
        }
    }
}
