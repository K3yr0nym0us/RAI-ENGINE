use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

use glam::{Quat, Vec3};
use kira::{
    AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Frame, PlaybackRate, Tween,
    backend::{Backend, cpal::CpalBackendSettings},
    listener::ListenerHandle,
    sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings},
    track::{SpatialTrackBuilder, SpatialTrackHandle},
};
use rai_engine_core::player_ui::game_menu::{clamped_pitch, clamped_volume};

use super::State;

/// Audio pre-decodificado a muestras PCM listas para reproducción instantánea.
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
    Play {
        audio: Arc<DecodedAudio>,
        loop_: bool,
        /// Linear gain of this sound.
        volume: f32,
        /// Playback-rate multiplier (also changes pitch).
        pitch: f32,
    },
    /// Play positioned in the 3D scene. The listener pose is captured when the
    /// command is sent so attenuation matches the camera at that moment.
    PlayAt {
        audio: Arc<DecodedAudio>,
        loop_: bool,
        volume: f32,
        pitch: f32,
        emitter: [f32; 3],
        listener_position: [f32; 3],
        listener_orientation: [f32; 4],
    },
    /// One-shot positioned sound with an explicit hearing distance in metres.
    PlayAtRange {
        audio: Arc<DecodedAudio>,
        volume: f32,
        pitch: f32,
        emitter: [f32; 3],
        listener_position: [f32; 3],
        listener_orientation: [f32; 4],
        max_distance: f32,
    },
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

/// A looping sound plus the spatial track it plays on, when it has one.
struct LoopingSound {
    sound: StaticSoundHandle,
    track: Option<SpatialTrackHandle>,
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

/// Rotation for a listener that faces `forward` (kira listeners face -Z).
fn listener_orientation_from_forward(forward: Vec3) -> Quat {
    let forward = forward.normalize_or_zero();
    if forward.length_squared() < f32::EPSILON {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_arc(Vec3::NEG_Z, forward)
}

#[cfg(target_os = "linux")]
fn cpal_backend_settings() -> CpalBackendSettings {
    use kira::backend::cpal::cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    };

    // WSLg/ALSA tolerates xruns better with a larger buffer.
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
    listener: &mut ListenerHandle,
    loop_sound: &mut Option<LoopingSound>,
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
                    *loop_sound = Some(LoopingSound {
                        sound: handle,
                        track: None,
                    });
                }
            }
            Err(error) => log::error!("[audio] no se pudo reproducir: {error}"),
        },
        AudioCmd::PlayAt {
            audio,
            loop_,
            volume,
            pitch,
            emitter,
            listener_position,
            listener_orientation,
        } => {
            listener.set_position(listener_position, Tween::default());
            listener.set_orientation(listener_orientation, Tween::default());
            let builder = SpatialTrackBuilder::new().persist_until_sounds_finish(true);
            match manager.add_spatial_sub_track(&*listener, emitter, builder) {
                Ok(mut track) => match track.play(sound_data(&audio, loop_, volume, pitch)) {
                    Ok(sound) => {
                        if loop_ {
                            stop_loop(loop_sound);
                            *loop_sound = Some(LoopingSound {
                                sound,
                                track: Some(track),
                            });
                        }
                    }
                    Err(error) => log::error!("[audio] no se pudo reproducir: {error}"),
                },
                Err(error) => log::error!("[audio] no se pudo crear track espacial: {error}"),
            }
        }
        AudioCmd::PlayAtRange {
            audio,
            volume,
            pitch,
            emitter,
            listener_position,
            listener_orientation,
            max_distance,
        } => {
            listener.set_position(listener_position, Tween::default());
            listener.set_orientation(listener_orientation, Tween::default());
            let max_distance = if max_distance.is_finite() {
                max_distance.max(1.0)
            } else {
                100.0
            };
            let builder = SpatialTrackBuilder::new()
                .persist_until_sounds_finish(true)
                .distances((1.0_f32.min(max_distance), max_distance));
            match manager.add_spatial_sub_track(&*listener, emitter, builder) {
                Ok(mut track) => {
                    if let Err(error) = track.play(sound_data(&audio, false, volume, pitch)) {
                        log::error!("[audio] no se pudo reproducir: {error}");
                    }
                }
                Err(error) => log::error!("[audio] no se pudo crear track espacial: {error}"),
            }
        }
    }
}

