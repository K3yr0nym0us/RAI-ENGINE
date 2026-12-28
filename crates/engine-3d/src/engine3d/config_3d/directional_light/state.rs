use glam::Vec3;

use crate::engine3d::ecs::{EntityId, MeshComponent, Transform};
use crate::engine3d::engine::State;
use crate::engine3d::entity_save_meta::EntitySaveMeta;

use super::light_matrix::{light_shadow_extent_for, light_view_proj_for_bounds};
use super::shadow::{
    DEFAULT_LIGHT_DIR, SHADOW_DARKNESS_MAX, SHADOW_DARKNESS_MIN, SHADOW_DEPTH_BIAS_CONST,
    SHADOW_DEPTH_BIAS_SLOPE, SHADOW_NORMAL_BIAS_MAX, SHADOW_NORMAL_BIAS_MIN,
    shadow_caster_margin_from, shadow_world_texel_from,
};
use super::sun::{
    SUN_CYCLE_SECONDS_PER_UNIT, SUN_SHADOW_HORIZON_MARGIN_M, SunRiseCardinal, day_factor,
    sun_color_for_phase, sun_halo_radius_m, sun_orbit_center, sun_orbit_distance_from,
    sun_phase_from_direction, sun_position_from_bounds, sun_world_y,
};

impl State {
    /// Distancia del icono: fuera del cuadro de límites pero dentro de la esfera de cielo.
    pub fn sun_orbit_distance(&self) -> f32 {
        sun_orbit_distance_from(&self.world_bounds_3d)
    }

    pub fn default_sun_position(&self) -> Vec3 {
        sun_position_from_bounds(
            &self.world_bounds_3d,
            self.sun_cycle_phase,
            self.sun_rise_cardinal,
        )
    }

    /// Centro del terreno en el suelo: punto al que mira la cámara de luz y
    /// centro de la órbita del sol (misma ancla que el snapping de sombras).
    pub fn directional_light_scene_center(&self) -> Vec3 {
        sun_orbit_center(&self.world_bounds_3d)
    }

    /// Actualiza la dirección de luz: del centro de la escena hacia el icono del sol.
    pub fn sync_directional_light_from_sun(&mut self) {
        let Some(sun_id) = self.sun_entity else {
            return;
        };
        let Some(t) = self.world.get::<Transform>(sun_id) else {
            return;
        };
        let to_sun = t.position - self.directional_light_scene_center();
        if to_sun.length_squared() > 1e-8 {
            self.directional_light_dir = to_sun.normalize();
            // Si se movió con el gizmo, la fase del ciclo sigue al sol.
            self.sun_cycle_phase =
                sun_phase_from_direction(self.directional_light_dir, self.sun_rise_cardinal);
            self.sun_authored_phase = self.sun_cycle_phase;
            self.directional_light_color =
                sun_color_for_phase(self.sun_cycle_phase, &self.world_bounds_3d);
        }
    }

    /// Coloca el sol en la fase indicada de su órbita (sin cambiar el radio).
    pub fn set_sun_cycle_phase(&mut self, phase: f32) {
        self.sun_authored_phase = phase.rem_euclid(1.0);
        self.move_sun_to_phase(self.sun_authored_phase);
    }

