//! Plain sentences for errors and the status bar.
use fefw_data::{Names, Origin};
use fefw_save::error::SaveError;

pub fn user_message(e: &SaveError) -> String {
    match e {
        SaveError::NotASave => "This file is not a Fortune's Weave save.".into(),
        SaveError::Checksum { what } => {
            format!("The save's checksum does not match ({what}); the file may be damaged.")
        }
        SaveError::Corrupt(m) => format!("The save is damaged: {m}"),
        SaveError::Rejected(m) => m.clone(),
        SaveError::Partial { written, source } => format!(
            "The save stopped part way. Already written: {}. Then: {}",
            if written.is_empty() {
                "nothing".to_string()
            } else {
                written.join(", ")
            },
            user_message(source)
        ),
        SaveError::Io(e) => format!("The file could not be read or written: {e}"),
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn status_names(n: &Names) -> String {
    match n.origin {
        Origin::IdsOnly(_) => "names: ids only".into(),
        _ => format!("names: {} \u{2713}", thousands(n.count())),
    }
}

/// The status bar's unsaved-slots text (empty when nothing is unsaved).
pub fn unsaved_text(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "1 slot unsaved".into(),
        n => format!("{n} slots unsaved"),
    }
}
