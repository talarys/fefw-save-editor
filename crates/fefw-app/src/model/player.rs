//! The Player page model: route header, wallet and run settings.
use fefw_save::player::{self, Settings, Wallet};
use fefw_save::session::SlotKind;

use super::state::AppState;

/// Difficulty values and their UI words (UI labels, not game text).
pub const DIFFICULTIES: &[(u8, &str)] = &[(0, "Normal"), (1, "Hard"), (2, "Maddening")];
/// Mode values and their UI words.
pub const MODES: &[(u8, &str)] = &[(0, "Casual"), (1, "Classic")];

pub const SETTINGS_NOTE: &str =
    "Difficulty, mode and playthrough are written into every copy inside this slot.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerView {
    pub lord: String,
    pub part: Option<u8>,
    pub chapter: Option<u8>,
    pub wallet: Option<Wallet>,
    pub settings: Option<Settings>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalletField {
    Gold,
    Renown,
    Karma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsField {
    Difficulty,
    Mode,
    Playthrough,
}

/// The UI word for a stored value; an unlisted value reads `unknown (<n>)` (and stays selectable).
pub fn label_of(table: &[(u8, &str)], v: u8) -> String {
    table
        .iter()
        .find(|(k, _)| *k == v)
        .map_or_else(|| format!("unknown ({v})"), |(_, l)| (*l).to_string())
}

/// The table plus the stored value when it is not listed, for a select.
pub fn options(table: &[(u8, &str)], current: Option<u8>) -> Vec<(u8, String)> {
    let mut v: Vec<(u8, String)> = table.iter().map(|(k, l)| (*k, (*l).to_string())).collect();
    if let Some(c) = current
        && !table.iter().any(|(k, _)| *k == c)
    {
        v.push((c, label_of(table, c)));
    }
    v
}

pub fn player_view(s: &fefw_save::session::Session, slot: usize) -> PlayerView {
    let Some(sl) = s.slots().get(slot) else {
        return PlayerView {
            lord: String::new(),
            part: None,
            chapter: None,
            wallet: None,
            settings: None,
        };
    };
    let route = player::route(&sl.payload);
    let lord = match &sl.kind {
        SlotKind::Route { lord } | SlotKind::Chapter { lord, .. } | SlotKind::Part { lord, .. } => {
            lord.clone()
        }
        _ => route.map_or_else(|| "unknown".to_string(), |r| format!("route {}", r.code)),
    };
    PlayerView {
        lord,
        part: route.map(|r| r.part),
        chapter: route.map(|r| r.chapter),
        wallet: player::wallet(&sl.payload),
        settings: player::settings(&sl.payload),
    }
}

pub fn set_wallet_field(
    st: &mut AppState,
    slot: usize,
    f: WalletField,
    text: &str,
) -> Result<(), String> {
    let name = match f {
        WalletField::Gold => "Gold",
        WalletField::Renown => "Renown",
        WalletField::Karma => "Karma shards",
    };
    let v: u32 = text
        .trim()
        .parse()
        .map_err(|_| format!("{name} must be a whole number from 0 to {}", u32::MAX))?;
    let mut w = player_view(&st.session, slot)
        .wallet
        .ok_or("This save's wallet could not be located")?;
    let cur = match f {
        WalletField::Gold => &mut w.gold,
        WalletField::Renown => &mut w.renown,
        WalletField::Karma => &mut w.karma,
    };
    if *cur == v {
        return Ok(());
    }
    *cur = v;
    let r = st.session.edit_wallet(slot, w);
    st.apply(r, &format!("Changed {}", name.to_lowercase()))
}

pub fn set_settings_field(
    st: &mut AppState,
    slot: usize,
    f: SettingsField,
    value: u8,
) -> Result<(), String> {
    let mut s = player_view(&st.session, slot)
        .settings
        .ok_or("This save's run settings could not be located")?;
    let cur = match f {
        SettingsField::Difficulty => &mut s.difficulty,
        SettingsField::Mode => &mut s.mode,
        SettingsField::Playthrough => &mut s.playthrough,
    };
    if *cur == value {
        return Ok(());
    }
    *cur = value;
    let want = s;
    let before = st.session.undo_len();
    let r = st.session.edit_settings(slot, want);
    st.apply(r, "Changed run settings")?;
    // the engine's check covers mode and difficulty; confirm the playthrough number too
    let now = player_view(&st.session, slot).settings;
    if now != Some(want) {
        undo_if_recorded(&mut st.session, before);
        return Err("The playthrough number did not read back; the change was undone".into());
    }
    Ok(())
}

/// Undoes the last step only when the edit just made recorded one (the history grew past
/// `before`); an edit that changed nothing records no step, and undoing then would revert an
/// unrelated earlier edit. Returns whether it undid.
pub fn undo_if_recorded(s: &mut fefw_save::session::Session, before: usize) -> bool {
    if s.undo_len() > before {
        s.undo().is_some()
    } else {
        false
    }
}

/// Parses a playthrough number (0-255).
pub fn parse_playthrough(text: &str) -> Result<u8, String> {
    text.trim()
        .parse()
        .map_err(|_| "Playthrough must be a whole number from 0 to 255".to_string())
}
