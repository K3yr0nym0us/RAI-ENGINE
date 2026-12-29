//! Level changes of the distance LOD: a hysteresis margin around every
//! threshold and a short dithered cross-fade between the old and the new level.

use std::time::Instant;

use crate::engine3d::ecs::{EntityId, EntityMap};

/// Duration of the cross-fade.
pub const LOD_FADE_SECONDS: f32 = 0.35;
/// Fraction of a threshold that the distance has to go past it to change level.
const HYSTERESIS: f32 = 0.05;
/// Frames between removals of entities that are no longer drawn.
const PRUNE_EVERY: u64 = 600;

/// Level for `distance`, keeping `current` while the distance stays within the
/// margin of the threshold between them.
pub fn hysteresis_level(current: usize, distance: f32, thresholds: &[f32]) -> usize {
    let level_at = |distance: f32| thresholds.iter().filter(|&&t| distance >= t).count();
    let farther = level_at(distance / (1.0 + HYSTERESIS));
    let nearer = level_at(distance / (1.0 - HYSTERESIS));
    let current = current.min(thresholds.len());
    if farther > current {
        farther
    } else if nearer < current {
        nearer
    } else {
        current
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodChoice {
    pub level: usize,
    /// Level being faded out and the progress of the fade, in `(0, 1)`.
    pub fading: Option<(usize, f32)>,
}

struct Entry {
    level: u8,
    fade: Option<(u8, Instant)>,
    seen: u64,
}

#[derive(Default)]
pub struct LodTransitions {
    entries: EntityMap<Entry>,
    frame: u64,
}

impl LodTransitions {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.frame.is_multiple_of(PRUNE_EVERY) {
            let oldest = self.frame - PRUNE_EVERY;
            self.entries.retain(|_, entry| entry.seen >= oldest);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Takes over the level of an entity tracked elsewhere until this frame, so
    /// that it does not jump when it changes owner.
    pub(crate) fn seed(&mut self, id: EntityId, level: u8) {
        self.entries.insert(
            id,
            Entry {
                level,
                fade: None,
                seen: self.frame,
            },
        );
    }

    /// Level to draw this frame. `thresholds` are the ascending start distances
    /// of levels `1..=thresholds.len()`; `limit` is the last level the mesh has.
    pub fn update(
        &mut self,
        id: EntityId,
        distance: f32,
        thresholds: &[f32],
        now: Instant,
    ) -> LodChoice {
        let frame = self.frame;
        let fresh = |seen: u64| seen + 1 >= frame;
        let entry = match self.entries.get_mut(&id) {
            // Something that was not on screen appears at its level, unfaded.
            Some(entry) if fresh(entry.seen) => entry,
            _ => {
                let level = fresh_level(distance, thresholds);
                self.entries.insert(
                    id,
                    Entry {
                        level: level as u8,
                        fade: None,
                        seen: frame,
                    },
                );
                return LodChoice {
                    level,
                    fading: None,
                };
            }
        };
        entry.seen = frame;
        step_level(&mut entry.level, &mut entry.fade, distance, thresholds, now)
    }
}

/// Level of something that was not on screen: its own, unfaded.
pub(crate) fn fresh_level(distance: f32, thresholds: &[f32]) -> usize {
    thresholds.iter().filter(|&&t| distance >= t).count()
}

/// Advances the level and cross-fade of something that stayed on screen.
pub(crate) fn step_level(
    level: &mut u8,
    fade: &mut Option<(u8, Instant)>,
    distance: f32,
    thresholds: &[f32],
    now: Instant,
) -> LodChoice {
    let progress = |started: Instant| {
        now.saturating_duration_since(started).as_secs_f32() / LOD_FADE_SECONDS
    };
    if fade.is_some_and(|(_, started)| progress(started) >= 1.0) {
        *fade = None;
    }
    // A running fade finishes before the next change.
    if fade.is_none() {
        let next = hysteresis_level(usize::from(*level), distance, thresholds) as u8;
        if next != *level {
            *fade = Some((*level, now));
            *level = next;
        }
    }
    LodChoice {
        level: usize::from(*level),
        fading: fade
            .map(|(from, started)| (usize::from(from), progress(started).clamp(0.001, 0.999))),
    }
}

/// Value of `InstanceData::alpha_params[3]` for the incoming level.
pub fn fade_in_code(progress: f32) -> f32 {
    progress
}

/// Value for the outgoing level. Below `-1` it keeps casting its shadow, which
/// is needed when the incoming level casts none.
pub fn fade_out_code(progress: f32, keeps_shadow: bool) -> f32 {
    if keeps_shadow {
        -1.0 - progress
    } else {
        -progress
    }
}

/// Whether an instance with this fade value belongs in the shadow pass.
pub fn fade_casts_shadow(code: f32) -> bool {
    !(-1.0..0.0).contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const T: [f32; 3] = [40.0, 100.0, 150.0];

    #[test]
    fn a_threshold_needs_the_margin_in_both_directions() {
        assert_eq!(hysteresis_level(0, 41.0, &T), 0);
        assert_eq!(hysteresis_level(0, 42.1, &T), 1);
        assert_eq!(hysteresis_level(1, 39.0, &T), 1);
        assert_eq!(hysteresis_level(1, 37.9, &T), 0);
        assert_eq!(hysteresis_level(0, 500.0, &T), 3);
        assert_eq!(hysteresis_level(3, 0.0, &T), 0);
        assert_eq!(hysteresis_level(3, 500.0, &T[..2]), 2);
    }

    #[test]
    fn a_change_fades_once_and_jitter_does_not_restart_it() {
        let mut transitions = LodTransitions::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        transitions.begin_frame();
        assert_eq!(transitions.update(1, 30.0, &T, at(0)).fading, None);
        transitions.begin_frame();
        let choice = transitions.update(1, 50.0, &T, at(16));
        assert_eq!((choice.level, choice.fading.map(|f| f.0)), (1, Some(0)));
        transitions.begin_frame();
        let choice = transitions.update(1, 30.0, &T, at(191));
        assert_eq!(choice.level, 1);
        assert!((choice.fading.unwrap().1 - 0.5).abs() < 0.01);
        transitions.begin_frame();
        let choice = transitions.update(1, 45.0, &T, at(500));
        assert_eq!((choice.level, choice.fading), (1, None));
    }

    #[test]
    fn something_not_drawn_last_frame_does_not_fade() {
        let mut transitions = LodTransitions::default();
        let now = Instant::now();
        transitions.begin_frame();
        transitions.update(1, 30.0, &T, now);
        transitions.begin_frame();
        transitions.begin_frame();
        let choice = transitions.update(1, 120.0, &T, now);
        assert_eq!((choice.level, choice.fading), (2, None));
    }

    #[test]
    fn only_one_side_of_a_fade_casts_unless_the_new_one_cannot() {
        assert!(fade_casts_shadow(0.0));
        assert!(fade_casts_shadow(fade_in_code(0.4)));
        assert!(!fade_casts_shadow(fade_out_code(0.4, false)));
        assert!(fade_casts_shadow(fade_out_code(0.4, true)));
    }
}
