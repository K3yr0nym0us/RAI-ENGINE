//! Ajustes de mundo de la escena activa (barra lateral derecha).
//!
//! El motor es la fuente de verdad: al arrancar/cambiar de escena se pide un
//! `export_save_snapshot` y se leen sus `world`. Cada control envía el comando
//! `set_*` correspondiente y actualiza el estado de forma optimista.

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl TextureTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            // Ausente o ilegible: se arranca en el tier más bajo.
            _ => Self::Low,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectionTier {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl ReflectionTier {
    /// Tiers de la fila de botones: el on/off lo manda el switch, no un botón Off.
    pub const SELECTABLE: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "low" => Self::Low,
            "medium" | "medio" => Self::Medium,
            "high" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowTier {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl ShadowTier {
    pub const ALL: [Self; 5] = [Self::Off, Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "off" | "apagado" => Self::Off,
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsaaTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl MsaaTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }

    /// Muestras que pide el tier antes del clamp del adaptador.
    pub fn desired_sample_count(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 4,
            Self::Ultra => 8,
        }
    }
}

/// Nivel de SSAA (supersampling) del editor. Mismas muestras lógicas que MSAA (1/2/4/8), pero
/// la escala lineal de render es `sqrt(muestras)` (1×, √2×, 2×, √8×).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsaaTier {
    Low,
    Medium,
    High,
    Ultra,
}

impl SsaaTier {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "medium" | "medio" => Self::Medium,
            "high" | "alto" => Self::High,
            "ultra" => Self::Ultra,
            _ => Self::Low,
        }
    }

    /// Muestras lógicas pedidas por el tier antes del clamp del adaptador.
    pub fn desired_samples(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 4,
            Self::Ultra => 8,
        }
    }

    /// Escala lineal de supersampling derivada de las muestras lógicas.
    pub fn desired_scale(self) -> f32 {
        (self.desired_samples() as f32).sqrt()
    }
}

/// Vistas de depuración de reflejos (mismas claves que el motor).
pub const REFLECTION_DEBUG_VIEWS: [(&str, &str); 13] = [
    ("final", "Final"),
    ("ssr_debug", "SSR debug"),
    ("rt_debug", "RT debug"),
    ("ssr_miss_green", "SSR miss (verde)"),
    ("ssr_exit_reason", "SSR motivo de salida"),
    ("ssr_vector_rgb", "SSR vector RGB"),
    ("ssr_hit_class", "SSR clase de impacto"),
    ("ssr_path_px", "SSR recorrido (px)"),
    ("ssr_march_refl_dir", "SSR dirección reflejada"),
    ("ssr_hit_uv", "SSR UV de impacto"),
    ("ssr_hit_sample_color", "SSR color muestreado"),
    ("ssr_proj_depth_delta", "SSR delta de profundidad"),
    ("ssr_ray_overlay", "SSR overlay de rayos"),
];

pub fn normalize_debug_view(value: &str) -> &'static str {
    let value = value.trim().to_lowercase();
    REFLECTION_DEBUG_VIEWS
        .iter()
        .map(|(key, _)| *key)
        .find(|key| *key == value)
        .unwrap_or("final")
}

/// Cámara del editor 2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2d {
    pub x: f32,
    pub y: f32,
    pub half_h: f32,
}

