//! Short synthesized interface sounds, so the menu needs no audio assets.

use std::f32::consts::TAU;
use std::sync::Arc;

use rai_engine_core::player_ui::game_menu::MenuSetting;

use crate::engine3d::engine::State;
use crate::engine3d::engine::audio::DecodedAudio;

const SAMPLE_RATE: u32 = 44_100;
const PEAK: f32 = 0.16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSound {
    Hover,
    Select,
    Open,
    Back,
}

impl MenuSound {
    /// `(start Hz, end Hz, seconds, gain)`.
    const fn shape(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Hover => (720.0, 760.0, 0.028, 0.45),
            Self::Select => (660.0, 990.0, 0.070, 1.0),
            Self::Open => (420.0, 700.0, 0.130, 0.8),
            Self::Back => (560.0, 360.0, 0.090, 0.8),
        }
    }
}

/// A sine sweep with a quick attack and a smooth tail.
fn tone(sound: MenuSound, volume: f32) -> Vec<f32> {
    let (from, to, seconds, gain) = sound.shape();
    let count = (seconds * SAMPLE_RATE as f32) as usize;
    let mut phase = 0.0_f32;
    (0..count)
        .map(|index| {
            let t = index as f32 / count as f32;
            phase += TAU * (from + (to - from) * t) / SAMPLE_RATE as f32;
            let envelope = (t * 12.0).min(1.0) * (1.0 - t).powi(2);
            phase.sin() * envelope * gain * volume * PEAK
        })
        .collect()
}

impl State {
    pub(crate) fn play_menu_sound(&mut self, sound: MenuSound) {
        let volume = self
            .setting_value(MenuSetting::UiVolume)
            .parse::<f32>()
            .map_or(1.0, |percent| (percent / 100.0).clamp(0.0, 1.0));
        if volume <= 0.0 {
            return;
        }
        let audio = Arc::new(DecodedAudio {
            samples: tone(sound, volume),
            channels: 1,
            sample_rate: SAMPLE_RATE,
        });
        self.play_audio_internal(audio, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_are_short_quiet_and_end_in_silence() {
        for sound in [
            MenuSound::Hover,
            MenuSound::Select,
            MenuSound::Open,
            MenuSound::Back,
        ] {
            let samples = tone(sound, 1.0);
            assert!(!samples.is_empty() && samples.len() < SAMPLE_RATE as usize / 5);
            assert!(samples.iter().all(|s| s.abs() <= PEAK));
            assert!(samples.last().is_some_and(|s| s.abs() < 0.001));
        }
    }
}
