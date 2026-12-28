use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

use kira::{
    AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Frame, PlaybackRate, Tween,
    backend::{Backend, cpal::CpalBackendSettings},
    sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings},
};
use rai_engine_core::player_ui::game_menu::{clamped_pitch, clamped_volume};

use super::State;

// ---------------------------------------------------------------------------
// Thread dedicado de audio
// ---------------------------------------------------------------------------

/// Audio pre-decodificado a muestras PCM listas para reproducción instantánea.
/// Se genera una vez en `SetAnimation` y se reutiliza en cada `PlayAnimation`.
pub struct DecodedAudio {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl DecodedAudio {
    /// Interleaved PCM → stereo frames (kira's internal sample format).
    fn to_frames(&self) -> Vec<Frame> {
        match self.channels {
            1 => self.samples.iter().copied().map(Frame::from_mono).collect(),
            2 => self
                .samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|frame| Frame::new(frame[0], frame[1]))
                .collect(),
            _ => {
                // More than two channels: downmix every frame to mono so no
                // channel is lost entirely. The engines only feed mono/stereo.
                let channels = usize::from(self.channels.max(1));
                self.samples
                    .chunks_exact(channels)
                    .map(|frame| Frame::from_mono(frame.iter().sum::<f32>() / channels as f32))
                    .collect()
            }
        }
    }
}

/// Comandos enviados al thread de audio.
pub enum AudioCmd {
    /// Reproducir audio desde muestras PCM ya decodificadas en RAM.
    Play {
        audio: Arc<DecodedAudio>,
        loop_: bool,
        /// Linear gain of this sound.
        volume: f32,
        /// Playback-rate multiplier (also changes pitch).
        pitch: f32,
    },
    /// Detener el audio en curso (música looping).
    Stop,
    /// Linear gain of everything the game plays.
    MasterVolume(f32),
}

pub type AudioSlot = Arc<(Mutex<VecDeque<AudioCmd>>, Condvar)>;

pub fn send_audio(slot: &AudioSlot, cmd: AudioCmd) {
    let (lock, cvar) = &**slot;
    lock.lock().unwrap().push_back(cmd);
    cvar.notify_one();
}

fn linear_gain_to_decibels(gain: f32) -> Decibels {
    if gain > 0.0 {
        Decibels((20.0 * gain.log10()).max(Decibels::SILENCE.0))
    } else {
        Decibels::SILENCE
    }
}

/// Static sound data from pre-decoded PCM, optionally looping the whole track.
fn sound_data(audio: &DecodedAudio, loop_: bool, volume: f32, pitch: f32) -> StaticSoundData {
    let settings = StaticSoundSettings::new()
        .volume(linear_gain_to_decibels(clamped_volume(volume)))
        .playback_rate(PlaybackRate(f64::from(clamped_pitch(pitch))));
    let settings = if loop_ {
        settings.loop_region(..)
    } else {
        settings
    };
    StaticSoundData {
        sample_rate: audio.sample_rate,
        frames: audio.to_frames().into(),
        settings,
        slice: None,
    }
}

#[cfg(target_os = "linux")]
fn cpal_backend_settings() -> CpalBackendSettings {
    use kira::backend::cpal::cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    };

    // WSLg/ALSA se beneficia de un colchón mayor cuando el render 2D satura CPU.
    let mut settings = CpalBackendSettings::default();
    if let Some(device) = cpal::default_host().default_output_device()
        && let Ok(supported) = device.default_output_config()
    {
        let mut config = supported.config();
        config.buffer_size = cpal::BufferSize::Fixed(4096);
        settings.config = Some(config);
    }
    settings
}

#[cfg(not(target_os = "linux"))]
fn cpal_backend_settings() -> CpalBackendSettings {
    CpalBackendSettings::default()
}

fn open_audio_manager() -> Result<AudioManager<DefaultBackend>, kira::backend::cpal::Error> {
    AudioManager::<DefaultBackend>::new(AudioManagerSettings {
        backend_settings: cpal_backend_settings(),
        ..Default::default()
    })
}

/// Applies one command to the kira mixer. Generic over the backend so tests
/// can drive it with `MockBackend` without an audio device.
fn handle_audio_cmd<B: Backend>(
    manager: &mut AudioManager<B>,
    loop_sound: &mut Option<StaticSoundHandle>,
    cmd: AudioCmd,
) {
    match cmd {
        AudioCmd::Stop => stop_loop(loop_sound),
        AudioCmd::MasterVolume(gain) => {
            manager.main_track().set_volume(
                linear_gain_to_decibels(if gain.is_finite() { gain.min(1.0) } else { 0.0 }),
                Tween::default(),
            );
        }
        AudioCmd::Play {
            audio,
            loop_,
            volume,
            pitch,
        } => match manager.play(sound_data(&audio, loop_, volume, pitch)) {
            Ok(handle) => {
                if loop_ {
                    stop_loop(loop_sound);
                    *loop_sound = Some(handle);
                }
            }
            Err(error) => log::error!("[audio] no se pudo reproducir: {error}"),
        },
    }
}

/// Fades out the current looping sound instead of cutting it (avoids clicks).
fn stop_loop(loop_sound: &mut Option<StaticSoundHandle>) {
    if let Some(mut sound) = loop_sound.take() {
        sound.stop(Tween::default());
    }
}

