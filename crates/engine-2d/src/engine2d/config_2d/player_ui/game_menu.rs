//! 2D side of the game menu: what each setting reads and changes, and the
//! level restart.

use rai_engine_core::i18n::LocaleId;
use rai_engine_core::i18n_runtime::I18nRuntime;
use rai_engine_core::player_ui::PlayerUiButton;
use rai_engine_core::player_ui::game_menu::{
    GameMenu, GameMenuHost, KeyAction, MENU_CLIP_MAX_SECONDS, MenuClip, MenuPlatform, MenuSetting,
    flag_value, stored_setting_value,
};
use rodio::Source as _;

use crate::engine2d::ecs::Transform;
use crate::engine2d::engine::{DecodedAudio, State};

impl State {
    /// Movement keys no control script of the project listens to.
    fn unused_menu_keys(&self) -> u16 {
        KeyAction::ALL.into_iter().fold(0, |unused, action| {
            let used = self.control_bindings_by_entity.values().any(|bindings| {
                bindings
                    .keyboard_mouse
                    .keys()
                    .any(|key| key.eq_ignore_ascii_case(action.game_key()))
            });
            if used {
                unused
            } else {
                unused | (1 << action as u8)
            }
        })
    }

    /// Puts every entity, the life and the script state back to how play began.
    pub(crate) fn restart_play_level(&mut self) {
        if !self.preview_playing {
            return;
        }
        self.clear_active_projectiles();
        self.stop_audio_internal();
        self.pending_slides.clear();
        self.blocked_on_keep_horizontal.clear();
        self.execution_overlaps.clear();
        for entity_id in std::mem::take(&mut self.active_animations).into_keys() {
            self.script_engine.detach_animation_scripts(entity_id);
        }
        self.anim_saved_transforms.clear();
        self.anim_overrides.clear();
        self.visual_offsets.clear();
        self.entity_facing_right.clear();
        for (id, start) in self.play_start.clone() {
            if let Some(transform) = self.world.get_mut::<Transform>(id) {
                *transform = start;
                self.sync_physics_2d_body_from_transform(id);
            }
        }

        self.script_hud.end_play(
            &mut self.player_ui_buttons,
            &mut self.player_ui_text_boxes,
            &mut self.player_ui_images,
        );
        self.script_hud.begin_play(
            &self.player_ui_buttons,
            &self.player_ui_text_boxes,
            &self.player_ui_images,
        );
        self.script_engine.reset_game_state();
        self.script_engine.reset_scene_play_state();
        self.script_engine.clear_control_script_cache();
        self.reset_player_life();
        self.apply_player_ui_play_hud(true);
        self.run_scene_script_on_play_start();
        self.play_default_animations();
    }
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
            ray_tracing: false,
            languages: self.menu_languages().len(),
            flat: true,
            unused_keys: self.unused_menu_keys(),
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

    fn setting_value(&self, setting: MenuSetting) -> String {
        match setting {
            MenuSetting::FpsLimit => self.target_fps.to_string(),
            MenuSetting::Vsync => flag_value(self.vsync_enabled),
            MenuSetting::Fullscreen => flag_value(self.window.fullscreen().is_some()),
            MenuSetting::Language => self.i18n.active_language().to_string(),
            setting => stored_setting_value(&self.game_menu.settings, setting),
        }
    }

    fn apply_setting(&mut self, setting: MenuSetting, value: &str) {
        let on = value == "on";
        match setting {
            MenuSetting::FpsLimit => {
                if let Ok(fps) = value.parse::<u64>() {
                    self.target_fps = fps.min(1000);
                }
            }
            MenuSetting::Vsync => self.set_vsync(on),
            MenuSetting::Fullscreen => {
                if !self.embedded {
                    self.window
                        .set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
                }
            }
            MenuSetting::MasterVolume => {
                if let Ok(percent) = value.parse::<u8>() {
                    self.set_master_volume(f32::from(percent.min(100)) / 100.0);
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

    fn play_sound_clip(
        &mut self,
        samples: Vec<f32>,
        channels: u16,
        sample_rate: u32,
        volume: f32,
        pitch: f32,
        _emitter: Option<[f32; 3]>,
    ) {
        let audio = std::sync::Arc::new(DecodedAudio {
            samples,
            channels,
            sample_rate,
        });
        self.play_audio_with_internal(audio, false, volume, pitch);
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
        self.game_menu.restart_requested = true;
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
