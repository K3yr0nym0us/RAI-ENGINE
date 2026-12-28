//! The player's life: one value per project, independent of scenes, screens and
//! life bars. Bars only display it; a game without bars still has it.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::life_bar::{
    DEFAULT_LIFE_MAX_HEALTH, PlayerUiLifeBar, clamped_life_current_health, format_life_value,
    sanitized_life_max_health,
};

/// Readback entry behind `engine.life()`.
pub const PLAYER_LIFE_READBACK_KEY: &str = "\u{0}player_life";

/// Authored values as stored in the project (`playerLife`). Play starts full.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerLifeSnapshot {
    #[serde(default = "default_health")]
    pub max_health: f32,
}

fn default_health() -> f32 {
    DEFAULT_LIFE_MAX_HEALTH
}

/// Global player life. Only the authored maximum is saved; the live maximum and
/// current life change during play and return to it on [`PlayerLife::reset`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerLife {
    authored_max: f32,
    max: f32,
    current: f32,
}

impl Default for PlayerLife {
    fn default() -> Self {
        Self::new(DEFAULT_LIFE_MAX_HEALTH)
    }
}

impl PlayerLife {
    pub fn new(max_health: f32) -> Self {
        let max = sanitized_life_max_health(max_health);
        Self {
            authored_max: max,
            max,
            current: max,
        }
    }

    /// The value stored in the project, or the default when none was saved.
    pub fn from_saved(saved: Option<PlayerLifeSnapshot>) -> Self {
        saved.map_or_else(Self::default, |saved| Self::new(saved.max_health))
    }

    pub fn snapshot(&self) -> PlayerLifeSnapshot {
        PlayerLifeSnapshot {
            max_health: self.authored_max,
        }
    }

    pub fn current(&self) -> f32 {
        self.current
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    /// Editor authoring: changes the saved maximum and refills. Invalid values
    /// are ignored.
    pub fn set_authored_max(&mut self, max_health: f32) {
        if max_health.is_finite() && max_health > 0.0 {
            *self = Self::new(max_health);
        }
    }

    /// Back to the authored maximum, full (play start and stop).
    pub fn reset(&mut self) {
        *self = Self::new(self.authored_max);
    }

    /// Returns whether the current life changed. Non-positive or non-finite
    /// amounts have no effect.
    pub fn damage(&mut self, amount: f32) -> bool {
        self.set(self.current - positive(amount))
    }

    /// Returns whether the current life changed.
    pub fn heal(&mut self, amount: f32) -> bool {
        self.set(self.current + positive(amount))
    }

    /// Returns whether the current life changed; clamps to `0..=max`.
    pub fn set(&mut self, value: f32) -> bool {
        let before = self.current;
        self.current = clamped_life_current_health(value, self.max);
        self.current != before
    }

    /// Live maximum (`engine.set_max_life`); invalid values are ignored.
    /// Returns whether the current life changed because of the new limit.
    pub fn set_max(&mut self, max_health: f32) -> bool {
        if !max_health.is_finite() || max_health <= 0.0 {
            return false;
        }
        self.max = max_health;
        self.set(self.current)
    }

    /// Bar fill `current/max` in `0.0..=1.0`.
    pub fn fraction(&self) -> f32 {
        self.current / self.max
    }

    /// `current/max` label.
    pub fn display_text(&self) -> String {
        format!(
            "{}/{}",
            format_life_value(self.current),
            format_life_value(self.max)
        )
    }
}
fn positive(amount: f32) -> f32 {
    if amount.is_finite() {
        amount.max(0.0)
    } else {
        0.0
    }
}

/// One `on_life_change` script to run for a life change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifeChangeScript {
    /// Cache path of the compiled script.
    pub path: String,
    /// Id of the bar that carries it.
    pub id: u32,
    pub source: String,
}

/// Scripts of every life bar of the project, shown or not, in (screen, id)
/// order. Identical sources run once, so copies of a bar across screens do not
/// repeat their effect.
pub fn life_change_scripts(bars: &HashMap<String, Vec<PlayerUiLifeBar>>) -> Vec<LifeChangeScript> {
    let mut ordered: Vec<(&String, &PlayerUiLifeBar)> = bars
        .iter()
        .flat_map(|(screen, list)| list.iter().map(move |bar| (screen, bar)))
        .filter(|(_, bar)| !bar.script_rhai.trim().is_empty())
        .collect();
    ordered.sort_by_key(|(screen, bar)| (screen.as_str(), bar.id));
    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter(|(_, bar)| seen.insert(bar.script_rhai.trim()))
        .map(|(_, bar)| LifeChangeScript {
            path: format!("{}", bar.id),
            id: bar.id,
            source: bar.script_rhai.clone(),
        })
        .collect()
}

#[cfg(test)]
#[path = "player_life_tests.rs"]
mod tests;
