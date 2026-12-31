use std::sync::{Arc, Mutex};

use crate::scripting::i18n::ScriptI18nState;
use crate::scripting::interaction::InteractionState;
use crate::scripting::play_script_input::PlayScriptInput;
use crate::scripting::script_cmd::ScriptCmd;
use crate::scripting::script_state::GameState;
use crate::scripting::script_world::ScriptWorld;

/// Dirección XY estándar para una tecla de control (2D / side-scroller).
pub(super) fn control_key_move_dir(key: &str) -> (f32, f32) {
    match key {
        "A" | "D-LEFT" => (-1.0, 0.0),
        "D" | "D-RIGHT" => (1.0, 0.0),
        "W" | "D-UP" => (0.0, 1.0),
        "S" | "D-DOWN" => (0.0, -1.0),
        _ => (0.0, 0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptEngineProfile {
    Engine2d,
    Engine3d,
}

#[derive(Clone)]
pub struct ScriptApiContext {
    pub cmds: Arc<Mutex<Vec<ScriptCmd>>>,
    pub player_ui_active_screen: Arc<Mutex<Option<String>>>,
    pub graphics_texture_tier: Arc<Mutex<String>>,
    pub reflection_tier: Arc<Mutex<String>>,
    pub shadow_tier: Arc<Mutex<String>>,
    pub reflection_mode: Arc<Mutex<String>>,
    pub vsync_enabled: Arc<Mutex<bool>>,
    pub taa_enabled: Arc<Mutex<bool>>,
    /// ¿Hay un menú UI abierto en play?
    pub ui_menu_open: Arc<Mutex<bool>>,
    /// Sounds of the open menu by target (`button:<id>` / `screen:<id>`) and slot.
    pub ui_menu_sounds: Arc<Mutex<std::collections::HashMap<(String, String), String>>>,
    /// Slot numbers of the elements of the open menu (`element id -> slot`).
    pub ui_menu_slots: Arc<Mutex<std::collections::HashMap<u32, u32>>>,
    /// Vida actual por `key` de barra de vida (readback para `engine.life`).
    pub life_values: Arc<Mutex<std::collections::HashMap<String, f32>>>,
    /// Tecla del binding activo en scripts de control 2D (`move_control`).
    pub control_binding_key: Arc<Mutex<String>>,
    /// Input de juego (ratón / cruceta) para scripts de control en play.
    pub play_input: Arc<Mutex<PlayScriptInput>>,
    /// Estado de interacción (objetivo bajo la mira y pulsación), writable por el motor.
    pub interaction: Arc<Mutex<InteractionState>>,
    /// Ids vivos de emisores de partículas, writable por el motor (solo 3D).
    pub particle_emitters: Arc<Mutex<Vec<u64>>>,
    /// Parameter map of each live emitter, published for `engine.get_particle_emitter`.
    pub particle_emitter_params: Arc<Mutex<std::collections::HashMap<u64, serde_json::Value>>>,
    /// Default parameter map per material wire name, published by the engine so
    /// an emitter added earlier in the same script can already be queried.
    pub particle_emitter_defaults: Arc<Mutex<std::collections::HashMap<String, serde_json::Value>>>,
    /// Catálogos y selección de idioma compartidos por todas las funciones Rhai.
    pub i18n: Arc<Mutex<ScriptI18nState>>,
    /// Footstep mix published by the 3D engine for `engine.footstep_settings`.
    pub footstep_settings: Arc<Mutex<crate::footsteps::FootstepSettings>>,
    /// Entity names and positions, writable by the engine.
    pub world: Arc<Mutex<ScriptWorld>>,
    /// Variables and inventory of the play session.
    pub game: Arc<Mutex<GameState>>,
    /// Item catalog of the project: item id -> display name.
    pub item_names: Arc<Mutex<std::collections::HashMap<String, String>>>,
    pub profile: ScriptEngineProfile,
}

impl ScriptApiContext {
    pub fn new(profile: ScriptEngineProfile) -> Self {
        Self {
            cmds: Arc::new(Mutex::new(Vec::new())),
            player_ui_active_screen: Arc::new(Mutex::new(None)),
            graphics_texture_tier: Arc::new(Mutex::new("low".to_string())),
            reflection_tier: Arc::new(Mutex::new("off".to_string())),
            shadow_tier: Arc::new(Mutex::new("low".to_string())),
            reflection_mode: Arc::new(Mutex::new("off".to_string())),
            vsync_enabled: Arc::new(Mutex::new(true)),
            taa_enabled: Arc::new(Mutex::new(false)),
            ui_menu_open: Arc::new(Mutex::new(false)),
            ui_menu_sounds: Default::default(),
            ui_menu_slots: Default::default(),
            life_values: Arc::new(Mutex::new(std::collections::HashMap::new())),
            control_binding_key: Arc::new(Mutex::new(String::new())),
            play_input: Arc::new(Mutex::new(PlayScriptInput::default())),
            interaction: Arc::new(Mutex::new(InteractionState::default())),
            particle_emitters: Arc::new(Mutex::new(Vec::new())),
            particle_emitter_params: Arc::new(Mutex::new(std::collections::HashMap::new())),
            particle_emitter_defaults: Arc::new(Mutex::new(std::collections::HashMap::new())),
            i18n: Arc::new(Mutex::new(ScriptI18nState::default())),
            footstep_settings: Arc::new(Mutex::new(crate::footsteps::FootstepSettings::default())),
            world: Arc::new(Mutex::new(ScriptWorld::default())),
            game: Arc::new(Mutex::new(GameState::default())),
            item_names: Arc::new(Mutex::new(std::collections::HashMap::new())),
            profile,
        }
    }

    pub fn drain_cmds(&self) -> Vec<ScriptCmd> {
        self.cmds
            .lock()
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default()
    }

    pub(in crate::scripting) fn push(&self, cmd: ScriptCmd) {
        if let Ok(mut g) = self.cmds.lock() {
            g.push(cmd);
        }
    }
}