/// Valores de la escena activa que edita la barra derecha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldSettings {
    pub world_width: f32,
    pub world_height: f32,
    pub world_depth: f32,
    pub world_radius: f32,
    /// Centro XZ de la huella (el mundo puede crecer por una cara sin recentrarse).
    pub world_center_x: f32,
    pub world_center_z: f32,
    /// Extensión de cada cara desde el origen (m).
    pub north: f32,
    pub south: f32,
    pub east: f32,
    pub west: f32,
    pub grid_visible: bool,
    pub grid_cell_size: f32,
    pub gravity: f32,
    /// `0` = «Sin límite»: la UI lo muestra como ilimitado, pero el bucle se acota
    /// al refresco del monitor actual para no renderizar frames que no se muestran.
    pub target_fps: u32,
    pub light_ambient: f32,
    pub light_intensity: f32,
    pub shadow_darkness: f32,
    /// Ciclo día/noche activo (el sol orbita automáticamente el cielo).
    pub sun_cycle_enabled: bool,
    /// Cardinal por el que sale el sol: east / north / west / south.
    pub sun_rise_cardinal: &'static str,
    /// Duración del día en unidades UI (1000 = 1 hora).
    pub sun_cycle_day: f32,
    /// Duración de la noche en unidades UI (1000 = 1 hora).
    pub sun_cycle_night: f32,
    /// Fase del ciclo [0,1), sincronizada desde el motor.
    pub sun_cycle_phase: f32,
    pub graphics_texture_tier: TextureTier,
    /// Último tier pedido desde el selector que el motor aún no confirmó. La
    /// pastilla sigue mostrando `graphics_texture_tier` hasta que llega
    /// `graphics_texture_tier_changed`.
    pub texture_tier_pending: Option<TextureTier>,
    /// `Some((aplicados, total))` mientras el motor re-sube texturas al cambiar
    /// de tier; `None` cuando el control está libre.
    pub texture_tier_apply: Option<(u32, u32)>,
    pub texture_detail_distance: f32,
    pub reflection_tier: ReflectionTier,
    pub reflection_tier_effective: Option<ReflectionTier>,
    /// Sistema activo: off / ssr / rt (mutuamente excluyentes).
    pub reflection_mode: &'static str,
    /// Tier de RTX.
    pub rt_tier: ReflectionTier,
    pub reflection_raytracing: bool,
    pub reflection_probes: bool,
    pub reflection_debug_view: &'static str,
    pub shadow_tier: ShadowTier,
    pub msaa_tier: MsaaTier,
    /// Muestras efectivas que confirmó el motor para `msaa_tier` (puede ser menor que el tier
    /// si el adaptador recorta, p. ej. Ultra 8× → 4×).
    pub msaa_sample_count: u32,
    pub ssaa_tier: SsaaTier,
    /// Escala de supersampling efectiva confirmada por el motor (puede ser menor que la pedida
    /// si el viewport no cabe en el límite de imagen del adaptador).
    pub ssaa_scale: f32,
    pub taa_enabled: bool,
    pub taa_blend: f32,
    pub taa_jitter_scale: f32,
    /// LOD de mallas GLB por distancia (selección en 3 niveles).
    pub model_lod_enabled: bool,
    /// Distancia (m) desde la que una entidad usa su variante LOD1.
    pub model_lod1_distance: f32,
    /// Distancia (m) desde la que una entidad usa su variante LOD2.
    pub model_lod2_distance: f32,
    /// Cámara del editor 2D (`None` en 3D o si el motor aún no la reportó).
    pub camera2d: Option<Camera2d>,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            world_width: 100.0,
            world_height: 50.0,
            world_depth: 100.0,
            world_radius: 50.0,
            world_center_x: 0.0,
            world_center_z: 0.0,
            north: 50.0,
            south: 50.0,
            east: 50.0,
            west: 50.0,
            grid_visible: true,
            grid_cell_size: 1.0,
            gravity: 15.0,
            target_fps: 0,
            light_ambient: 0.06,
            light_intensity: 1.0,
            shadow_darkness: 0.9,
            sun_cycle_enabled: true,
            sun_rise_cardinal: "east",
            sun_cycle_day: rai_engine_3d::config_3d::directional_light::SUN_CYCLE_DEFAULT_UI_VALUE,
            sun_cycle_night:
                rai_engine_3d::config_3d::directional_light::SUN_CYCLE_DEFAULT_UI_VALUE,
            sun_cycle_phase: 0.0,
            graphics_texture_tier: TextureTier::Low,
            texture_tier_pending: None,
            texture_tier_apply: None,
            texture_detail_distance: 10.0,
            reflection_tier: ReflectionTier::Off,
            reflection_tier_effective: None,
            reflection_mode: "off",
            rt_tier: ReflectionTier::Low,
            reflection_raytracing: false,
            reflection_probes: false,
            reflection_debug_view: "final",
            shadow_tier: ShadowTier::Low,
            msaa_tier: MsaaTier::Low,
            msaa_sample_count: 1,
            ssaa_tier: SsaaTier::Low,
            ssaa_scale: 1.0,
            taa_enabled: false,
            taa_blend: 0.2,
            taa_jitter_scale: 1.0,
            model_lod_enabled: rai_engine_3d::DEFAULT_MODEL_LOD_ENABLED,
            model_lod1_distance: rai_engine_3d::DEFAULT_MODEL_LOD1_DISTANCE_M,
            model_lod2_distance: rai_engine_3d::DEFAULT_MODEL_LOD2_DISTANCE_M,
            camera2d: None,
        }
    }
}

impl WorldSettings {
    /// Recalcula las caras desde ancho/largo/centro (carga de `.save`).
    pub fn sync_faces_from_box(&mut self) {
        let min_face = rai_engine_3d::MIN_WORLD_FACE_3D;
        let max_face = rai_engine_3d::MAX_WORLD_FACE_3D;
        let half_w = (self.world_width * 0.5).max(min_face);
        let half_d = (self.world_depth * 0.5).max(min_face);
        self.north = (half_d - self.world_center_z).clamp(min_face, max_face);
        self.south = (half_d + self.world_center_z).clamp(min_face, max_face);
        self.east = (half_w + self.world_center_x).clamp(min_face, max_face);
        self.west = (half_w - self.world_center_x).clamp(min_face, max_face);
        self.refresh_box_from_faces();
    }

    /// Fija las cuatro caras (la opuesta no se mueve) y deriva ancho/largo/centro.
    pub fn set_faces(&mut self, north: f32, south: f32, east: f32, west: f32) {
        let min_face = rai_engine_3d::MIN_WORLD_FACE_3D;
        let max_face = rai_engine_3d::MAX_WORLD_FACE_3D;
        self.north = north.clamp(min_face, max_face);
        self.south = south.clamp(min_face, max_face);
        self.east = east.clamp(min_face, max_face);
        self.west = west.clamp(min_face, max_face);
        self.refresh_box_from_faces();
    }

    fn refresh_box_from_faces(&mut self) {
        self.world_width = self.east + self.west;
        self.world_depth = self.north + self.south;
        self.world_center_x = (self.east - self.west) * 0.5;
        self.world_center_z = (self.south - self.north) * 0.5;
        self.world_radius = self.world_width.max(self.world_depth) * 0.5;
    }