fn run_audio_thread(slot: AudioSlot) {
    let mut manager = match open_audio_manager() {
        Ok(manager) => manager,
        Err(e) => {
            log::error!("[audio] thread: no se pudo abrir dispositivo: {e}");
            return;
        }
    };

    let mut loop_sound: Option<StaticSoundHandle> = None;
    let (lock, cvar) = &*slot;

    loop {
        let cmd = {
            let mut guard = lock.lock().unwrap();
            loop {
                if let Some(cmd) = guard.pop_front() {
                    break cmd;
                }
                guard = cvar.wait(guard).unwrap();
            }
        };
        handle_audio_cmd(&mut manager, &mut loop_sound, cmd);
        while let Some(error) = manager.backend_mut().pop_error() {
            log::error!("[audio] stream: {error}");
        }
    }
}

/// Lanza el thread dedicado de audio.
pub fn start_audio_thread() -> Option<AudioSlot> {
    let slot: AudioSlot = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
    let slot_thread = Arc::clone(&slot);
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || run_audio_thread(slot_thread))
        .expect("no se pudo crear el thread de audio");
    log::info!("[audio] dispositivo de audio inicializado");
    Some(slot)
}

impl State {
    pub fn play_audio_internal(&mut self, audio: Arc<DecodedAudio>, loop_: bool) {
        self.play_audio_with_internal(audio, loop_, 1.0, 1.0);
    }

    pub fn play_audio_with_internal(
        &mut self,
        audio: Arc<DecodedAudio>,
        loop_: bool,
        volume: f32,
        pitch: f32,
    ) {
        if let Some(slot) = &self.audio_slot {
            send_audio(
                slot,
                AudioCmd::Play {
                    audio,
                    loop_,
                    volume,
                    pitch,
                },
            );
        } else {
            log::error!("[audio] thread de audio no disponible");
        }
    }

    pub fn set_master_volume(&mut self, gain: f32) {
        if let Some(slot) = &self.audio_slot {
            send_audio(slot, AudioCmd::MasterVolume(gain));
        }
    }

    pub fn stop_audio_internal(&mut self) {
        if let Some(slot) = &self.audio_slot {
            send_audio(slot, AudioCmd::Stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira::{
        AudioManager, AudioManagerSettings,
        backend::mock::{MockBackend, MockBackendSettings},
        sound::{PlaybackState, Region},
    };

    const SAMPLE_RATE: u32 = 44_100;

    fn mock_manager() -> AudioManager<MockBackend> {
        AudioManager::<MockBackend>::new(AudioManagerSettings {
            backend_settings: MockBackendSettings {
                sample_rate: SAMPLE_RATE,
            },
            ..Default::default()
        })
        .expect("mock backend")
    }

    fn decoded(samples: Vec<f32>, channels: u16) -> Arc<DecodedAudio> {
        Arc::new(DecodedAudio {
            samples,
            channels,
            sample_rate: SAMPLE_RATE,
        })
    }

    fn advance(manager: &mut AudioManager<MockBackend>) {
        manager.backend_mut().on_start_processing();
        manager.backend_mut().process();
    }

    #[test]
    fn mono_se_duplica_en_ambos_canales() {
        let frames = decoded(vec![0.25, -0.5], 1).to_frames();
        assert_eq!(frames, vec![Frame::new(0.25, 0.25), Frame::new(-0.5, -0.5)]);
    }

    #[test]
    fn estereo_conserva_cada_canal() {
        let frames = decoded(vec![0.1, 0.2, 0.3, 0.4], 2).to_frames();
        assert_eq!(frames, vec![Frame::new(0.1, 0.2), Frame::new(0.3, 0.4)]);
    }

    #[test]
    fn mas_de_dos_canales_se_mezclan_a_mono() {
        let frames = decoded(vec![0.25, 0.25, 0.5, 1.0], 4).to_frames();
        assert_eq!(frames, vec![Frame::from_mono(0.5)]);
    }

    #[test]
    fn loop_region_cubre_toda_la_pista() {
        let audio = decoded(vec![0.0; 4], 1);
        assert_eq!(
            sound_data(&audio, true, 1.0, 1.0).settings.loop_region,
            Some(Region::from(..))
        );
        assert_eq!(
            sound_data(&audio, false, 1.0, 1.0).settings.loop_region,
            None
        );
    }

    #[test]
    fn la_construccion_del_mixer_mock_funciona() {
        let mut manager = mock_manager();
        assert!(
            manager
                .play(sound_data(&decoded(vec![0.0; 8], 1), false, 1.0, 1.0))
                .is_ok()
        );
    }

    #[test]
    fn play_loop_retiene_el_handle_y_stop_lo_suelta() {
        let mut manager = mock_manager();
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut loop_sound,
            AudioCmd::Play {
                audio: decoded(vec![0.0; 64], 1),
                loop_: true,
                volume: 1.0,
                pitch: 1.0,
            },
        );
        assert!(loop_sound.is_some());
        advance(&mut manager);
        assert_eq!(loop_sound.as_ref().unwrap().state(), PlaybackState::Playing);

        handle_audio_cmd(&mut manager, &mut loop_sound, AudioCmd::Stop);
        assert!(loop_sound.is_none());
    }

    #[test]
    fn play_de_un_disparo_no_se_guarda() {
        let mut manager = mock_manager();
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut loop_sound,
            AudioCmd::Play {
                audio: decoded(vec![0.0; 64], 1),
                loop_: false,
                volume: 1.0,
                pitch: 1.0,
            },
        );
        assert!(loop_sound.is_none());
    }

    #[test]
    fn el_volumen_se_puede_cambiar_con_tween() {
        let mut manager = mock_manager();
        let long_audio = decoded(vec![0.0; SAMPLE_RATE as usize], 1);
        let mut sound = manager
            .play(sound_data(&long_audio, false, 1.0, 1.0))
            .expect("play");
        sound.set_volume(-6.0, Tween::default());
        advance(&mut manager);
        assert_eq!(sound.state(), PlaybackState::Playing);
    }
}
