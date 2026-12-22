//! Search over labels and the item/unit/class/skill pickers.
use fefw_data::{Category, Label, Names};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    pub words: Vec<String>,
}

impl Query {
    pub fn parse(s: &str) -> Query {
        Query {
            words: s.split_whitespace().map(str::to_lowercase).collect(),
        }
    }

    /// Every word must occur in the label text, in its key, or in the hex id (`{id:08x}`, with
    /// or without `0x`). An empty query matches everything.
    pub fn matches(&self, id: u32, label: &Label) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let text = label.text.to_lowercase();
        let key = label.key.as_deref().map(str::to_lowercase);
        let hex = format!("{id:08x}");
        self.words.iter().all(|w| {
            text.contains(w.as_str())
                || key.as_deref().is_some_and(|k| k.contains(w.as_str()))
                || hex.contains(w.strip_prefix("0x").filter(|r| !r.is_empty()).unwrap_or(w))
        })
    }
}

/// The text to show for a label; the one place for the textual "inferred" marker (views add a
/// styled badge from the same flag).
pub fn shown(label: &Label) -> String {
    if label.inferred {
        format!("{} (inferred)", label.text)
    } else {
        label.text.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picker {
    pub cat: Category,
    /// For items: only this item kind, unless `any_type`.
    pub kind: Option<u8>,
    pub any_type: bool,
}

impl Picker {
    pub fn options(&self, names: &Names, q: &Query) -> Vec<(u32, Label)> {
        let kind = if self.any_type || self.cat != Category::Item {
            None
        } else {
            self.kind
        };
        names
            .all(self.cat)
            .into_iter()
            .filter(|(id, l)| {
                kind.is_none_or(|k| names.item_info(*id).is_some_and(|i| i.kind == k))
                    && q.matches(*id, l)
            })
            .collect()
    }
}