    /// Lee `world` del evento `project_loaded_3d` (claves camelCase).
    pub fn apply_loaded_world(&mut self, world: &Value) {
        if let Some(value) = number(world, "worldWidth") {
            self.world_width = value as f32;
        }
        if let Some(value) = number(world, "worldHeight") {
            self.world_height = value as f32;
        }
        if let Some(value) = number(world, "worldDepth") {
            self.world_depth = value as f32;
        }
        if let Some(value) = number(world, "worldRadius") {
            self.world_radius = value as f32;
        }
        if let Some(value) = number(world, "worldCenterX") {
            self.world_center_x = value as f32;
        }
        if let Some(value) = number(world, "worldCenterZ") {
            self.world_center_z = value as f32;
        }
        if let Some(value) = boolean(world, "sunCycleEnabled") {
            self.sun_cycle_enabled = value;
        }
        if let Some(value) = world.get("sunRiseCardinal").and_then(Value::as_str) {
            self.sun_rise_cardinal = sun_cardinal(value);
        }
        if let Some(value) = number(world, "sunCycleDay") {
            self.sun_cycle_day = value as f32;
        }
        if let Some(value) = number(world, "sunCycleNight") {
            self.sun_cycle_night = value as f32;
        }
        if let Some(value) = number(world, "sunCyclePhase") {
            self.sun_cycle_phase = value as f32;
        }
        if let Some(value) = world.get("reflectionTier").and_then(Value::as_str) {
            self.reflection_tier = ReflectionTier::parse(value);
        }
        if let Some(value) = world.get("reflectionMode").and_then(Value::as_str) {
            self.reflection_mode = match value {
                "ssr" => "ssr",
                "rt" => "rt",
                _ => "off",
            };
        }
        if let Some(value) = world.get("rtTier").and_then(Value::as_str) {
            self.rt_tier = ReflectionTier::parse(value);
        }
        self.sync_faces_from_box();
    }

    /// Lee `scene.world` del snapshot del motor.
    pub fn apply_snapshot(&mut self, scene: &Value) {
        let Some(world) = scene.get("world") else {
            return;
        };

        if let Some(value) = number(world, "world_width") {
            self.world_width = value as f32;
        }
        if let Some(value) = number(world, "world_height") {
            self.world_height = value as f32;
        }
        if let Some(value) = number(world, "world_depth") {
            self.world_depth = value as f32;
        }
        if let Some(value) = number(world, "world_radius") {
            self.world_radius = value as f32;
        }
        if let Some(value) = number(world, "world_center_x") {
            self.world_center_x = value as f32;
        }
        if let Some(value) = number(world, "world_center_z") {
            self.world_center_z = value as f32;
        }
        self.sync_faces_from_box();
        if let Some(value) = boolean(world, "grid_visible") {
            self.grid_visible = value;
        }
        if let Some(value) = number(world, "grid_cell_size") {
            self.grid_cell_size = value as f32;
        }
        if let Some(value) = number(world, "gravity") {
            self.gravity = value as f32;
        }
        if let Some(value) = world.get("target_fps").and_then(Value::as_u64) {
            self.target_fps = value as u32;
        }
        if let Some(value) = number(world, "light_ambient") {
            self.light_ambient = value as f32;
        }
        if let Some(value) = number(world, "light_intensity") {
            self.light_intensity = value as f32;
        }
        if let Some(value) = number(world, "shadow_darkness") {
            self.shadow_darkness = (value as f32).clamp(
                rai_engine_3d::SHADOW_DARKNESS_MIN,
                rai_engine_3d::SHADOW_DARKNESS_MAX,
            );
        }
        if let Some(value) = boolean(world, "sun_cycle_enabled") {
            self.sun_cycle_enabled = value;
        }
        if let Some(value) = world.get("sun_rise_cardinal").and_then(Value::as_str) {
            self.sun_rise_cardinal = sun_cardinal(value);
        }
        if let Some(value) = number(world, "sun_cycle_day") {
            self.sun_cycle_day = value as f32;
        }
        if let Some(value) = number(world, "sun_cycle_night") {
            self.sun_cycle_night = value as f32;
        }
        if let Some(value) = number(world, "sun_cycle_phase") {
            self.sun_cycle_phase = value as f32;
        }
        if let Some(value) = world.get("graphics_texture_tier").and_then(Value::as_str) {
            self.graphics_texture_tier = TextureTier::parse(value);
        }
        if let Some(value) = number(world, "texture_detail_distance_m") {
            self.texture_detail_distance = value as f32;
        }
        if let Some(value) = world.get("reflection_tier").and_then(Value::as_str) {
            self.reflection_tier = ReflectionTier::parse(value);
        }
        if let Some(value) = world.get("reflection_mode").and_then(Value::as_str) {
            self.reflection_mode = match value {
                "ssr" => "ssr",
                "rt" => "rt",
                _ => "off",
            };
        }
        if let Some(value) = world.get("rt_tier").and_then(Value::as_str) {
            self.rt_tier = ReflectionTier::parse(value);
        }
        if let Some(value) = boolean(world, "reflection_raytracing") {
            self.reflection_raytracing = value;
        }
        if let Some(value) = boolean(world, "reflection_probes") {
            self.reflection_probes = value;
        }
        if let Some(value) = world.get("shadow_tier").and_then(Value::as_str) {
            self.shadow_tier = ShadowTier::parse(value);
        }
        if let Some(value) = world.get("msaa_tier").and_then(Value::as_str) {
            self.msaa_tier = MsaaTier::parse(value);
        }
        if let Some(value) = world.get("ssaa_tier").and_then(Value::as_str) {
            self.ssaa_tier = SsaaTier::parse(value);
        }
        if let Some(value) = boolean(world, "taa_enabled") {
            self.taa_enabled = value;
        }
        if let Some(value) = number(world, "taa_blend") {
            self.taa_blend = value as f32;
        }
        if let Some(value) = number(world, "taa_jitter_scale") {
            self.taa_jitter_scale = value as f32;
        }
        if let Some(value) = boolean(world, "model_lod_enabled") {
            self.model_lod_enabled = value;
        }
        if let Some(value) = number(world, "model_lod1_distance_m") {
            self.model_lod1_distance = value as f32;
        }
        if let Some(value) = number(world, "model_lod2_distance_m") {
            self.model_lod2_distance = value as f32;
        }

        self.camera2d = scene.get("camera2d").and_then(|camera| {
            Some(Camera2d {
                x: number(camera, "x")? as f32,
                y: number(camera, "y")? as f32,
                half_h: number(camera, "half_h")? as f32,
            })
        });
    }

