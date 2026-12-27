//! Short synthesized interface sounds, so the menu needs no audio assets.

use std::f32::consts::TAU;

pub const SOUND_SAMPLE_RATE: u32 = 44_100;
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
#[must_use]
pub fn tone(sound: MenuSound, volume: f32) -> Vec<f32> {
    let (from, to, seconds, gain) = sound.shape();
    let count = (seconds * SOUND_SAMPLE_RATE as f32) as usize;
    let mut phase = 0.0_f32;
    (0..count)
        .map(|index| {
            let t = index as f32 / count as f32;
            phase += TAU * (from + (to - from) * t) / SOUND_SAMPLE_RATE as f32;
            let envelope = (t * 12.0).min(1.0) * (1.0 - t).powi(2);
            phase.sin() * envelope * gain * volume * PEAK
        })
        .collect()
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
            assert!(!samples.is_empty() && samples.len() < SOUND_SAMPLE_RATE as usize / 5);
            assert!(samples.iter().all(|s| s.abs() <= PEAK));
            assert!(samples.last().is_some_and(|s| s.abs() < 0.001));
        }
    }
}