/// Fades out the current looping sound instead of cutting it (avoids clicks).
fn stop_loop(loop_sound: &mut Option<LoopingSound>) {
    if let Some(LoopingSound { mut sound, track }) = loop_sound.take() {
        sound.stop(Tween::default());
        // The spatial track persists until the fade-out finishes.
        drop(track);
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
    let mut listener = match manager.add_listener([0.0f32; 3], [0.0f32, 0.0, 0.0, 1.0]) {
        Ok(listener) => listener,
        Err(e) => {
            log::error!("[audio] thread: no se pudo crear listener: {e}");
            return;
        }
    };

    let mut loop_sound: Option<LoopingSound> = None;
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
        handle_audio_cmd(&mut manager, &mut listener, &mut loop_sound, cmd);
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

    /// Plays `audio` at `emitter`, attenuating it against the camera as listener.
    pub fn play_audio_at_internal(&mut self, audio: Arc<DecodedAudio>, loop_: bool, emitter: Vec3) {
        self.play_audio_at_with_internal(audio, loop_, emitter, 1.0, 1.0);
    }

    pub fn play_audio_at_with_internal(
        &mut self,
        audio: Arc<DecodedAudio>,
        loop_: bool,
        emitter: Vec3,
        volume: f32,
        pitch: f32,
    ) {
        let Some(slot) = &self.audio_slot else {
            log::error!("[audio] thread de audio no disponible");
            return;
        };
        let listener_position = self.camera_world_position();
        let listener_orientation = listener_orientation_from_forward(self.camera.view_forward());
        send_audio(
            slot,
            AudioCmd::PlayAt {
                audio,
                loop_,
                volume,
                pitch,
                emitter: emitter.to_array(),
                listener_position: listener_position.to_array(),
                listener_orientation: listener_orientation.to_array(),
            },
        );
    }

    /// One-shot positioned sound that becomes inaudible at `max_distance`.
    pub fn play_audio_at_range_internal(
        &mut self,
        audio: Arc<DecodedAudio>,
        emitter: Vec3,
        volume: f32,
        pitch: f32,
        max_distance: f32,
    ) {
        let Some(slot) = &self.audio_slot else {
            log::error!("[audio] thread de audio no disponible");
            return;
        };
        let listener_position = self.camera_world_position();
        let listener_orientation = listener_orientation_from_forward(self.camera.view_forward());
        send_audio(
            slot,
            AudioCmd::PlayAtRange {
                audio,
                volume,
                pitch,
                emitter: emitter.to_array(),
                listener_position: listener_position.to_array(),
                listener_orientation: listener_orientation.to_array(),
                max_distance,
            },
        );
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

    fn mock_listener(manager: &mut AudioManager<MockBackend>) -> ListenerHandle {
        manager
            .add_listener([0.0f32; 3], [0.0f32, 0.0, 0.0, 1.0])
            .expect("listener")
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
    fn el_volumen_y_el_tono_llegan_a_la_configuracion() {
        let audio = decoded(vec![0.0; 4], 1);
        let settings = sound_data(&audio, false, 0.5, 1.5).settings;
        let expected = linear_gain_to_decibels(0.5);
        let kira::Value::Fixed(volume) = settings.volume else {
            panic!("fixed volume");
        };
        let kira::Value::Fixed(rate) = settings.playback_rate else {
            panic!("fixed playback rate");
        };
        assert!((volume.0 - expected.0).abs() < 1e-4);
        assert!((rate.0 - 1.5).abs() < 1e-4);
        assert_eq!(linear_gain_to_decibels(0.0).0, Decibels::SILENCE.0);
    }

    #[test]
    fn la_orientacion_del_listener_sigue_el_forward() {
        for forward in [Vec3::NEG_Z, Vec3::X, Vec3::new(1.0, 1.0, 0.0)] {
            let rotated = listener_orientation_from_forward(forward) * Vec3::NEG_Z;
            let expected = forward.normalize();
            assert!((rotated - expected).length() < 1e-4, "{forward:?}");
        }
        assert_eq!(
            listener_orientation_from_forward(Vec3::ZERO),
            Quat::IDENTITY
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
        let mut listener = mock_listener(&mut manager);
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut listener,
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
        assert_eq!(
            loop_sound.as_ref().unwrap().sound.state(),
            PlaybackState::Playing
        );

        handle_audio_cmd(&mut manager, &mut listener, &mut loop_sound, AudioCmd::Stop);
        assert!(loop_sound.is_none());
    }

    #[test]
    fn play_at_crea_un_track_espacial_y_lo_libera_al_parar() {
        let mut manager = mock_manager();
        let mut listener = mock_listener(&mut manager);
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut listener,
            &mut loop_sound,
            AudioCmd::PlayAt {
                audio: decoded(vec![0.0; 64], 1),
                loop_: true,
                volume: 1.0,
                pitch: 1.0,
                emitter: [10.0, 0.0, 0.0],
                listener_position: [0.0, 0.0, 0.0],
                listener_orientation: [0.0, 0.0, 0.0, 1.0],
            },
        );
        assert!(loop_sound.as_ref().is_some_and(|s| s.track.is_some()));
        advance(&mut manager);
        assert_eq!(
            loop_sound.as_ref().unwrap().sound.state(),
            PlaybackState::Playing
        );

        handle_audio_cmd(&mut manager, &mut listener, &mut loop_sound, AudioCmd::Stop);
        assert!(loop_sound.is_none());
    }

    #[test]
    fn play_at_de_un_disparo_no_se_guarda() {
        let mut manager = mock_manager();
        let mut listener = mock_listener(&mut manager);
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut listener,
            &mut loop_sound,
            AudioCmd::PlayAt {
                audio: decoded(vec![0.0; 64], 1),
                loop_: false,
                volume: 1.0,
                pitch: 1.0,
                emitter: [10.0, 0.0, 0.0],
                listener_position: [0.0, 0.0, 0.0],
                listener_orientation: [0.0, 0.0, 0.0, 1.0],
            },
        );
        assert!(loop_sound.is_none());
    }

    #[test]
    fn play_at_range_plays_once_with_its_hearing_distance() {
        let mut manager = mock_manager();
        let mut listener = mock_listener(&mut manager);
        let mut loop_sound = None;
        handle_audio_cmd(
            &mut manager,
            &mut listener,
            &mut loop_sound,
            AudioCmd::PlayAtRange {
                audio: decoded(vec![0.0; 64], 1),
                volume: 0.8,
                pitch: 1.1,
                emitter: [3.0, 0.0, 0.0],
                listener_position: [0.0, 0.0, 0.0],
                listener_orientation: [0.0, 0.0, 0.0, 1.0],
                max_distance: 12.0,
            },
        );
        assert!(loop_sound.is_none());
        advance(&mut manager);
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