    /// Aplica un `engine_command` que React envió al motor, para mantener la UI
    /// de egui sincronizada cuando se edita desde la UI React.
    pub fn apply_command(&mut self, command: &Value) {
        let name = command.get("cmd").and_then(Value::as_str).unwrap_or("");
        match name {
            "set_world_bounds" => {
                if let Some(north) = number(command, "north").map(|value| value as f32) {
                    let south = number(command, "south")
                        .map(|value| value as f32)
                        .unwrap_or(self.south);
                    let east = number(command, "east")
                        .map(|value| value as f32)
                        .unwrap_or(self.east);
                    let west = number(command, "west")
                        .map(|value| value as f32)
                        .unwrap_or(self.west);
                    self.set_faces(north, south, east, west);
                }
            }
            "set_world_size" => {
                if let Some(value) = number(command, "width") {
                    self.world_width = value as f32;
                }
                if let Some(value) = number(command, "height") {
                    self.world_height = value as f32;
                }
                if let Some(value) = number(command, "depth") {
                    self.world_depth = value as f32;
                }
                self.world_center_x = 0.0;
                self.world_center_z = 0.0;
                self.sync_faces_from_box();
            }
            "set_world_radius" => {
                if let Some(value) = number(command, "radius") {
                    let radius = (value as f32).clamp(
                        rai_engine_3d::MIN_WORLD_RADIUS_3D,
                        rai_engine_3d::MAX_WORLD_RADIUS_3D,
                    );
                    self.world_radius = radius;
                    self.world_width = radius * 2.0;
                    // La altura sigue la misma curva que el panel del generador,
                    // para no anunciar en la UI un volumen que el plugin rechazaría.
                    self.world_height =
                        crate::editor::worldgen::height_for_radius(radius as f64) as f32;
                    self.world_depth = radius * 2.0;
                    self.world_center_x = 0.0;
                    self.world_center_z = 0.0;
                    self.sync_faces_from_box();
                }
            }
            "set_grid_visible" => {
                if let Some(value) = boolean(command, "visible") {
                    self.grid_visible = value;
                }
            }
            "set_grid_cell_size" => {
                if let Some(value) = number(command, "size") {
                    self.grid_cell_size = value as f32;
                }
            }
            "set_gravity" => {
                if let Some(value) = number(command, "gravity") {
                    self.gravity = value as f32;
                }
            }
            "set_target_fps" => {
                if let Some(value) = command.get("fps").and_then(Value::as_u64) {
                    self.target_fps = value as u32;
                }
            }
            "set_directional_light" => {
                if let Some(value) = number(command, "ambient") {
                    self.light_ambient = value as f32;
                }
                if let Some(value) = number(command, "intensity") {
                    self.light_intensity = value as f32;
                }
                if let Some(value) = number(command, "shadow_darkness") {
                    self.shadow_darkness = (value as f32).clamp(
                        rai_engine_3d::SHADOW_DARKNESS_MIN,
                        rai_engine_3d::SHADOW_DARKNESS_MAX,
                    );
                }
                if let Some(value) = command.get("sun_cycle_enabled").and_then(Value::as_bool) {
                    self.sun_cycle_enabled = value;
                }
                if let Some(value) = command.get("sun_rise_cardinal").and_then(Value::as_str) {
                    self.sun_rise_cardinal = sun_cardinal(value);
                }
                if let Some(value) = number(command, "sun_cycle_day") {
                    self.sun_cycle_day = value as f32;
                }
                if let Some(value) = number(command, "sun_cycle_night") {
                    self.sun_cycle_night = value as f32;
                }
                if let Some(value) = number(command, "sun_cycle_phase") {
                    self.sun_cycle_phase = value as f32;
                }
            }
            "set_graphics_texture_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    self.graphics_texture_tier = TextureTier::parse(value);
                }
            }
            "set_texture_detail_distance" => {
                if let Some(value) = number(command, "distance_m") {
                    self.texture_detail_distance = value as f32;
                }
            }
            "set_reflection_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    self.reflection_tier = ReflectionTier::parse(value);
                }
            }
            "set_reflection_mode" => {
                if let Some(value) = command.get("mode").and_then(Value::as_str) {
                    self.reflection_mode = match value {
                        "ssr" => "ssr",
                        "rt" => "rt",
                        _ => "off",
                    };
                    self.reflection_raytracing = self.reflection_mode == "rt";
                }
            }
            "set_rt_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    self.rt_tier = ReflectionTier::parse(value);
                }
            }
            "set_reflection_raytracing" => {
                if let Some(value) = boolean(command, "enabled") {
                    self.reflection_raytracing = value;
                    if value {
                        self.reflection_mode = "rt";
                    } else if self.reflection_mode == "rt" {
                        self.reflection_mode = "off";
                    }
                }
            }
            "set_reflection_probes" => {
                if let Some(value) = boolean(command, "enabled") {
                    self.reflection_probes = value;
                }
            }
            "set_reflection_debug_view" => {
                if let Some(value) = command.get("view").and_then(Value::as_str) {
                    self.reflection_debug_view = normalize_debug_view(value);
                }
            }
            "set_shadow_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    self.shadow_tier = ShadowTier::parse(value);
                }
            }
            "set_msaa_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    let tier = MsaaTier::parse(value);
                    self.msaa_tier = tier;
                    // Provisional: el evento `msaa_tier_changed` trae el recorte real del adaptador.
                    self.msaa_sample_count = tier.desired_sample_count();
                }
            }
            "set_ssaa_tier" => {
                if let Some(value) = command.get("tier").and_then(Value::as_str) {
                    let tier = SsaaTier::parse(value);
                    self.ssaa_tier = tier;
                    // Provisional: el evento `ssaa_tier_changed` trae el recorte real del adaptador.
                    self.ssaa_scale = tier.desired_scale();
                }
            }
            "set_taa" => {
                if let Some(value) = boolean(command, "enabled") {
                    self.taa_enabled = value;
                }
                if let Some(value) = number(command, "blend") {
                    self.taa_blend = value as f32;
                }
                if let Some(value) = number(command, "jitter_scale") {
                    self.taa_jitter_scale = value as f32;
                }
            }
            "set_model_lod" => {
                if let Some(value) = boolean(command, "enabled") {
                    self.model_lod_enabled = value;
                }
                if let Some(value) = number(command, "lod1_distance_m") {
                    self.model_lod1_distance = value as f32;
                }
                if let Some(value) = number(command, "lod2_distance_m") {
                    self.model_lod2_distance = value as f32;
                }
            }
            "set_camera_2d" => {
                if let (Some(x), Some(y), Some(half_h)) = (
                    number(command, "x"),
                    number(command, "y"),
                    number(command, "half_h"),
                ) {
                    self.camera2d = Some(Camera2d {
                        x: x as f32,
                        y: y as f32,
                        half_h: half_h as f32,
                    });
                }
            }
            _ => {}
        }
    }

    /// Registra el tier pedido desde el selector: la pastilla no se mueve hasta
    /// que el motor confirma con `graphics_texture_tier_changed`. Pedir el tier
    /// ya confirmado cancela el pendiente (el motor descarta el encolado igual).
    pub fn request_texture_tier(&mut self, tier: TextureTier) {
        self.texture_tier_pending = (tier != self.graphics_texture_tier).then_some(tier);
    }

    /// Aplica eventos de confirmación del motor (`*_changed`).
    pub fn apply_event(&mut self, event: &Value) {
        let name = event.get("event").and_then(Value::as_str).unwrap_or("");
        match name {
            "debug_metrics" => {
                // El motor reporta la fase ~1 Hz: el slider sigue al sol en modo automático.
                if let Some(value) = number(event, "sun_cycle_phase") {
                    self.sun_cycle_phase = value as f32;
                }
            }
            "graphics_texture_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    let tier = TextureTier::parse(value);
                    self.graphics_texture_tier = tier;
                    // Confirmado el pedido pendiente: la pastilla ya lo refleja.
                    if self.texture_tier_pending == Some(tier) {
                        self.texture_tier_pending = None;
                    }
                }
            }
            "texture_tier_apply_started" => {
                let models = number(event, "models").unwrap_or(0.0) as u32;
                self.texture_tier_apply = Some((0, models));
            }
            "texture_tier_apply_progress" => {
                let done = number(event, "done").unwrap_or(0.0) as u32;
                let total = number(event, "total").unwrap_or(0.0) as u32;
                self.texture_tier_apply = Some((done, total));
            }
            "texture_tier_apply_finished" => {
                self.texture_tier_apply = None;
            }
            "texture_detail_distance_changed" => {
                if let Some(value) = number(event, "distance_m") {
                    self.texture_detail_distance = value as f32;
                }
            }
            "reflection_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    self.reflection_tier = ReflectionTier::parse(value);
                }
            }
            "reflection_tier_effective" => {
                if let Some(value) = event.get("effective").and_then(Value::as_str) {
                    self.reflection_tier_effective = Some(ReflectionTier::parse(value));
                }
            }
            "reflection_mode_changed" => {
                if let Some(value) = event.get("mode").and_then(Value::as_str) {
                    self.reflection_mode = match value {
                        "ssr" => "ssr",
                        "rt" => "rt",
                        _ => "off",
                    };
                    self.reflection_raytracing = self.reflection_mode == "rt";
                }
            }
            "rt_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    self.rt_tier = ReflectionTier::parse(value);
                }
            }
            "reflection_raytracing_changed" => {
                if let Some(value) = boolean(event, "enabled") {
                    self.reflection_raytracing = value;
                    if value {
                        self.reflection_mode = "rt";
                    } else if self.reflection_mode == "rt" {
                        self.reflection_mode = "off";
                    }
                }
            }
            "reflection_probes_changed" => {
                if let Some(value) = boolean(event, "enabled") {
                    self.reflection_probes = value;
                }
            }
            "reflection_debug_view_changed" => {
                if let Some(value) = event.get("view").and_then(Value::as_str) {
                    self.reflection_debug_view = normalize_debug_view(value);
                }
            }
            "shadow_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    self.shadow_tier = ShadowTier::parse(value);
                }
            }
            "msaa_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    self.msaa_tier = MsaaTier::parse(value);
                }
                if let Some(value) = number(event, "sample_count") {
                    self.msaa_sample_count = value.max(1.0) as u32;
                }
            }
            "ssaa_tier_changed" => {
                if let Some(value) = event.get("tier").and_then(Value::as_str) {
                    self.ssaa_tier = SsaaTier::parse(value);
                }
                if let Some(value) = number(event, "scale") {
                    self.ssaa_scale = value.max(1.0) as f32;
                }
            }
            "taa_changed" => {
                if let Some(value) = boolean(event, "enabled") {
                    self.taa_enabled = value;
                }
                if let Some(value) = number(event, "blend") {
                    self.taa_blend = value as f32;
                }
                if let Some(value) = number(event, "jitter_scale") {
                    self.taa_jitter_scale = value as f32;
                }
            }
            "model_lod_changed" => {
                if let Some(value) = boolean(event, "enabled") {
                    self.model_lod_enabled = value;
                }
                if let Some(value) = number(event, "lod1_distance_m") {
                    self.model_lod1_distance = value as f32;
                }
                if let Some(value) = number(event, "lod2_distance_m") {
                    self.model_lod2_distance = value as f32;
                }
            }
            "camera_2d_updated" => {
                if let (Some(x), Some(y), Some(half_h)) = (
                    number(event, "x"),
                    number(event, "y"),
                    number(event, "half_h"),
                ) {
                    self.camera2d = Some(Camera2d {
                        x: x as f32,
                        y: y as f32,
                        half_h: half_h as f32,
                    });
                }
            }
            _ => {}
        }
    }

    /// Comando `set_directional_light` con solo los campos indicados.
    pub fn directional_light_command(
        ambient: Option<f32>,
        intensity: Option<f32>,
        shadow_darkness: Option<f32>,
        sun_cycle_enabled: Option<bool>,
        sun_rise_cardinal: Option<&'static str>,
        sun_cycle_day: Option<f32>,
        sun_cycle_night: Option<f32>,
        sun_cycle_phase: Option<f32>,
    ) -> Value {
        let mut fields = Map::new();
        fields.insert("cmd".into(), Value::String("set_directional_light".into()));
        if let Some(value) = ambient {
            fields.insert("ambient".into(), Value::from(value as f64));
        }
        if let Some(value) = intensity {
            fields.insert("intensity".into(), Value::from(value as f64));
        }
        if let Some(value) = shadow_darkness {
            fields.insert("shadow_darkness".into(), Value::from(value as f64));
        }
        if let Some(value) = sun_cycle_enabled {
            fields.insert("sun_cycle_enabled".into(), Value::Bool(value));
        }
        if let Some(value) = sun_rise_cardinal {
            fields.insert("sun_rise_cardinal".into(), Value::String(value.to_string()));
        }
        if let Some(value) = sun_cycle_day {
            fields.insert("sun_cycle_day".into(), Value::from(value as f64));
        }
        if let Some(value) = sun_cycle_night {
            fields.insert("sun_cycle_night".into(), Value::from(value as f64));
        }
        if let Some(value) = sun_cycle_phase {
            fields.insert("sun_cycle_phase".into(), Value::from(value as f64));
        }
        Value::Object(fields)
    }
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn boolean(value: &Value, key: &str) -> Option<bool> {
    value.get(key).and_then(Value::as_bool)
}