    /// Moves the sun without changing the authored phase.
    fn move_sun_to_phase(&mut self, phase: f32) {
        self.sun_cycle_phase = phase.rem_euclid(1.0);
        let Some(id) = self.sun_entity else {
            return;
        };
        let position = sun_position_from_bounds(
            &self.world_bounds_3d,
            self.sun_cycle_phase,
            self.sun_rise_cardinal,
        );
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = position;
        }
        let center = self.directional_light_scene_center();
        self.directional_light_dir = (position - center).normalize_or_zero();
        self.directional_light_color =
            sun_color_for_phase(self.sun_cycle_phase, &self.world_bounds_3d);
    }

    /// Avanza el ciclo día/noche un frame. Cada tramo (sol sobre el suelo /
    /// bajo el suelo) tiene su propia duración, así se puede acortar la noche.
    pub fn tick_sun_cycle(&mut self, dt: f32) -> f32 {
        if self.sun_cycle_enabled {
            let is_day = self.sun_above_horizon();
            let period = if is_day {
                self.sun_cycle_day_secs
            } else {
                self.sun_cycle_night_secs
            };
            if period > 0.0 {
                let phase = self.sun_cycle_phase + dt / period;
                self.move_sun_to_phase(phase);
            }
        }
        self.sun_cycle_phase
    }

    /// Recoloca el icono fuera de la caja, sin salir de la esfera de cielo.
    /// Conserva la dirección sin alterar la cámara.
    pub fn keep_sun_inside_sky(&mut self) {
        let Some(id) = self.sun_entity else {
            return;
        };
        let center = self.directional_light_scene_center();
        let target = self.sun_orbit_distance();
        let Some(transform) = self.world.get::<Transform>(id) else {
            return;
        };
        let offset = transform.position - center;
        let dir = if offset.length_squared() > 1e-8 {
            offset.normalize()
        } else {
            DEFAULT_LIGHT_DIR.normalize()
        };
        if (offset.length() - target).abs() < 0.5 {
            return;
        }
        let position = center + dir * target;
        if let Some(transform) = self.world.get_mut::<Transform>(id) {
            transform.position = position;
        }
        self.sync_directional_light_from_sun();
        log::info!(
            "[luz] sol a {:.1} m del centro (esfera {:.1} m, fuera de la caja)",
            target,
            self.world_bounds_3d.sky_uniform().center_radius[3]
        );
    }

    /// Tras mover el sol con el gizmo lo devuelve a su órbita (fuera de la caja
    /// y dentro de la esfera): el arrastre solo cambia la dirección de la luz.
    /// El halo sigue renderizándose aunque quede fuera de los límites del mundo.
    pub fn constrain_sun_to_sky(&mut self) {
        let Some(id) = self.sun_entity else {
            return;
        };
        let center = self.directional_light_scene_center();
        let target = self.sun_orbit_distance();
        let Some(transform) = self.world.get::<Transform>(id) else {
            return;
        };
        let offset = transform.position - center;
        let dir = if offset.length_squared() > 1e-8 {
            offset.normalize()
        } else {
            DEFAULT_LIGHT_DIR.normalize()
        };
        if let Some(transform) = self.world.get_mut::<Transform>(id) {
            transform.position = center + dir * target;
        }
        self.sync_directional_light_from_sun();
    }

    /// Misma posición que `ensure_default_sun` / plantilla FP al arrancar sin proyecto.
    pub fn align_editor_sun_to_default_position(&mut self) {
        let pos = self.default_sun_position();
        if let Some(id) = self.sun_entity {
            self.clear_sun_visual(id);
            if let Some(t) = self.world.get_mut::<Transform>(id) {
                t.position = pos;
                t.scale = Vec3::splat(1.0);
            }
            self.sync_directional_light_from_sun();
        } else {
            self.spawn_sun("", pos.to_array(), [1.0, 1.0, 1.0]);
        }
    }

    pub fn scene_light_dir(&self) -> [f32; 4] {
        // De noche el ambiente baja mucho (pero no a cero: no es oscuridad absoluta).
        let day = self.day_factor();
        let ambient = self.directional_light_ambient * (0.3 + 0.7 * day);
        [
            self.directional_light_dir.x,
            self.directional_light_dir.y,
            self.directional_light_dir.z,
            ambient,
        ]
    }

    pub fn scene_light_color(&self) -> [f32; 4] {
        let shadows_enabled = if self.shadow_tier
            == crate::engine3d::config_3d::shadow_graphics::ShadowTier::Off
            || !self.sun_above_horizon()
            || self.sun_hidden
        {
            0.0
        } else {
            1.0
        };
        let color = if self.sun_hidden {
            Vec3::ZERO
        } else {
            self.directional_light_color
        };
        [color.x, color.y, color.z, shadows_enabled]
    }

    /// Lado real del shadow map según el tier, en px. Con `Off` no se renderiza ni se muestrea,
    /// pero la matriz de luz se sigue construyendo: se usa el tamaño base para que el snapping al
    /// texel no trabaje con un mapa de 1 px.
    pub fn active_shadow_map_size(&self) -> u32 {
        if self.shadow_tier == crate::engine3d::config_3d::shadow_graphics::ShadowTier::Off {
            crate::engine3d::engine::SHADOW_MAP_SIZE
        } else {
            self.shadow_tier.shadow_map_size()
        }
    }

    /// x = intensidad; y = oscuridad sombra (lit-composite / pase transparente); z = 1/texel sombra; w = radio PCF.
    pub fn scene_light_params(&self) -> [f32; 4] {
        let dist = self.camera.distance;
        // Radio PCF algo mayor con shadow map 1024 para compensar resolución.
        let pcf_radius = if dist < 12.0 {
            0.85
        } else if dist < 28.0 {
            0.95
        } else {
            1.15
        };
        // El radio PCF se expresa en TEXELES del mapa actual: sin escalarlo, pasar de 1024 a 4096
        // hace la penumbra 4 veces más fina en el mundo y la sombra se ve igual en todos los tiers
        // (solo cambia el coste). Con raíz cuadrada la penumbra se mantiene parecida mientras el
        // detalle sube de verdad.
        let size = self.active_shadow_map_size() as f32;
        let scale = (size / crate::engine3d::engine::SHADOW_MAP_SIZE as f32).sqrt();
        let day = self.day_factor();
        [
            if self.sun_hidden {
                0.0
            } else {
                self.light_intensity * (0.4 + 0.6 * day)
            },
            self.shadow_darkness,
            1.0 / size,
            pcf_radius * scale,
        ]
    }

    pub fn scene_shadow_bias(&self) -> [f32; 4] {
        [
            SHADOW_NORMAL_BIAS_MIN,
            SHADOW_NORMAL_BIAS_MAX,
            SHADOW_DEPTH_BIAS_CONST,
            SHADOW_DEPTH_BIAS_SLOPE,
        ]
    }

    /// Factor de luz diurna del frame: altura real del sol sobre el suelo.
    /// No depende del radio (fijo) de la esfera del cielo.
    pub fn day_factor(&self) -> f32 {
        let distance = self.sun_orbit_distance();
        day_factor(
            sun_world_y(&self.world_bounds_3d, self.directional_light_dir, distance),
            distance,
        )
    }

    /// `true` mientras el sol está físicamente sobre el suelo (sendas sombras válidas).
    pub fn sun_above_horizon(&self) -> bool {
        sun_world_y(
            &self.world_bounds_3d,
            self.directional_light_dir,
            self.sun_orbit_distance(),
        ) > SUN_SHADOW_HORIZON_MARGIN_M
    }

    /// Semi-lado de la ortho de la luz (misma fórmula que `build_light_view_proj`).
    /// Crece con el ángulo rasante y, con el centro en el suelo, con la distancia
    /// hasta las esquinas altas de la caja para que el techo no quede cortado.
    pub fn light_shadow_extent_m(&self) -> f32 {
        light_shadow_extent_for(&self.world_bounds_3d, self.directional_light_dir.y)
    }

    /// Metros por texel del mapa de sombras. El shader del terreno usa esto de bias.
    pub fn shadow_world_texel_m(&self) -> f32 {
        shadow_world_texel_from(self.light_shadow_extent_m(), self.active_shadow_map_size())
    }

    /// Margen de culling de casters: objetos fuera del frustum de la cámara a
    /// esta distancia «aguas arriba» del sol pueden proyectar sombra en la vista.
    /// `0` desactiva la expansión (modo heredado).
    pub fn shadow_caster_margin_m(&self) -> f32 {
        shadow_caster_margin_from(
            self.world_bounds_3d.radius(),
            self.directional_light_dir.y,
            self.shadow_caster_margin_override_m,
            self.shadow_caster_culling_enabled,
        )
    }

    /// Proyección ortográfica de la luz que cubre los bounds del mundo.
    pub fn build_light_view_proj(&self) -> [[f32; 4]; 4] {
        light_view_proj_for_bounds(
            &self.world_bounds_3d,
            self.directional_light_dir,
            self.light_shadow_extent_m(),
            self.active_shadow_map_size(),
            self.sun_rise_cardinal,
        )
    }

    pub fn apply_directional_light_settings(
        &mut self,
        ambient: Option<f32>,
        intensity: Option<f32>,
        shadow_darkness: Option<f32>,
    ) {
        if let Some(v) = ambient {
            self.directional_light_ambient = v.clamp(0.0, 1.0);
        }
        if let Some(v) = intensity {
            self.light_intensity = v.clamp(0.05, 4.0);
        }
        if let Some(v) = shadow_darkness {
            self.shadow_darkness = v.clamp(SHADOW_DARKNESS_MIN, SHADOW_DARKNESS_MAX);
        }
    }

    /// Aplica los ajustes del ciclo día/noche. Los valores UI (1000 cada uno)
    /// se convierten a segundos aquí: 1000 + 1000 = 2000 → 2 horas por vuelta.
    pub fn apply_sun_cycle_settings(
        &mut self,
        enabled: Option<bool>,
        cardinal: Option<&str>,
        day_ui: Option<f32>,
        night_ui: Option<f32>,
        phase: Option<f32>,
    ) {
        if let Some(value) = enabled {
            self.sun_cycle_enabled = value;
        }
        if let Some(value) = cardinal {
            let next = SunRiseCardinal::parse(value);
            if next != self.sun_rise_cardinal {
                self.sun_rise_cardinal = next;
                self.move_sun_to_phase(self.sun_cycle_phase);
                log::info!("[luz] el sol sale por {}", next.as_str());
            }
        }
        if let Some(value) = day_ui {
            self.sun_cycle_day_secs = (value * SUN_CYCLE_SECONDS_PER_UNIT).max(1.0);
        }
        if let Some(value) = night_ui {
            self.sun_cycle_night_secs = (value * SUN_CYCLE_SECONDS_PER_UNIT).max(1.0);
        }
        if let Some(value) = phase {
            self.set_sun_cycle_phase(value);
        }
    }

    pub fn sun_icon_mesh_idx(&mut self) -> usize {
        if let Some(idx) = self.sun_icon_mesh_idx {
            return idx;
        }
        let idx = self.meshes.len();
        self.meshes
            .push(crate::engine3d::mesh::create_uv_sphere(&self.vulkan, 20));
        self.sun_icon_mesh_idx = Some(idx);
        idx
    }

    fn sun_icon_texture_idx(&mut self) -> usize {
        if let Some(idx) = self.sun_icon_tex_idx {
            return idx;
        }
        const N: u32 = 32;
        let mut px: Vec<u8> = Vec::with_capacity((N * N * 4) as usize);
        for y in 0..N {
            for x in 0..N {
                let u = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let r = (u * u + v * v).sqrt().min(1.0);
                let t = (1.0 - r).powf(0.55);
                let r8 = (255.0 * (0.97 + 0.03 * t)) as u8;
                let g8 = (255.0 * (0.96 + 0.04 * t)) as u8;
                let b8 = (255.0 * (0.93 + 0.07 * t)) as u8;
                px.extend_from_slice(&[r8, g8, b8, 255]);
            }
        }
        let tex_idx = self.tex_layers.len();
        let layer = self.texture_array.pack(&self.vulkan, &px, N, N).unwrap();
        self.tex_layers.push(layer);
        self.sun_icon_tex_idx = Some(tex_idx);
        tex_idx
    }

    /// Malla de la esfera/icono: la usan las pelotas físicas. El sol ya no la
    /// usa: su única imagen es la partícula de halo.
    fn apply_sun_icon_visual(&mut self, id: crate::engine3d::ecs::EntityId) {
        let mesh_idx = self.sun_icon_mesh_idx();
        let tex_idx = self.sun_icon_texture_idx();
        if let Some(mc) = self.world.get_mut::<MeshComponent>(id) {
            mc.mesh_idx = mesh_idx;
            mc.tex_idx = tex_idx;
        } else {
            self.world.insert(id, MeshComponent { mesh_idx, tex_idx });
        }
    }

    /// El sol es una entidad de LUZ: mantiene el `Transform` para la dirección
    /// de la luz y para el gizmo, pero no tiene geometría. Sin malla no puede
    /// proyectar sombra ni dibujar la esfera; el destello lo pone el emisor.
    pub fn clear_sun_visual(&mut self, id: crate::engine3d::ecs::EntityId) {
        self.world.remove_component::<MeshComponent>(id);
        self.world
            .remove_component::<crate::engine3d::ecs::MeshLocalAabb>(id);
    }

    /// Entidad de luz del sol: solo `Transform` (dirección + gizmo), sin malla.
    /// Idempotente al recargar el proyecto.
    pub fn spawn_sun(&mut self, name: &str, position: [f32; 3], scale: [f32; 3]) {
        let label = self
            .resolve_entity_display_name(name, rai_engine_core::editor_defaults::entity_label::SUN);
        if let Some(id) = self.sun_entity {
            self.clear_sun_visual(id);
            if let Some(t) = self.world.get_mut::<Transform>(id) {
                t.position = Vec3::from_array(position);
                let s = scale.into_iter().fold(f32::INFINITY, f32::min).max(0.15);
                t.scale = Vec3::splat(s);
            }
            self.sync_directional_light_from_sun();
            return;
        }

        let id = self.world.spawn(Some(&label));
        self.clear_sun_visual(id);
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = Vec3::from_array(position);
            let s = scale.into_iter().fold(f32::INFINITY, f32::min).max(0.15);
            t.scale = Vec3::splat(s);
        }

        self.sun_entity = Some(id);
        self.sync_directional_light_from_sun();
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "directional_light".to_string(),
                path: "[Sun]".to_string(),
                visual_model_path: None,
                entity_category: None,
                box_shape: None,
                merged_mesh: None,
            },
        );
    }

    pub fn ensure_default_sun(&mut self) {
        if self.sun_entity.is_some() {
            return;
        }
        let pos = self.default_sun_position();
        self.spawn_sun("", pos.to_array(), [1.0, 1.0, 1.0]);
    }

    /// La corona de partículas sigue al icono del sol: se recalcula cada frame
    /// porque el gizmo puede moverlo o cambiar su escala. El radio de emisión es
    /// la superficie de la esfera visual (radio 0.5 × escala) más un pequeño halo.
    pub fn sync_sun_particles(&mut self) {
        use crate::engine3d::particles::SUN_EMITTER_ID;

        let Some(id) = self.sun_entity.filter(|_| !self.sun_hidden) else {
            self.particles.remove(SUN_EMITTER_ID);
            return;
        };
        let Some(transform) = self.world.get::<Transform>(id) else {
            self.particles.remove(SUN_EMITTER_ID);
            return;
        };
        let scale = transform
            .scale
            .x
            .abs()
            .min(transform.scale.y.abs())
            .min(transform.scale.z.abs());
        // El halo escala con la órbita fija: a 1360 m conserva el tamaño
        // angular que tenía con el radio derivado del mundo (~88 m).
        let radius = sun_halo_radius_m(scale, self.sun_orbit_distance());
        let light = self.directional_light_color;
        let halo_color = [light.x, light.y, light.z, 1.0];
        self.particles
            .sync_sun_emitter(transform.position.to_array(), radius, halo_color);
    }

    /// Esfera visual como el sol (malla UV + textura) sin luz direccional; física esférica.
    pub fn spawn_physics_ball(
        &mut self,
        name: &str,
        position: [f32; 3],
        scale: [f32; 3],
        physics_type: &str,
    ) -> EntityId {
        let label = self.resolve_entity_display_name(
            name,
            rai_engine_core::editor_defaults::entity_label::BALL,
        );
        let id = self.world.spawn(Some(&label));
        self.apply_sun_icon_visual(id);
        // La pelota usa la misma esfera, pero con su propia textura de balón.
        if let Some(tex_idx) = self.ensure_football_texture()
            && let Some(mc) = self
                .world
                .get_mut::<crate::engine3d::ecs::MeshComponent>(id)
        {
            mc.tex_idx = tex_idx;
        }
        let radius = scale.into_iter().fold(f32::INFINITY, f32::min).max(0.15) * 0.5;
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = Vec3::from_array(position);
            t.scale = Vec3::splat(radius * 2.0);
        }
        self.physics
            .set_entity_sphere_physics(id, true, physics_type, position, radius);
        self.entity_colision.insert(id, true);
        self.scenario_entities.push(id);
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "model".to_string(),
                path: "[Ball]".to_string(),
                visual_model_path: None,
                entity_category: Some("object".to_string()),
                box_shape: None,
                merged_mesh: None,
            },
        );
        id
    }

    /// Entidad lógica de reflection probe: sin malla en escena (solo gizmo en editor/debug).
    pub fn spawn_reflection_probe_entity(
        &mut self,
        name: &str,
        position: [f32; 3],
        influence_radius_m: f32,
    ) -> EntityId {
        let label = self.resolve_entity_display_name(
            name,
            rai_engine_core::editor_defaults::entity_label::REFLECTION_PROBE,
        );
        let id = self.world.spawn(Some(&label));
        let influence = influence_radius_m.max(0.15);
        if let Some(t) = self.world.get_mut::<Transform>(id) {
            t.position = Vec3::from_array(position);
            // `reflection_probe_world_radius` usa scale.x * 0.5 como radio de influencia.
            t.scale = Vec3::splat(influence * 2.0);
        }
        self.entity_colision.insert(id, false);
        self.scenario_entities.push(id);
        self.save_registry.register_meta(
            id,
            EntitySaveMeta {
                kind: "model".to_string(),
                path: "[ReflectionProbe]".to_string(),
                visual_model_path: None,
                entity_category: Some("object".to_string()),
                box_shape: None,
                merged_mesh: None,
            },
        );
        self.allocate_probe_slot(id);
        log::info!(
            "Sonda de reflejo «{label}» radio={influence:.1}m en [{:.1}, {:.1}, {:.1}]",
            position[0],
            position[1],
            position[2]
        );
        id
    }
}
