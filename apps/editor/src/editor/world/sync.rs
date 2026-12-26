use serde_json::Value;

use super::settings::{Camera2d, WorldSettings};
use super::tiers::{
    MsaaTier, ReflectionTier, ShadowTier, SsaaTier, TextureTier, normalize_debug_view,
};
use super::{boolean, number, sun_cardinal};

impl WorldSettings {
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
        if let Some(value) = boolean(world, "sunHidden") {
            self.sun_hidden = value;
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
        if let Some(value) = boolean(world, "sun_hidden") {
            self.sun_hidden = value;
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

    /// Aplica eventos de confirmación del motor (`*_changed`).
    pub fn apply_event(&mut self, event: &Value) {
        let name = event.get("event").and_then(Value::as_str).unwrap_or("");
        match name {
            "sun_visibility" => {
                if let Some(value) = boolean(event, "hidden") {
                    self.sun_hidden = value;
                }
            }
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
}