fn sun_cardinal(value: &str) -> &'static str {
    match value {
        "north" => "north",
        "west" => "west",
        "south" => "south",
        _ => "east",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_world_from_3d_snapshot() {
        let mut world = WorldSettings::default();
        world.apply_snapshot(&json!({
            "world": {
                "world_width": 100.0, "world_height": 100.0, "world_depth": 100.0,
                "world_radius": 50.0, "grid_visible": false, "grid_cell_size": 2.5,
                "gravity": 9.81, "target_fps": 144,
                "light_ambient": 0.1, "light_intensity": 1.4, "shadow_darkness": 0.3,
                "graphics_texture_tier": "high", "texture_detail_distance_m": 42.0,
                "reflection_tier": "medium", "reflection_raytracing": true,
                "reflection_probes": true, "shadow_tier": "ultra", "msaa_tier": "high",
                "ssaa_tier": "medium"
            }
        }));
        assert!(!world.grid_visible);
        assert_eq!(world.grid_cell_size, 2.5);
        assert_eq!(world.target_fps, 144);
        assert_eq!(world.graphics_texture_tier, TextureTier::High);
        assert_eq!(world.reflection_tier, ReflectionTier::Medium);
        assert!(world.reflection_raytracing);
        assert_eq!(world.shadow_tier, ShadowTier::Ultra);
        assert_eq!(world.msaa_tier, MsaaTier::High);
        assert_eq!(world.ssaa_tier, SsaaTier::Medium);
        assert_eq!(world.texture_detail_distance, 42.0);
    }

    #[test]
    fn unlimited_target_fps_is_zero() {
        let mut world = WorldSettings::default();
        world.apply_snapshot(&json!({
            "world": { "target_fps": 0 }
        }));
        assert_eq!(world.target_fps, 0);
    }

    #[test]
    fn restores_sun_cycle_from_project_and_snapshot() {
        let mut world = WorldSettings::default();
        world.apply_loaded_world(&json!({
            "worldWidth": 100.0,
            "worldHeight": 100.0,
            "worldDepth": 100.0,
            "sunCycleEnabled": false,
            "sunRiseCardinal": "south",
            "sunCycleDay": 1500.0,
            "sunCycleNight": 500.0,
            "sunCyclePhase": 0.33
        }));
        assert!(!world.sun_cycle_enabled);
        assert_eq!(world.sun_rise_cardinal, "south");
        assert_eq!(world.sun_cycle_day, 1500.0);
        assert_eq!(world.sun_cycle_night, 500.0);
        assert_eq!(world.sun_cycle_phase, 0.33);

        world.apply_snapshot(&json!({
            "world": {
                "world_width": 100.0,
                "world_height": 100.0,
                "world_depth": 100.0,
                "sun_cycle_enabled": true,
                "sun_rise_cardinal": "west",
                "sun_cycle_day": 1000.0,
                "sun_cycle_night": 1000.0,
                "sun_cycle_phase": 0.25
            }
        }));
        assert!(world.sun_cycle_enabled);
        assert_eq!(world.sun_rise_cardinal, "west");
        assert_eq!(world.sun_cycle_phase, 0.25);
    }

    #[test]
    fn applies_react_commands() {
        let mut world = WorldSettings::default();
        world.apply_command(&json!({ "cmd": "set_world_radius", "radius": 10.0 }));
        assert_eq!(world.world_radius, rai_engine_3d::MIN_WORLD_RADIUS_3D);
        assert_eq!(world.world_width, rai_engine_3d::MIN_WORLD_RADIUS_3D * 2.0);

        world.apply_command(&json!({ "cmd": "set_world_radius", "radius": 5000.0 }));
        assert_eq!(world.world_radius, rai_engine_3d::MAX_WORLD_RADIUS_3D);
        assert_eq!(world.world_width, rai_engine_3d::MAX_WORLD_RADIUS_3D * 2.0);

        world.apply_command(&json!({ "cmd": "set_directional_light", "ambient": 0.2 }));
        assert_eq!(world.light_ambient, 0.2);
        assert_eq!(world.light_intensity, 1.0);

        world.apply_command(&json!({ "cmd": "set_taa", "enabled": false, "blend": 0.4 }));
        assert!(!world.taa_enabled);
        assert_eq!(world.taa_blend, 0.4);
    }

    #[test]
    fn msaa_tiers_request_expected_sample_counts() {
        assert_eq!(MsaaTier::Low.desired_sample_count(), 1);
        assert_eq!(MsaaTier::Medium.desired_sample_count(), 2);
        assert_eq!(MsaaTier::High.desired_sample_count(), 4);
        assert_eq!(MsaaTier::Ultra.desired_sample_count(), 8);
    }

    #[test]
    fn ssaa_tiers_request_expected_scales() {
        assert_eq!(SsaaTier::Low.desired_samples(), 1);
        assert_eq!(SsaaTier::Medium.desired_samples(), 2);
        assert_eq!(SsaaTier::High.desired_samples(), 4);
        assert_eq!(SsaaTier::Ultra.desired_samples(), 8);
        assert_eq!(SsaaTier::Low.desired_scale(), 1.0);
        assert!((SsaaTier::High.desired_scale() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn applies_engine_confirmations() {
        let mut world = WorldSettings::default();
        world.apply_event(&json!({ "event": "reflection_tier_effective", "effective": "medium" }));
        assert_eq!(
            world.reflection_tier_effective,
            Some(ReflectionTier::Medium)
        );
        world.apply_event(
            &json!({ "event": "msaa_tier_changed", "tier": "ultra", "sample_count": 8 }),
        );
        assert_eq!(world.msaa_tier, MsaaTier::Ultra);
        assert_eq!(world.msaa_sample_count, 8);
        world.apply_event(&json!({ "event": "ssaa_tier_changed", "tier": "high", "scale": 1.75 }));
        assert_eq!(world.ssaa_tier, SsaaTier::High);
        assert_eq!(world.ssaa_scale, 1.75);
        world
            .apply_event(&json!({ "event": "taa_changed", "enabled": false, "jitter_scale": 0.5 }));
        assert!(!world.taa_enabled);
        assert_eq!(world.taa_jitter_scale, 0.5);
    }

    #[test]
    fn applies_model_lod_settings() {
        let mut world = WorldSettings::default();

        world.apply_command(&json!({
            "cmd": "set_model_lod",
            "enabled": false,
            "lod1_distance_m": 30.0,
            "lod2_distance_m": 80.0,
        }));
        assert!(!world.model_lod_enabled);
        assert_eq!(world.model_lod1_distance, 30.0);
        assert_eq!(world.model_lod2_distance, 80.0);

        world.apply_event(&json!({
            "event": "model_lod_changed",
            "enabled": true,
            "lod1_distance_m": 45.0,
            "lod2_distance_m": 120.0,
        }));
        assert!(world.model_lod_enabled);
        assert_eq!(world.model_lod1_distance, 45.0);
        assert_eq!(world.model_lod2_distance, 120.0);

        world.apply_snapshot(&json!({
            "world": {
                "model_lod_enabled": false,
                "model_lod1_distance_m": 25.0,
                "model_lod2_distance_m": 70.0,
            }
        }));
        assert!(!world.model_lod_enabled);
        assert_eq!(world.model_lod1_distance, 25.0);
        assert_eq!(world.model_lod2_distance, 70.0);
    }

    #[test]
    fn directional_light_only_includes_given_fields() {
        let command = WorldSettings::directional_light_command(
            Some(0.1),
            None,
            Some(0.4),
            None,
            None,
            None,
            None,
            None,
        );
        assert_eq!(command["cmd"], json!("set_directional_light"));
        assert!((command["ambient"].as_f64().unwrap() - 0.1).abs() < 1e-6);
        assert!(command.get("intensity").is_none());
        assert!((command["shadow_darkness"].as_f64().unwrap() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn sun_cycle_settings_defaults_and_command() {
        let world = WorldSettings::default();
        assert!(world.sun_cycle_enabled);
        assert_eq!(world.sun_cycle_day, 1000.0);
        assert_eq!(world.sun_cycle_night, 1000.0);

        let command = WorldSettings::directional_light_command(
            None,
            None,
            None,
            Some(true),
            Some("north"),
            Some(1000.0),
            Some(500.0),
            Some(0.25),
        );
        assert_eq!(command["sun_cycle_enabled"], json!(true));
        assert_eq!(command["sun_rise_cardinal"], json!("north"));
        assert_eq!(command["sun_cycle_day"], json!(1000.0));
        assert_eq!(command["sun_cycle_night"], json!(500.0));
        assert_eq!(command["sun_cycle_phase"], json!(0.25));

        let mut synced = WorldSettings::default();
        synced.apply_command(&command);
        assert!(synced.sun_cycle_enabled);
        assert_eq!(synced.sun_cycle_day, 1000.0);
        assert_eq!(synced.sun_cycle_night, 500.0);
        assert_eq!(synced.sun_cycle_phase, 0.25);
        synced.apply_event(&json!({ "event": "debug_metrics", "sun_cycle_phase": 0.5 }));
        assert_eq!(synced.sun_cycle_phase, 0.5);
    }

    #[test]
    fn tier_pill_keeps_the_confirmed_tier_until_the_engine_confirms() {
        let mut world = WorldSettings::default();
        assert_eq!(world.graphics_texture_tier, TextureTier::Low);

        // Pedido encolado: la pastilla no se mueve, solo se marca el pendiente.
        world.request_texture_tier(TextureTier::High);
        assert_eq!(world.graphics_texture_tier, TextureTier::Low);
        assert_eq!(world.texture_tier_pending, Some(TextureTier::High));

        // El motor confirma: la pastilla se actualiza y el pendiente se limpia.
        world.apply_event(&json!({ "event": "graphics_texture_tier_changed", "tier": "high" }));
        assert_eq!(world.graphics_texture_tier, TextureTier::High);
        assert_eq!(world.texture_tier_pending, None);

        // Pedir el tier ya confirmado cancela el pendiente (el motor descarta
        // el cambio encolado con el mismo criterio).
        world.request_texture_tier(TextureTier::Ultra);
        assert_eq!(world.texture_tier_pending, Some(TextureTier::Ultra));
        world.request_texture_tier(TextureTier::High);
        assert_eq!(world.texture_tier_pending, None);
        assert_eq!(world.graphics_texture_tier, TextureTier::High);

        // Una confirmación de otro tier no borra un pedido aún encolado.
        world.request_texture_tier(TextureTier::Ultra);
        world.apply_event(&json!({ "event": "graphics_texture_tier_changed", "tier": "medium" }));
        assert_eq!(world.graphics_texture_tier, TextureTier::Medium);
        assert_eq!(world.texture_tier_pending, Some(TextureTier::Ultra));
    }
}
