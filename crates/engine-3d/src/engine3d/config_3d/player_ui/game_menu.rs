//! 3D side of the game menu: what each setting reads and changes.

use rai_engine_core::i18n::LocaleId;
use rai_engine_core::i18n_runtime::I18nRuntime;
use rai_engine_core::player_ui::PlayerUiButton;
pub use rai_engine_core::player_ui::game_menu::GameMenu;
use rai_engine_core::player_ui::game_menu::{
    GameMenuHost, MENU_CLIP_MAX_SECONDS, MenuClip, MenuPlatform, MenuSetting, flag_value,
    stored_setting_value,
};
use rodio::Source as _;

use crate::engine3d::config_3d::reflection_graphics::{ReflectionMode, ReflectionTier};
use crate::engine3d::config_3d::shadow_graphics::ShadowTier;
use crate::engine3d::config_3d::texture_graphics::TextureGraphicsTier;
use crate::engine3d::engine::State;
use crate::engine3d::engine::audio::DecodedAudio;
use crate::engine3d::engine_command::{EngineCommand, EngineCommand3dOnly, RenderingCommand};

/// `(shadows, textures, reflections, reflection tier, antialiasing)` of a preset.
fn preset(
    quality: &str,
) -> Option<(
    ShadowTier,
    TextureGraphicsTier,
    ReflectionMode,
    ReflectionTier,
    bool,
)> {
    let shadows = ShadowTier::from_wire(quality)?;
    let textures = TextureGraphicsTier::from_wire(quality)?;
    let (mode, tier, taa) = match quality {
        "low" => (ReflectionMode::Off, ReflectionTier::Off, false),
        "medium" => (ReflectionMode::Ssr, ReflectionTier::Medium, true),
        _ => (ReflectionMode::Ssr, ReflectionTier::High, true),
    };
    Some((shadows, textures, mode, tier, taa))
}

impl GameMenuHost for State {
    fn menu_state(&self) -> &GameMenu {
        &self.game_menu
    }

    fn menu_state_mut(&mut self) -> &mut GameMenu {
        &mut self.game_menu
    }

    fn menu_platform(&self) -> MenuPlatform {
        MenuPlatform {
            embedded: self.embedded,
            mobile: cfg!(target_os = "android"),
            ray_tracing: self.vulkan.hw_rt(),
            languages: self.menu_languages().len(),
            flat: false,
            unused_keys: 0,
        }
    }

    fn menu_i18n(&self) -> &I18nRuntime {
        &self.i18n
    }

    fn menu_screen_key(&self) -> Option<String> {
        self.active_ui_menu_key()
    }

    fn menu_buttons(&self, screen_key: &str) -> &[PlayerUiButton] {
        self.player_ui_buttons
            .get(screen_key)
            .map_or(&[], Vec::as_slice)
    }

    fn menu_focused_id(&self) -> Option<u32> {
        self.player_ui_menu_focused_id
    }

    fn set_menu_focused_id(&mut self, id: u32) {
        self.player_ui_menu_focused_id = Some(id);
    }

    fn move_menu_focus(&mut self, delta: i32) {
        self.focus_ui_menu_button(delta);
    }

    fn selected_menu_button(&self) -> Option<u32> {
        self.player_ui_selected_button_id
    }

    fn editing_menu(&self) -> bool {
        self.player_ui_edit_active
    }

    fn menu_replaying(&self) -> bool {
        self.play_scenes.replaying()
    }

    fn play_sound_clip(
        &mut self,
        samples: Vec<f32>,
        channels: u16,
        sample_rate: u32,
        volume: f32,
        pitch: f32,
        emitter: Option<[f32; 3]>,
    ) {
        let audio = std::sync::Arc::new(DecodedAudio {
            samples,
            channels,
            sample_rate,
        });
        match emitter {
            Some(emitter) => self.play_audio_at_with_internal(
                audio,
                false,
                glam::Vec3::from_array(emitter),
                volume,
                pitch,
            ),
            None => self.play_audio_with_internal(audio, false, volume, pitch),
        }
    }

    fn load_project_clip(&self, id: &str) -> Option<MenuClip> {
        let (path, _) = self.sound_store.get(id)?;
        let clip = decode_project_clip(id, path);
        if clip.is_none() {
            log::warn!("[menu] no se pudo decodificar {path}");
        }
        clip
    }

