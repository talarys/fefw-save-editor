//! The slot list shown in the picker.
use fefw_save::player;
use fefw_save::session::{Session, SlotKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotEntry {
    /// Index into `Session::slots()`.
    pub index: usize,
    pub title: String,
    pub hint: &'static str,
    pub group: String,
    pub star: bool,
    pub dirty: bool,
}

pub fn hint(k: &SlotKind) -> &'static str {
    match k {
        SlotKind::Auto => "The game continues from this save",
        SlotKind::Chapter { .. } => "Used when you go back in time to this chapter",
        SlotKind::Route { .. } => "Used when you switch back to this lord",
        SlotKind::Part { .. } => "Used when you start this part",
        SlotKind::Manual(_) => "A manual save",
        SlotKind::Other => "",
    }
}

type SortKey = (u8, String, u8, u8, u8, u8);

pub fn slot_entries(s: &Session) -> Vec<SlotEntry> {
    // sort key: (rank, lord, sub-rank, part, chapter, name)
    let mut v: Vec<(SortKey, SlotEntry)> = Vec::new();
    for (i, slot) in s.slots().iter().enumerate() {
        let route = player::route(&slot.payload);
        let at = |part: u8, chapter: Option<u8>| match chapter {
            Some(c) => format!("P{part} Ch{c}"),
            None => format!("P{part}"),
        };
        let from_route = || match route {
            Some(r) => format!("route {} {}", r.code, at(r.part, Some(r.chapter))),
            None => "route ?".to_string(),
        };
        let (key, title, group, star) = match &slot.kind {
            SlotKind::Auto => (
                (0, String::new(), 0, 0, 0, 0),
                format!("\u{2605} Auto \u{b7} {}", from_route()),
                "Saves".to_string(),
                true,
            ),
            SlotKind::Manual(n) => (
                (1, String::new(), 0, 0, 0, *n),
                format!("{} \u{b7} {}", slot.name, from_route()),
                "Saves".to_string(),
                false,
            ),
            SlotKind::Route { lord } => {
                let at = route.map(|r| format!(" {}", at(r.part, Some(r.chapter))));
                (
                    (2, lord.clone(), 0, 0, 0, 0),
                    format!("Route \u{b7} {lord}{}", at.unwrap_or_default()),
                    lord.clone(),
                    false,
                )
            }
            SlotKind::Part { lord, part } => (
                (2, lord.clone(), 1, *part, 0, 0),
                format!("Part \u{b7} {lord} {}", at(*part, None)),
                lord.clone(),
                false,
            ),
            SlotKind::Chapter {
                lord,
                part,
                chapter,
            } => (
                (2, lord.clone(), 2, *part, *chapter, 0),
                format!("Chapter \u{b7} {lord} {}", at(*part, Some(*chapter))),
                lord.clone(),
                false,
            ),
            SlotKind::Other => (
                (3, slot.name.clone(), 0, 0, 0, 0),
                slot.name.clone(),
                "Other".to_string(),
                false,
            ),
        };
        v.push((
            key,
            SlotEntry {
                index: i,
                title,
                hint: hint(&slot.kind),
                group,
                star,
                dirty: slot.dirty,
            },
        ));
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|(_, e)| e).collect()
}
