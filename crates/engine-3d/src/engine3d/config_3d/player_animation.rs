//! Animation requests of the play scripts: every frame the highest priority
//! per entity plays, so releasing a key falls back to what is still asked for.

use std::collections::HashMap;

use crate::engine3d::engine::State;

/// Cross-fade between two requested clips.
const BLEND_S: f32 = 0.15;

#[derive(Clone, Debug, PartialEq)]
pub struct AnimRequest {
    pub name: String,
    pub priority: i32,
    pub speed: f32,
    pub loop_: bool,
    /// Keeps asking on its own until the clip ends or is outranked.
    pub once: bool,
}

impl AnimRequest {
    /// Ties resolve by name so key iteration order never matters.
    fn beats(&self, other: &Self) -> bool {
        self.priority > other.priority
            || (self.priority == other.priority && self.name < other.name)
    }
}

#[derive(Default)]
pub struct AnimationArbiter {
    frame: HashMap<u32, AnimRequest>,
    /// One-shots and whether they already won a frame.
    once: HashMap<u32, (AnimRequest, bool)>,
    /// Clip that could not play, so it is not retried every frame.
    failed: HashMap<u32, String>,
}

impl AnimationArbiter {
    pub fn request(&mut self, id: u32, request: AnimRequest) {
        if request.once {
            if self
                .once
                .get(&id)
                .is_none_or(|(current, _)| request.beats(current))
            {
                self.once.insert(id, (request, false));
            }
        } else if self
            .frame
            .get(&id)
            .is_none_or(|current| request.beats(current))
        {
            self.frame.insert(id, request);
        }
    }

    /// Winner per entity. `finished` says whether a one-shot clip already ended.
    pub fn take_winners(
        &mut self,
        finished: impl Fn(u32, &str) -> bool,
    ) -> Vec<(u32, AnimRequest)> {
        // A clip left finished by an earlier play does not end a new request.
        self.once
            .retain(|id, (once, started)| !(*started && finished(*id, &once.name)));
        let mut winners = std::mem::take(&mut self.frame);
        self.once.retain(|id, (once, started)| {
            let outranked = winners.get(id).is_some_and(|other| other.beats(once));
            if !outranked {
                *started = true;
                winners.insert(*id, once.clone());
            }
            !outranked
        });
        winners.into_iter().collect()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl State {
    /// Plays what the scripts asked for this frame.
    pub fn apply_animation_requests(&mut self) {
        let clips = &self.active_model_clips;
        let winners = self.animation_arbiter.take_winners(|id, name| {
            clips
                .get(&id)
                .is_some_and(|active| active.clip_name == name && active.finished)
        });
        for active in self.active_model_clips.values_mut() {
            active.held = false;
        }
        for (id, request) in winners {
            if !self.model_animation_bindings.contains_key(&id) {
                continue;
            }
            if let Some(active) = self.active_model_clips.get_mut(&id)
                && active.clip_name == request.name
                && active.loop_ == request.loop_
                // A finished one-shot holds its last frame while still asked
                // for; asking to play it once again restarts it.
                && (active.is_playing() || (!request.loop_ && !request.once))
            {
                active.speed = request.speed;
                active.held = !request.loop_ && !request.once;
                continue;
            }
            if self.animation_arbiter.failed.get(&id) == Some(&request.name) {
                continue;
            }
            self.play_model_clip_with_options(id, &request.name, request.loop_, true, BLEND_S);
            match self.active_model_clips.get_mut(&id) {
                Some(active) if active.clip_name == request.name => {
                    active.speed = request.speed;
                    active.held = !request.loop_ && !request.once;
                    if request.speed < 0.0 {
                        active.time_s = f32::MAX;
                    }
                    self.animation_arbiter.failed.remove(&id);
                }
                _ => {
                    self.animation_arbiter.once.remove(&id);
                    self.animation_arbiter.failed.insert(id, request.name);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(name: &str, priority: i32, once: bool) -> AnimRequest {
        AnimRequest {
            name: name.to_string(),
            priority,
            speed: 1.0,
            loop_: !once,
            once,
        }
    }

    fn winner(arbiter: &mut AnimationArbiter, done: bool) -> Option<String> {
        arbiter
            .take_winners(|_, _| done)
            .pop()
            .map(|(_, request)| request.name)
    }

    #[test]
    fn releasing_the_stronger_request_returns_to_the_weaker() {
        let mut arbiter = AnimationArbiter::default();
        arbiter.request(1, request("Idle_Loop", 0, false));
        arbiter.request(1, request("Sprint_Loop", 40, false));
        arbiter.request(1, request("Walk_Loop", 30, false));
        assert_eq!(winner(&mut arbiter, false).as_deref(), Some("Sprint_Loop"));
        arbiter.request(1, request("Idle_Loop", 0, false));
        assert_eq!(winner(&mut arbiter, false).as_deref(), Some("Idle_Loop"));
    }

    #[test]
    fn a_new_one_shot_ignores_an_earlier_finished_clip() {
        let mut arbiter = AnimationArbiter::default();
        arbiter.request(1, request("PickUp_Table", 36, true));
        assert_eq!(winner(&mut arbiter, true).as_deref(), Some("PickUp_Table"));
        assert_eq!(winner(&mut arbiter, true), None);
    }

    #[test]
    fn a_one_shot_lasts_until_it_ends_or_is_outranked() {
        let mut arbiter = AnimationArbiter::default();
        arbiter.request(1, request("PickUp_Table", 36, true));
        for _ in 0..2 {
            arbiter.request(1, request("Walk_Loop", 30, false));
            assert_eq!(winner(&mut arbiter, false).as_deref(), Some("PickUp_Table"));
        }
        arbiter.request(1, request("Walk_Loop", 30, false));
        assert_eq!(winner(&mut arbiter, true).as_deref(), Some("Walk_Loop"));

        arbiter.request(1, request("PickUp_Table", 36, true));
        arbiter.request(1, request("Jump_Loop", 61, false));
        assert_eq!(winner(&mut arbiter, false).as_deref(), Some("Jump_Loop"));
        arbiter.request(1, request("Idle_Loop", 0, false));
        assert_eq!(winner(&mut arbiter, false).as_deref(), Some("Idle_Loop"));
    }
}