    fn decode_builtin_clip(&self, id: &str, bytes: &'static [u8]) -> Option<MenuClip> {
        let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes)).ok()?;
        let channels = decoder.channels().get();
        let sample_rate = decoder.sample_rate().get();
        let limit = sample_rate as usize * usize::from(channels) * MENU_CLIP_MAX_SECONDS;
        Some(MenuClip {
            id: id.to_string(),
            path: String::new(),
            samples: decoder.take(limit).collect(),
            channels,
            sample_rate,
        })
    }

    fn redraw_menu(&mut self) {
        self.rebuild_player_ui_overlay();
    }

    fn resume_game(&mut self) {
        self.close_ui_menu();
    }

    fn dismiss_menu(&mut self) {
        self.dismiss_ui_menu();
    }

    fn restart_level(&mut self) {
        self.play_scenes.restart_requested = true;
    }

    fn apply_preset(&mut self, setting: MenuSetting, value: &str) -> bool {
        if setting != MenuSetting::Quality {
            return false;
        }
        if let Some((shadows, textures, mode, tier, taa)) = preset(value) {
            self.set_player_setting(MenuSetting::Shadows, shadows.wire());
            self.set_player_setting(MenuSetting::Textures, textures.wire());
            self.set_player_setting(MenuSetting::Reflections, mode.wire());
            self.set_player_setting(MenuSetting::Antialiasing, &flag_value(taa));
            self.set_reflection_tier(tier);
        }
        true
    }

    fn setting_value(&self, setting: MenuSetting) -> String {
        let stored = self.game_menu.settings.get(setting).map(str::to_string);
        match setting {
            MenuSetting::Quality => {
                let current = (
                    self.shadow_tier,
                    self.setting_value(MenuSetting::Textures),
                    self.reflection_mode,
                    self.taa_enabled,
                );
                ["low", "medium", "high", "ultra"]
                    .into_iter()
                    .find(|quality| {
                        preset(quality).is_some_and(|(shadows, textures, mode, _, taa)| {
                            current.0 == shadows
                                && current.1 == textures.wire()
                                && current.2 == mode
                                && current.3 == taa
                        })
                    })
                    .unwrap_or("custom")
                    .to_string()
            }
            // A tier change may still be queued behind texture work.
            MenuSetting::Textures => {
                stored.unwrap_or_else(|| self.graphics_texture_tier.wire().to_string())
            }
            MenuSetting::Shadows => self.shadow_tier.wire().to_string(),
            MenuSetting::Reflections => self.reflection_mode.wire().to_string(),
            MenuSetting::Antialiasing => flag_value(self.taa_enabled),
            MenuSetting::FpsLimit => self.target_fps.to_string(),
            MenuSetting::Vsync => flag_value(self.vsync_enabled),
            MenuSetting::Fullscreen => flag_value(self.window.fullscreen().is_some()),
            MenuSetting::Fov => format!("{:.0}", self.camera.fov_y.to_degrees()),
            MenuSetting::Language => self.i18n.active_language().to_string(),
            setting => stored_setting_value(&self.game_menu.settings, setting),
        }
    }

    fn apply_setting(&mut self, setting: MenuSetting, value: &str) {
        let on = value == "on";
        match setting {
            MenuSetting::Textures => {
                if let Some(tier) = TextureGraphicsTier::from_wire(value) {
                    self.handle_command(EngineCommand::Only3d(EngineCommand3dOnly::Rendering(
                        RenderingCommand::SetGraphicsTextureTier {
                            tier: tier.wire().to_string(),
                        },
                    )));
                }
            }
            MenuSetting::Shadows => {
                if let Some(tier) = ShadowTier::from_wire(value) {
                    self.set_shadow_tier(tier);
                }
            }
            MenuSetting::Reflections => {
                if let Some(mode) = ReflectionMode::from_wire(value) {
                    self.set_reflection_mode(mode);
                    if mode != ReflectionMode::Off && self.reflection_tier == ReflectionTier::Off {
                        self.set_reflection_tier(ReflectionTier::Medium);
                    }
                }
            }
            MenuSetting::Antialiasing => self.set_taa(on, None, None),
            MenuSetting::FpsLimit => {
                if let Ok(fps) = value.parse::<u64>() {
                    self.target_fps = fps.min(1000);
                }
            }
            MenuSetting::Vsync => self.set_vsync(on),
            MenuSetting::Fullscreen => {
                if self.menu_platform().embedded {
                    return;
                }
                self.window
                    .set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
            }
            MenuSetting::MasterVolume => {
                if let Ok(percent) = value.parse::<u8>() {
                    self.set_master_volume(f32::from(percent.min(100)) / 100.0);
                }
            }
            MenuSetting::Fov => {
                if let Ok(degrees) = value.parse::<f32>()
                    && degrees.is_finite()
                {
                    self.camera.fov_y = degrees.clamp(30.0, 85.0).to_radians();
                }
            }
            MenuSetting::Language => {
                if let Ok(language) = LocaleId::parse(value) {
                    self.set_active_language(language.clone());
                    self.set_formatting_locale(language);
                }
            }
            // Read where they are used.
            _ => {}
        }
    }
}

impl State {
    /// Multipliers for the look deltas: `(horizontal, vertical)`.
    pub(crate) fn look_scale(&self) -> (f32, f32) {
        let sensitivity = self
            .game_menu
            .settings
            .get(MenuSetting::Sensitivity)
            .and_then(|value| value.parse::<f32>().ok())
            .map_or(1.0, |percent| (percent / 100.0).clamp(0.1, 4.0));
        let invert = self.game_menu.settings.get(MenuSetting::InvertY) == Some("on");
        (sensitivity, if invert { -sensitivity } else { sensitivity })
    }
}

/// Decodes a project sound a menu or a script plays.
fn decode_project_clip(id: &str, path: &str) -> Option<MenuClip> {
    let file = std::fs::File::open(path).ok()?;
    let decoder = rodio::Decoder::new(std::io::BufReader::new(file)).ok()?;
    let channels = decoder.channels().get();
    let sample_rate = decoder.sample_rate().get();
    let limit = sample_rate as usize * usize::from(channels) * MENU_CLIP_MAX_SECONDS;
    Some(MenuClip {
        id: id.to_string(),
        path: path.to_string(),
        samples: decoder.take(limit).collect(),
        channels,
        sample_rate,
    })
}

impl State {
    pub(crate) fn preview_builtin_sound(&mut self, id: &str) {
        if !self.play_builtin_sound(id, 1.0, 1.0, None) {
            log::warn!("[audio] sonido integrado desconocido: {id}");
        }
    }
}
