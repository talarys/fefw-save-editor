//! Reads the base romfs tables and English messages into a `RawData`.
use crate::flags;
use crate::msbt;
use crate::raw::{Kind, RawData, RawRow, Value};
use crate::table::Table;
use std::path::Path;

fn read_table_file(raw: &mut RawData, kind: Kind, path: &Path, optional: bool) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => {
            if !optional {
                raw.report
                    .warnings
                    .push(format!("GameData/{name}: missing or unreadable"));
            }
            return;
        }
    };
    let table = match Table::read(&bytes) {
        Ok(t) => t,
        Err(e) => {
            raw.report.warnings.push(format!("GameData/{name}: {e}"));
            return;
        }
    };
    let names: Vec<String> = table.fields.iter().map(|f| f.name.clone()).collect();
    let entry = raw.field_names.entry(kind).or_default();
    if entry.is_empty() {
        *entry = names;
    }
    for row in &table.rows {
        let mut r = RawRow {
            key: row.key.clone(),
            label: table.str_field(&bytes, row, "名前"),
            ..RawRow::default()
        };
        for &field in kind.whitelist() {
            let Some(i) = table.field_index(field) else {
                continue;
            };
            let is_str = table.fields.get(i).is_some_and(|f| f.ty == "string");
            let value = if is_str {
                table.str_field(&bytes, row, field).map(Value::Str)
            } else {
                table.int_field(&bytes, row, field).map(Value::Int)
            };
            if let Some(v) = value {
                r.fields.insert(field.to_string(), v);
            }
        }
        raw.upsert(kind, r);
    }
}

/// Reads every table and message file it can find; what is missing becomes a warning.
pub fn read_base(romfs: &Path) -> RawData {
    let mut raw = RawData::default();
    let gd = romfs.join("GameData");
    for kind in Kind::ALL {
        let stem = kind.table_stem();
        read_table_file(&mut raw, kind, &gd.join(format!("{stem}.bin")), false);
        for patch in ["_P0", "_P1"] {
            read_table_file(&mut raw, kind, &gd.join(format!("{stem}{patch}.bin")), true);
        }
    }
    match std::fs::read(gd.join("Reliance.bin")) {
        Ok(bytes) => match Table::read(&bytes) {
            Ok(t) => {
                raw.reliance = t
                    .rows
                    .iter()
                    .filter_map(|r| r.key.strip_prefix("RID_").map(str::to_string))
                    .collect();
            }
            Err(e) => raw
                .report
                .warnings
                .push(format!("GameData/Reliance.bin: {e}")),
        },
        Err(_) => raw
            .report
            .warnings
            .push("GameData/Reliance.bin: missing or unreadable".to_string()),
    }
    if let Ok(rd) = std::fs::read_dir(&gd) {
        let mut files: Vec<_> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "bin"))
            .collect();
        files.sort();
        for path in files {
            if let Ok(bytes) = std::fs::read(&path) {
                flags::harvest(&bytes, &mut raw.strings);
            }
        }
    }
    match msbt::english_dir(&romfs.join("Msg")) {
        None => raw
            .report
            .warnings
            .push("Msg: no English message folder".to_string()),
        Some(dir) => {
            for kind in Kind::ALL {
                let file = format!("{}.msbt.zst", kind.msg_stem());
                match msbt::read_file(&dir.join(&file)) {
                    Ok(m) => {
                        raw.messages.insert(kind, m);
                    }
                    Err(e) => raw.report.warnings.push(format!("Msg/{file}: {e}")),
                }
            }
        }
    }
    raw
}
