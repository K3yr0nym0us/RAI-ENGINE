use serde_json::{Map, Value};

use super::tiers::{MsaaTier, ReflectionTier, ShadowTier, SsaaTier, TextureTier};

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
    /// The sun was "deleted": it gives no light until restored.
    pub sun_hidden: bool,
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
            sun_hidden: false,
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
    /// Recalcula las caras desde ancho/largo/centro (carga del proyecto).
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

    /// Registra el tier pedido desde el selector: la pastilla no se mueve hasta
    /// que el motor confirma con `graphics_texture_tier_changed`. Pedir el tier
    /// ya confirmado cancela el pendiente (el motor descarta el encolado igual).
    pub fn request_texture_tier(&mut self, tier: TextureTier) {
        self.texture_tier_pending = (tier != self.graphics_texture_tier).then_some(tier);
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
