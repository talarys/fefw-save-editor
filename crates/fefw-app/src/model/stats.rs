//! Stat rules: the optional stat budget and the slider limits. Pure functions, no UI.
//!
//! The nine stat gains (HP included) are capped at the unit's level; with the budget on their sum
//! is also capped at level x points per level. A stored value outside these limits is never
//! changed here: it can only be moved toward the allowed range.
use super::units::STAT_NAMES;

pub const PER_LEVEL_MIN: u16 = 1;
pub const PER_LEVEL_MAX: u16 = 50;
pub const PER_LEVEL_DEFAULT: u16 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub on: bool,
    pub per_level: u16,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget {
            on: false,
            per_level: PER_LEVEL_DEFAULT,
        }
    }
}

impl Budget {
    /// The point limit for a unit of this level, `None` when the budget is off.
    pub fn limit(&self, level: u8) -> Option<u32> {
        self.on.then(|| budget(level, self.per_level))
    }
}

pub fn budget(level: u8, per_level: u16) -> u32 {
    u32::from(level) * u32::from(per_level)
}

/// Sum of the nine gains (negatives count as negative).
pub fn points(stats: &[i16; 9]) -> i32 {
    stats.iter().map(|&s| i32::from(s)).sum()
}

pub fn slider_max(level: u8) -> i16 {
    i16::from(level)
}

/// Track range: 0..=level, extended to a stored value outside it.
pub fn slider_range(level: u8, stored: i16) -> (i16, i16) {
    (stored.min(0), stored.max(slider_max(level)))
}

fn remaining(stats: &[i16; 9], budget: Option<u32>) -> Option<i32> {
    budget.map(|b| i32::try_from(b).unwrap_or(i32::MAX) - points(stats))
}

/// Highest value this stat can be raised to (never below its stored value).
pub fn max_allowed(stats: &[i16; 9], index: usize, level: u8, budget: Option<u32>) -> i16 {
    let Some(&old) = stats.get(index) else {
        return 0;
    };
    let old = i32::from(old);
    let by_level = i32::from(level);
    let top = match remaining(stats, budget) {
        None => by_level,
        Some(rem) => by_level.min(old + rem.max(0)),
    };
    old.max(top) as i16
}

/// The nearest value the rules accept for `new`.
pub fn clamp_stat(
    stats: &[i16; 9],
    index: usize,
    new: i32,
    level: u8,
    budget: Option<u32>,
) -> i16 {
    let Some(&old) = stats.get(index) else {
        return 0;
    };
    let old = i32::from(old);
    if new == old {
        return old as i16;
    }
    if new < 0 {
        return if old < 0 { old as i16 } else { 0 };
    }
    let max = i32::from(max_allowed(stats, index, level, budget));
    if max < 0 {
        return old as i16;
    }
    new.min(max) as i16
}

pub fn can_set(
    stats: &[i16; 9],
    index: usize,
    new: i32,
    level: u8,
    budget: Option<u32>,
) -> Result<(), String> {
    if index >= stats.len() {
        return Err("No such stat".into());
    }
    if i32::from(clamp_stat(stats, index, new, level, budget)) == new {
        return Ok(());
    }
    let name = STAT_NAMES[index];
    if new < 0 {
        return Err(format!("{name} cannot go below 0"));
    }
    if new > i32::from(level) {
        return Err(format!("{name} can go up to the unit's level ({level})"));
    }
    let (Some(b), Some(rem)) = (budget, remaining(stats, budget)) else {
        return Err(format!("{name} can go up to the unit's level ({level})"));
    };
    if rem < 0 {
        return Err(format!(
            "This unit is over its stat budget ({} / {b}); lower a stat first",
            points(stats)
        ));
    }
    Err(format!("Only {rem} stat point(s) left of {b}"))
}

/// The text of the points line and whether it is over budget.
pub fn points_line(points: i32, level: u8, b: Budget) -> (String, bool) {
    match b.limit(level) {
        Some(lim) => (
            format!(
                "Points {points} / {lim}   (level {level} × {})",
                b.per_level
            ),
            i64::from(points) > i64::from(lim),
        ),
        None => (format!("Points {points}"), false),
    }
}

/// Parses the "points per level" setting (1 to 50).
pub fn parse_per_level(text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|v| (PER_LEVEL_MIN..=PER_LEVEL_MAX).contains(v))
        .ok_or_else(|| "Points per level must be a whole number from 1 to 50".into())
}
