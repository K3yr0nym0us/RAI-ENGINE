use std::collections::HashMap;

use super::*;
use crate::player_ui::defaults::default_life_bar;

fn legacy(screen_id: &str, id: u32, active: bool, max: f32) -> LegacyLifeBar<'_> {
    LegacyLifeBar {
        scope: "player",
        screen_id,
        id,
        key: "life",
        active,
        max_health: max,
    }
}

#[test]
fn life_exists_and_takes_damage_without_any_bar() {
    let mut life = PlayerLife::from_project(None, Some("hud"), []);
    assert_eq!((life.current(), life.max()), (100.0, 100.0));
    assert!(life.damage(30.0));
    assert_eq!(life.current(), 70.0);
    assert!(life.heal(999.0));
    assert_eq!(life.current(), 100.0);
    assert!(!life.heal(5.0));
    assert!(!life.damage(f32::NAN));
    assert!(life.damage(999.0));
    assert_eq!(life.display_text(), "0/100");
}

#[test]
fn set_max_clamps_current_and_ignores_invalid_values() {
    let mut life = PlayerLife::default();
    assert!(!life.set_max(200.0));
    assert_eq!((life.current(), life.max()), (100.0, 200.0));
    assert!(life.set_max(40.0));
    assert_eq!(life.fraction(), 1.0);
    assert!(!life.set_max(-1.0));
    assert!(!life.set_max(f32::INFINITY));
    assert_eq!(life.max(), 40.0);
}

#[test]
fn reset_refills_the_authored_maximum_and_play_changes_are_not_saved() {
    let mut life = PlayerLife::new(150.0);
    life.damage(50.0);
    life.set_max(300.0);
    assert_eq!(life.snapshot(), PlayerLifeSnapshot { max_health: 150.0 });
    life.reset();
    assert_eq!((life.current(), life.max()), (150.0, 150.0));
    life.set_authored_max(50.0);
    assert_eq!((life.current(), life.max()), (50.0, 50.0));
    life.set_authored_max(0.0);
    assert_eq!(life.max(), 50.0);
}
/// Scene and screen changes only replace bars, which hold no life values.
#[test]
fn life_survives_bars_being_replaced() {
    let mut life = PlayerLife::default();
    life.damage(40.0);
    let mut bars = HashMap::from([("player:a".to_string(), vec![default_life_bar(1, 0, "life")])]);
    bars.clear();
    bars.insert("player:b".to_string(), vec![default_life_bar(2, 0, "life")]);
    assert_eq!(life.current(), 60.0);
}

#[test]
fn saved_value_wins_over_legacy_bars() {
    let saved = PlayerLifeSnapshot { max_health: 80.0 };
    let life = PlayerLife::from_project(Some(saved), None, [legacy("a", 1, true, 500.0)]);
    assert_eq!(life.snapshot(), saved);
}

#[test]
fn migration_takes_the_active_bar_of_the_initial_screen() {
    let bars = [
        legacy("a", 1, true, 10.0),
        legacy("z", 2, false, 20.0),
        legacy("z", 3, true, 30.0),
    ];
    let life = PlayerLife::from_project(None, Some("z"), bars);
    assert_eq!((life.current(), life.max()), (30.0, 30.0));
    // Initial screen without bars: deterministic fallback to another one.
    let life = PlayerLife::from_project(None, Some("missing"), bars);
    assert_eq!(life.max(), 10.0);
}

#[test]
fn snapshot_round_trips_and_fills_missing_fields() {
    let life = PlayerLife::new(75.0);
    let json = serde_json::to_string(&life.snapshot()).unwrap();
    let back: PlayerLifeSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(PlayerLife::from_project(Some(back), None, []), life);
    let empty: PlayerLifeSnapshot = serde_json::from_str("{}").unwrap();
    assert_eq!(
        PlayerLife::from_project(Some(empty), None, []),
        PlayerLife::default()
    );
}

#[test]
fn several_bars_run_each_distinct_script_once() {
    let bar = |id, key: &str, script: &str| {
        let mut bar = default_life_bar(id, 0, key);
        bar.script_rhai = script.to_string();
        bar
    };
    let bars = HashMap::from([
        (
            "player:b".to_string(),
            vec![bar(3, "copy", "same"), bar(4, "other", "other")],
        ),
        (
            "player:a".to_string(),
            vec![bar(2, "first", "same"), bar(1, "silent", "  ")],
        ),
    ]);
    let keys: Vec<String> = life_change_scripts(&bars)
        .into_iter()
        .map(|script| script.key)
        .collect();
    assert_eq!(keys, ["first", "other"]);
}
