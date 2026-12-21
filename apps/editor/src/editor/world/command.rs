use serde_json::Value;

use super::settings::{Camera2d, WorldSettings};
use super::tiers::{
    MsaaTier, ReflectionTier, ShadowTier, SsaaTier, TextureTier, normalize_debug_view,
};
use super::{boolean, number, sun_cardinal};

impl WorldSettings {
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
}
